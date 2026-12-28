mod jobs;
mod output;
use grelay_core::{Error, J, LIMIT, Result, bounded, config, graph, limited, obj, worker::Engine};
use std::{
    fs::{self, File},
    io::{self, IsTerminal, Write},
    time::Instant,
};
const COMMANDS: &str = "auth profile get post patch put delete request batch upload download delta sync mail calendar drive todo host api config runtime doctor completion version";
const HELP: &str = r#"GraphRelay - Microsoft Graph CLI
  grelay auth login [--device-code|--browser] [--client-id ID] [--tenant ID] [--scopes A,B]
                    [--mode host --session-only] [--isolated|--shared-cache]
  grelay auth status|logout
  grelay profile list|show NAME|use NAME
  grelay get|post|patch|put|delete PATH [--body FILE|-] [--header NAME:VALUE] [--query KEY=VALUE]
  grelay get -                    read a UTF-8 path from stdin without a newline
  grelay request --body FILE|-    grelay batch --body FILE|-
  grelay upload PATH FILE         grelay download PATH FILE
  grelay upload PATH/createUploadSession FILE --session --state NAME --yes
  grelay download PATH/content FILE --stream
  grelay delta PATH --state NAME [--reset]    grelay sync PATH --state NAME [--interval SECONDS]
  grelay calendar today|week --timezone UTC|local|Asia/Tokyo
  grelay mail list [--unread]     grelay calendar today|week   grelay drive ls   grelay todo list
  grelay host start|stop|status|restart    grelay api start|status|stop
  grelay config show|set KEY VALUE         grelay doctor
  grelay runtime install [--offline]
  grelay completion bash|zsh|fish|powershell
  --mode direct|host  --profile NAME  --timeout SECONDS  --all  --beta  --dry-run
  --yes  --non-interactive  --output json|ascii|csv|table|vba  --out FILE  --verbose  --version
