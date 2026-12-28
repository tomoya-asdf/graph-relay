mod args;
mod calendar;
mod jobs;
mod office;
mod output;
mod settings;
use args::Args;
use grelay_core::{Error, J, Result, bounded, config, graph, obj, worker::Engine};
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
  grelay request --input vba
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
// 通常要求と差分取得で同じ経路を選択する。Direct の連続要求では Worker を再利用する。
fn dispatch(
    engine: &mut Engine,
    dir: &std::path::Path,
    mode: &str,
    op: &str,
    p: J,
    timeout: u64,
) -> Result<J> {
    if mode == "host" && op != "doctor" {
        grelay_host::call(dir, op, p, timeout)
    } else {
        engine.execute(dir, op, p, timeout, &mut |s| eprintln!("{s}"))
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
        ("config" | "profile", _) => return settings::manage(a, &dir, c),
        ("doctor", "") => "doctor",
        ("auth", action @ ("login" | "logout" | "status")) => {
            a.len(2)?;
            if action == "login" {
                settings::login(a, &c, mode, &mut p)?;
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
    let result = dispatch(&mut Engine::default(), &dir, mode, op, p, timeout);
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
    if (a.has("input") && (a.get("input") != Some("vba") || a.at(0) != "request" || a.has("body")))
        || (a.has("timezone") && a.at(0) != "calendar")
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
