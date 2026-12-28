//! CLI 引数を検査し、各コマンドを共通の Graph 要求へ変換する。
use super::{calendar::calendar, office};
use grelay_core::{Error, J, LIMIT, Result, config, graph, limited, obj};
use std::{fs::File, io};
pub(super) struct Args {
    pos: Vec<String>,
    opts: clap::ArgMatches,
    pub(super) headers: Vec<String>,
    pub(super) query: Vec<String>,
}
impl Args {
    pub(super) fn parse_from(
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
            "input",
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
    pub(super) fn get(&self, k: &str) -> Option<&str> {
        self.opts
            .get_one::<String>(k.trim_start_matches("--"))
            .map(String::as_str)
    }
    pub(super) fn has(&self, k: &str) -> bool {
        self.opts.value_source(k.trim_start_matches("--"))
            == Some(clap::parser::ValueSource::CommandLine)
    }
    pub(super) fn at(&self, i: usize) -> &str {
        self.pos.get(i).map_or("", String::as_str)
    }
    pub(super) fn len(&self, n: usize) -> Result<()> {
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
    pub(super) fn profile(&self, p: &mut J) -> Result<()> {
        if let Some(name) = self.get("--profile") {
            p.set("profile", config::name(name)?)
        }
        Ok(())
    }
    pub(super) fn graph(&self) -> Result<J> {
        let (m, mut path) = match (self.at(0), self.at(1)) {
            ("request", _) => {
                self.len(1)?;
                let mut q = if self.has("input") {
                    let bytes = limited(io::stdin().lock(), LIMIT)?;
                    office::request(
                        std::str::from_utf8(&bytes).map_err(|_| Error::input("ASCII required"))?,
                    )?
                } else {
                    self.body()?
                };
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