"#;
struct Args {
    pos: Vec<String>,
    opts: clap::ArgMatches,
    headers: Vec<String>,
    query: Vec<String>,
}
impl Args {
    fn parse_from(
        args: impl IntoIterator<Item = impl Into<std::ffi::OsString> + Clone>,
    ) -> Result<Self> {
        use clap::{Arg, ArgAction, Command};
        let mut command = Command::new("grelay")
            .disable_help_flag(true)
            .disable_version_flag(true)
            .arg(Arg::new("pos").num_args(0..).action(ArgAction::Append));
        for key in [
            "stream",
            "one-page",
            "session",
            "reset",
            "all",
            "device-code",
            "browser",
            "session-only",
            "isolated",
            "shared-cache",
            "beta",
            "dry-run",
            "yes",
            "non-interactive",
            "unread",
            "verbose",
            "version",
            "offline",
            "help",
        ] {
            command = command.arg(Arg::new(key).long(key).action(ArgAction::SetTrue));
        }
        for key in [
            "timezone",
            "state",
            "interval",
            "directory",
            "mode",
            "profile",
            "client-id",
            "tenant",
            "scopes",
            "body",
            "timeout",
            "out",
            "output",
            "query",
            "header",
        ] {
            let action = if matches!(key, "header" | "query") {
                ArgAction::Append
            } else {
                ArgAction::Set
            };
            command = command.arg(Arg::new(key).long(key).action(action));
        }
        let mut opts = command
            .try_get_matches_from(args)
            .map_err(|_| Error::input("invalid or duplicate argument; use --help"))?;
        let mut take = |key: &str| {
            opts.remove_many::<String>(key)
                .into_iter()
                .flatten()
                .collect()
        };
        Ok(Self {
            pos: take("pos"),
            headers: take("header"),
            query: take("query"),
            opts,
        })
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.opts
            .get_one::<String>(k.trim_start_matches("--"))
            .map(String::as_str)
    }
    fn has(&self, k: &str) -> bool {
        self.opts.value_source(k.trim_start_matches("--"))
            == Some(clap::parser::ValueSource::CommandLine)
    }
    fn at(&self, i: usize) -> &str {
        self.pos.get(i).map_or("", String::as_str)
    }
    fn len(&self, n: usize) -> Result<()> {
        if self.pos.len() != n {
            Err(Error::input("wrong argument count; use --help"))
        } else {
            Ok(())
        }
    }
    fn body(&self) -> Result<J> {
        let file = self
            .get("--body")
            .ok_or(Error::input("--body FILE or --body - required"))?;
        let bytes = if file == "-" {
            limited(io::stdin().lock(), LIMIT)?
        } else {
            limited(File::open(file)?, LIMIT)?
        };
        J::parse(std::str::from_utf8(&bytes).map_err(|_| Error::input("UTF-8 required"))?)
    }
    fn profile(&self, p: &mut J) -> Result<()> {
        if let Some(name) = self.get("--profile") {
            p.set("profile", config::name(name)?)
        }
        Ok(())
    }
    fn graph(&self) -> Result<J> {
        let (m, mut path) = match (self.at(0), self.at(1)) {
            ("request", _) => {
                self.len(1)?;
                let mut q = self.body()?;
                q.map()?;
                self.profile(&mut q)?;
                graph::validate(&q)?;
                return Ok(q);
            }
            ("batch", _) => {
                self.len(1)?;
                ("POST".into(), "/$batch".into())
            }
            ("upload" | "download", p) => {
                self.len(3)?;
                (
                    if self.at(0) == "upload" { "PUT" } else { "GET" }.into(),
                    p.to_owned(),
                )
            }
            ("mail", "list") => (
                "GET".into(),
                if self.has("--unread") {
                    "/me/messages?$filter=isRead%20eq%20false"
                } else {
                    "/me/messages"
                }
                .into(),
            ),
            ("drive", "ls") => ("GET".into(), "/me/drive/root/children".into()),
            ("todo", "list") => ("GET".into(), "/me/todo/lists".into()),
            ("calendar", span @ ("today" | "week")) => (
                "GET".into(),
                calendar(
                    jiff::Zoned::now(),
                    span == "week",
                    self.get("--timezone").unwrap_or("UTC"),
                )?,
            ),
            ("get", "-") => {
                let input = limited(io::stdin().lock(), 16384)?;
                let path =
                    String::from_utf8(input).map_err(|_| Error::input("UTF-8 path required"))?;
                ("GET".into(), path)
            }
            (m @ ("get" | "post" | "put" | "patch" | "delete"), p) => {
                (m.to_ascii_uppercase(), p.into())
            }
            _ => return Err(Error::input("unknown command; use --help")),
        };
        if !matches!(self.at(0), "batch" | "download" | "upload") {
            self.len(2)?
        }
        for q in &self.query {
            let (k, v) = q.split_once('=').ok_or(Error::input("use --query k=v"))?;
            path.push(if path.contains('?') { '&' } else { '?' });
            path += &format!("{}={}", graph::encode(k), graph::encode(v))
        }
        let mut h = obj!();
        for line in &self.headers {
            let (k, v) = line
                .split_once(':')
                .ok_or(Error::input("use --header NAME:VALUE"))?;
            h.set(k.trim(), v.trim())
        }
        let mut p = obj!("method"=>m,"path"=>path,"headers"=>h,"all"=>self.has("--all"),"version"=>if self.has("--beta"){"beta"}else{"v1.0"});
        self.profile(&mut p)?;
        if self.has("--body") || self.at(0) == "batch" {
            p.set("body", self.body()?)
        }
        if self.at(0) == "upload" {
            let mut data = String::new();
            for b in limited(File::open(self.at(2))?, 3 * 1024 * 1024)? {
                use std::fmt::Write;
                write!(data, "{b:02x}").unwrap()
            }
            p.set("upload", data)
        }
        if self.at(0) == "download" {
            p.set("download", true)
        }
        graph::validate(&p)?;
        Ok(p)
    }
}
fn calendar(now: jiff::Zoned, week: bool, zone: &str) -> Result<String> {
    use jiff::ToSpan;
    let bad = |_| Error::input("invalid time zone or calendar date");
    let now = if zone == "local" {
        now
    } else {
        now.in_tz(zone).map_err(bad)?
    };
    let back = if week {
        now.weekday().to_monday_zero_offset()
    } else {
        0
    };
    let start = now
        .checked_sub(back.days())
        .map_err(bad)?
        .start_of_day()
        .map_err(bad)?;
    let end = start
        .checked_add(if week { 7.days() } else { 1.day() })
        .map_err(bad)?
        .start_of_day()
        .map_err(bad)?;
    Ok(format!(
        "/me/calendarView?startDateTime={}&endDateTime={}",
        start.timestamp(),
        end.timestamp()
    ))
}
fn confirm(a: &Args) -> Result<()> {
    if a.has("--yes") {
        return Ok(());
    }
    let err = Error::input("write requires confirmation (--yes)");
    if !io::stdin().is_terminal() || a.has("--non-interactive") {
        return Err(err);
    }
    eprint!("Send write request to Microsoft Graph? [y/N] ");
    let mut s = String::new();
    io::stdin().read_line(&mut s)?;
    if s.trim().eq_ignore_ascii_case("y") {
        Ok(())
    } else {
        Err(err)
    }
}
fn run(a: &Args) -> Result<J> {
    if a.has("--stream") || a.has("--session") {
        return jobs::transfer(a);
    }
    if a.has("--dry-run") {
        let p = a.graph()?;
        return Ok(
            obj!("dryRun"=>true,"method"=>p["method"].clone(),"path"=>p["path"].clone(),"version"=>graph::version(&p)),
        );
    }
    let dir = config::home()?;
    if a.at(0) == "runtime" && a.at(1) == "install" {
        a.len(2)?;
        grelay_core::runtime::ensure(&dir, a.has("--offline"))?;
        return Engine::default().execute(&dir, "doctor", obj!(), 120, &mut |_| {});
    }
    if a.has("--offline") {
        return Err(Error::input("--offline applies only to runtime install"));
    }
    let c = config::load(&dir)?;
    let mode = a.get("--mode").unwrap_or(c["mode"].s());
    if !matches!(mode, "direct" | "host") {
        return Err(Error::input("invalid mode"));
    }
    let timeout = if let Some(v) = a.get("--timeout") {
        bounded(&J::parse(v)?, 1, 3600)?
    } else if a.at(1) == "login" {
        300
    } else {
        c["timeout"].n().unwrap()
    };
    if matches!(a.at(0), "delta" | "sync") {
        return jobs::sync(a, &dir, &c, mode, timeout);
    }
    let mut p = obj!();
    a.profile(&mut p)?;
    let op = match (a.at(0), a.at(1)) {
        ("host" | "api", action) => {
            a.len(2)?;
            return grelay_host::manage(&dir, a.at(0), action);
        }
        ("config", "show") => return Ok(c),
        ("config", "set") => {
            a.len(4)?;
            return config::update(&dir, |c| {
                let k = a.at(2);
                if matches!(k, "profiles" | "profile") {
                    return Err(Error::input("use profile commands"));
                }
                c.set(
                    k,
                    if k == "mode" {
                        a.at(3).into()
                    } else {
                        J::parse(a.at(3))?
                    },
                );
                Ok(())
            });
        }
        ("profile", "list") => return Ok(config::profiles(&c)),
        ("profile", "show" | "use") => {
            a.len(3)?;
            let name = config::name(a.at(2))?;
            if !c["profiles"].has(name) {
                return Err(Error::input("unknown profile"));
            }
            if a.at(1) == "use" {
                config::update(&dir, |c| {
                    c.set("profile", name);
                    Ok(())
                })?;
            }
            return Ok(c["profiles"][name].clone());
        }
        ("doctor", "") => "doctor",
        ("auth", action @ ("login" | "logout" | "status")) => {
            a.len(2)?;
            if action == "login" {
                if a.has("--non-interactive") {
                    return Err(Error::input("interactive login required"));
                }
                if a.has("--session-only") {
                    if mode != "host" {
                        return Err(Error::input("--session-only requires --mode host"));
                    }
                    p.set("sessionOnly", true);
                }
                let mut options = obj!();
                if a.has("isolated") && a.has("shared-cache") {
                    return Err(Error::input("choose one cache policy"));
                }
                if a.has("isolated") || a.has("shared-cache") {
                    options.set("isolated", a.has("isolated"))
                }
                let name = a.get("profile").unwrap_or(c["profile"].s());
                if a.has("isolated")
                    || (!a.has("shared-cache") && c["profiles"][name]["isolated"].yes())
                {
                    if mode != "host" {
                        return Err(Error::input("isolated profile requires --mode host"));
                    }
                    p.set("sessionOnly", true);
                }
                if a.has("--browser") && a.has("--device-code") {
                    return Err(Error::input("choose a login method"));
                }
                if a.has("--browser") || a.has("--device-code") {
                    options.set("deviceCode", a.has("--device-code"))
                }
                for (flag, k) in [("--client-id", "clientId"), ("--tenant", "tenant")] {
                    if let Some(s) = a.get(flag) {
                        options.set(k, s)
                    }
                }
                if let Some(s) = a.get("--scopes") {
                    options.set(
                        "scopes",
                        s.split(',').map(|v| J::from(v.trim())).collect::<Vec<_>>(),
                    )
                }
                p.set("options", options)
            }
            action
        }
        _ => {
            p = a.graph()?;
            if p["method"].s() != "GET" {
                confirm(a)?
            }
            "graph"
        }
    };
    if op == "login" {
        if mode == "host" {
            grelay_host::call(&dir, "host.status", obj!(), 3)?;
        }
        grelay_core::runtime::ensure(&dir, false)?;
    }
    let start = Instant::now();
    let result = if mode == "host" && op != "doctor" {
        grelay_host::call(&dir, op, p, timeout)
    } else {
        Engine::default().execute(&dir, op, p, timeout, &mut |s| eprintln!("{s}"))
    };
    if a.has("--verbose") || c["verbose"].yes() {
        tracing::info!(
            operation = op,
            mode,
            elapsed_ms = start.elapsed().as_millis() as u64,
            success = result.is_ok(),
            "request"
        )
    }
    let v = result?;
    if a.at(0) == "download" {
        let hex = v["hex"].text()?;
        if !hex.len().is_multiple_of(2) || !hex.is_ascii() {
            return Err(Error::runtime());
        }
        let bytes = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| Error::runtime()))
            .collect::<Result<Vec<_>>>()?;
        fs::File::create_new(a.at(2))?.write_all(&bytes)?;
        return Ok(obj!("bytes"=>bytes.len()as u64));
    }
    Ok(v)
}
fn main() {
    tracing_subscriber::fmt()
        .without_time()
        .with_target(false)
        .with_writer(std::io::stderr)
        .init();
    if let Err(e) = entry() {
        eprintln!("{}", obj!("error"=>e.json()));
        std::process::exit(e.code as i32)
    }
}
fn entry() -> Result<()> {
    let a = Args::parse_from(std::env::args_os())?;
    if (a.has("timezone") && a.at(0) != "calendar")
        || (a.has("state") && !matches!(a.at(0), "delta" | "sync") && !a.has("session"))
        || ((a.has("directory") || a.has("interval")) && a.at(0) != "sync")
        || (a.has("one-page") && a.at(0) != "delta")
        || (a.has("reset") && !matches!(a.at(0), "delta" | "sync"))
        || (matches!(a.at(0), "sync" | "delta") && a.get("output").is_some_and(|fmt| fmt != "json"))
    {
        return Err(Error::input("invalid option for command"));
    }
    if a.at(0) == "get" && a.at(1) == "-" && a.get("--body") == Some("-") {
        return Err(Error::input("cannot read both path and body from stdin"));
    }
    if (a.has("--session-only") || a.has("isolated") || a.has("shared-cache"))
        && (a.at(0), a.at(1)) != ("auth", "login")
    {
        return Err(Error::input("--session-only applies only to auth login"));
    }
    if a.has("--version") || a.at(0) == "version" {
        println!("grelay {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if a.has("--help") || a.at(0).is_empty() || a.at(0) == "help" {
        print!("{HELP}");
        return Ok(());
    }
    if a.at(0) == "completion" {
        println!(
            "{}",
            match a.at(1) {
                "bash" => format!("complete -W '{COMMANDS}' grelay"),
                "zsh" => format!("compdef '_arguments \"1:command:({COMMANDS})\"' grelay"),
                "fish" => format!("complete -c grelay -f -a '{COMMANDS}'"),
                "powershell" => format!(
                    "Register-ArgumentCompleter -Native -CommandName grelay -ScriptBlock {{param($word) '{COMMANDS}'.Split(' ') | Where-Object {{ $_ -like \"$word*\" }} }}"
                ),
                _ => return Err(Error::input("unknown shell")),
            }
        );
        return Ok(());
    }
    let fmt = a.get("--output").unwrap_or("json");
    if !matches!(fmt, "json" | "ascii" | "csv" | "table" | "vba") {
        return Err(Error::input("invalid output"));
    }
    let value = run(&a)?;
    let result = output::render(&value, fmt)?;
    if let Some(path) = a.get("--out") {
        File::create_new(path)?.write_all(result.as_bytes())?
    } else {
        writeln!(io::stdout().lock(), "{result}")?
    }
    Ok(())
}
#[test]
fn dates() {
    assert!(
        calendar("2024-02-29T10:00Z[UTC]".parse().unwrap(), false, "UTC")
            .unwrap()
            .contains("2024-02-29")
    );
    assert!(
        calendar("2024-02-29T10:00Z[UTC]".parse().unwrap(), true, "UTC")
            .unwrap()
            .contains("2024-02-26")
    )
}

#[test]
fn dst() {
    let now = "2026-03-08T12:00Z[UTC]".parse().unwrap();
    let p = calendar(now, false, "America/New_York").unwrap();
    assert!(p.contains("05:00:00Z") && p.ends_with("04:00:00Z"));
    assert!(calendar(jiff::Zoned::now(), false, "unknown/bad").is_err())
}
#[test]
fn cli_options() {
    let args = Args::parse_from([
        "grelay",
        "--mode=host",
        "get",
        "/me",
        "--header",
        "a:1",
        "--header",
        "b:2",
        "--query",
        "k=v",
        "--all",
    ])
    .unwrap();
    assert_eq!(args.at(1), "/me");
    assert_eq!(args.get("--mode"), Some("host"));
    assert!(args.has("--all") && !args.has("--verbose"));
    assert_eq!(args.headers.len(), 2);
    assert_eq!(args.query, ["k=v"]);
    assert!(Args::parse_from(["grelay", "--all", "--all"]).is_err());
    assert!(Args::parse_from(["grelay", "--unknown"]).is_err());
    assert!(Args::parse_from(["grelay", "--body", "-", "request"]).is_ok());
}
