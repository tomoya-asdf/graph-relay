#[path = "../crates/grelay-cli/examples/mock.rs"]
mod mock;
use grelay_core::{J, obj};
use std::{
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Output},
    time::Duration,
};
struct App {
    dir: PathBuf,
}
impl App {
    fn install() -> Self {
        let dir = env::temp_dir().join(format!("gr-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir_all(dir.join("runtime/powershell")).unwrap();
        fs::create_dir(dir.join("backend")).unwrap();
        fs::create_dir_all(dir.join("modules/Microsoft.Graph.Authentication")).unwrap();
        fs::write(
            dir.join("modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1"),
            "",
        )
        .unwrap();
        fs::write(dir.join("backend/worker.ps1"), "").unwrap();
        fs::copy(
            env!("CARGO_BIN_EXE_grelay"),
            dir.join(format!("grelay{}", env::consts::EXE_SUFFIX)),
        )
        .unwrap();
        fs::copy(
            env::current_exe().unwrap(),
            dir.join(format!(
                "runtime/powershell/pwsh{}",
                env::consts::EXE_SUFFIX
            )),
        )
        .unwrap();
        Self { dir }
    }
    fn cmd(&self) -> Command {
        let mut c = Command::new(self.dir.join(format!("grelay{}", env::consts::EXE_SUFFIX)));
        c.env("GRELAY_HOME", self.dir.join("data"))
            .env_remove("MOCK_MISMATCH");
        c
    }
    fn raw(&self, args: &[&str]) -> Output {
        self.cmd().args(args).output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> J {
        let r = self.raw(args);
        assert!(
            r.status.success(),
            "{args:?} {:?}",
            String::from_utf8_lossy(&r.stderr)
        );
        J::parse(std::str::from_utf8(&r.stdout).unwrap()).unwrap()
    }
    fn fail(&self, args: &[&str], code: i32) {
        let r = self.raw(args);
        assert_eq!(r.status.code(), Some(code), "{args:?} {r:?}");
        assert!(r.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&r.stderr).contains("SECRET"))
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.raw(&["host", "stop"]);
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn http(port: u16, token: &str, extra: &str, body: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let route = if body.is_empty() {
        "GET /health"
    } else {
        "POST /v1/graph/request"
    };
    write!(s,"{route} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
    let mut response = String::new();
    s.read_to_string(&mut response).unwrap();
    response
}
fn test_lite(app: &App) {
    let light = app.dir.join("lite");
    fs::create_dir(&light).unwrap();
    let bin = format!("grelay{}", env::consts::EXE_SUFFIX);
    let exe = light.join(&bin);
    fs::copy(app.dir.join(&bin), &exe).unwrap();
    let home = light.join("state");
    let run = |args: &[&str]| {
        Command::new(&exe)
            .env("GRELAY_HOME", &home)
            .args(args)
            .output()
            .unwrap()
    };
    let doctor = run(&["doctor"]);
    let err = J::parse(std::str::from_utf8(&doctor.stderr).unwrap()).unwrap();
    assert_eq!(doctor.status.code(), Some(5));
    assert_eq!(err["error"]["data"]["missing"].arr().unwrap().len(), 3);
    assert!(!home.join("downloads").exists());
    let missing = run(&["runtime", "install", "--offline"]);
    assert_eq!(missing.status.code(), Some(5));
    let stderr = String::from_utf8(missing.stderr).unwrap();
    let reason = J::parse(stderr.lines().last().unwrap()).unwrap();
    let file = reason["error"]["data"]["file"].text().unwrap();
    fs::write(home.join("downloads").join(file), b"invalid archive").unwrap();
    let bad = run(&["auth", "login", "--device-code"]);
    assert_eq!(bad.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("SHA256 mismatch"));
    assert!(!home.join("binding.json").exists());
    // Populate the Lite cache with the mock worker.
    let cached = PathBuf::from(err["error"]["data"]["directory"].text().unwrap());
    assert!(cached.starts_with(&home));
    for file in [
        format!("runtime/powershell/pwsh{}", env::consts::EXE_SUFFIX),
        "backend/worker.ps1".into(),
        "modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1".into(),
    ] {
        let dst = cached.join(&file);
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::copy(app.dir.join(&file), dst).unwrap();
    }
    assert!(run(&["runtime", "install", "--offline"]).status.success());
    let logged = run(&["auth", "login", "--device-code"]);
    assert!(logged.status.success());
    assert!(String::from_utf8_lossy(&logged.stderr).contains("mock-device-notification"));
    assert!(!String::from_utf8_lossy(&logged.stdout).contains("mock-device-notification"));
    assert!(run(&["get", "/me"]).status.success());
    println!("Lite diagnostics, checksum refusal, cached auth and device notification passed");
}
fn main() {
    if env::args().nth(1).as_deref() == Some("-NoLogo") {
        return mock::main();
    }
    let a = App::install();
    test_lite(&a);
    assert!(a.ok(&["runtime", "install", "--offline"])["fixture"].yes());
    assert!(!a.ok(&["auth", "status"])["authenticated"].yes());
    a.fail(&["get", "/me", "--mode", "host"], 6);
    a.fail(&["post", "/me", "--non-interactive"], 2);
    a.fail(&["get", "//evil"], 2);
    let login = a.ok(&[
        "auth",
        "login",
        "--browser",
        "--profile",
        "work",
        "--scopes",
        "User.Read,Mail.Read",
    ]);
    assert_eq!(login["context"]["authType"].s(), "Delegated");
    a.fail(&["get", "/me"], 3);
    a.ok(&["profile", "use", "work"]);
    assert_eq!(
        a.ok(&["auth", "status"])["context"]["authType"].s(),
        "Delegated"
    );
    assert_eq!(
        a.cmd()
            .env("MOCK_MISMATCH", "1")
            .args(["get", "/me"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(3)
    );
    let first = a.ok(&["get", "/me"]);
    assert_eq!(first["name"].s(), "日本語");
    assert_ne!(first["pid"], a.ok(&["get", "/me"])["pid"]);
    let mut vba = a
        .cmd()
        .args([
            "--mode",
            "direct",
            "--non-interactive",
            "--output",
            "vba",
            "get",
            "-",
            "--timeout",
            "60",
            "--profile=work",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    vba.stdin.take().unwrap().write_all(b"/me").unwrap();
    let rows = vba.wait_with_output().unwrap();
    assert!(rows.status.success() && rows.stdout.is_ascii());
    let text = std::str::from_utf8(&rows.stdout).unwrap();
    assert_eq!(text.lines().count(), 2);
    assert!(text.contains("u65E5672C8A9E"));

    assert_eq!(
        a.ok(&["get", "/page", "--all"])["value"]
            .arr()
            .unwrap()
            .len(),
        2
    );
    a.fail(&["get", "/denied", "--verbose"], 3);
    let file = a.dir.join("file");
    let name = file.to_str().unwrap();
    a.ok(&["download", "/file", name]);
    assert_eq!(fs::read(&file).unwrap(), [0, 97, 255]);
    assert_eq!(
        a.ok(&["upload", "/file", name, "--yes"])["upload"].s(),
        "0061ff"
    );
    let batch = obj!("requests"=>vec![obj!("id"=>"1","method"=>"GET","url"=>"/me")]);
    fs::write(&file, batch.to_string()).unwrap();
    assert_eq!(
        a.ok(&["batch", "--body", name, "--yes"])["body"].s(),
        batch.to_string()
    );
    println!("Direct, files, pagination, batch, profile and failure checks passed");
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    a.ok(&["config", "set", "port", &port.to_string()]);
    a.ok(&["host", "start"]);
    a.fail(&["host", "start"], 6);
    assert!(!a.ok(&["api", "status"])["running"].yes());
    let get = ["get", "/me", "--mode", "host"];
    let h = a.ok(&get);
    assert_eq!(a.ok(&get)["pid"], h["pid"]);
    a.fail(&["get", "/exit", "--mode", "host"], 5);
    assert_ne!(a.ok(&get)["pid"], h["pid"]);
    a.fail(&["get", "/timeout", "--timeout", "1", "--mode", "host"], 7);
    a.ok(&["api", "start"]);
    let path = a.dir.join("data/api-token.json");
    let key = J::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    let token = key.s();
    // A client with an incomplete header must not block other connections or IPC.
    let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
    slow.write_all(b"GET /health HTTP/1.1\r\n").unwrap();
    assert!(http(port, token, "", "").contains("200 OK"));
    assert!(a.ok(&["api", "status"])["running"].yes());
    drop(slow);
    assert!(http(port, "invalid", "", "").contains("403 Forbidden"));
    assert!(http(port, token, "Origin: https://evil\r\n", "").contains("403 Forbidden"));
    assert!(http(port, token, "", "").contains("200 OK"));
    let body = obj!("method"=>"GET","path"=>"/me");
    let result = http(port, token, "", &body.to_string());
    assert!(result.contains("日本語"));
    assert!(
        http(port, token, "", r#"{"method":"GET","path":"//evil"}"#).contains("400 Bad Request")
    );
    a.ok(&["api", "stop"]);
    assert!(!path.exists());
    a.ok(&["host", "restart"]);
    a.ok(&get);
    a.ok(&["auth", "logout"]);
    a.fail(&get, 3);
    a.ok(&["auth", "login", "--mode", "host", "--browser"]);
    a.ok(&["auth", "logout", "--mode", "host"]);
    a.fail(&["auth", "login", "--session-only"], 2);
    let login = [
        "auth",
        "login",
        "--device-code",
        "--mode",
        "host",
        "--session-only",
    ];
    assert_eq!(a.ok(&login)["context"]["cache"].s(), "Process");
    a.ok(&get);
    a.fail(&["get", "/me"], 3);
    a.ok(&["auth", "logout", "--mode", "host"]);
    a.ok(&login);
    a.ok(&["host", "restart"]);
    a.fail(&get, 3);
    assert!(a.ok(&["auth", "logout", "--mode", "host"])["localOnly"].yes());
    assert_eq!(
        a.ok(&["auth", "login"])["context"]["cache"].s(),
        "CurrentUser"
    );
    a.ok(&["auth", "logout"]);
    a.ok(&["host", "stop"]);
    a.fail(&get, 6);
    a.ok(&["config", "set", "idle", "1"]);
    a.ok(&["host", "start"]);
    std::thread::sleep(Duration::from_millis(1600));
    assert!(!a.ok(&["host", "status"])["running"].yes());
    println!("Host IPC reuse, crash, timeout, API guards, restart and logout checks passed")
}
