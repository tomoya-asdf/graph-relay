use crate::{Error, J, RESPONSE, Result, config, from_reply, graph, obj, runtime};
use std::{
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout},
    runtime::{Builder, Runtime},
};
struct Worker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    executor: Runtime,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.executor.block_on(self.child.kill());
    }
}
impl Worker {
    fn spawn(browser_login: bool) -> Result<Self> {
        let root = runtime::resolve()?;
        let runtime = root.join("runtime/powershell");
        let exe = runtime::pwsh(&root);
        let script = root.join("backend/worker.ps1");
        let mut cmd = Command::new(exe);
        cmd.current_dir(&root)
            .env("PSModulePath", runtime.join("Modules"))
            .env("POWERSHELL_TELEMETRY_OPTOUT", "1")
            .env("POWERSHELL_UPDATECHECK", "Off")
            .args(["-NoLogo", "-NoProfile", "-NonInteractive"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_CONSOLE: u32 = 0x10;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            unsafe extern "system" {
                fn GetConsoleWindow() -> *mut std::ffi::c_void;
            }
            cmd.args(["-ExecutionPolicy", "RemoteSigned"]);
            if !browser_login {
                cmd.creation_flags(CREATE_NO_WINDOW);
            } else if unsafe { GetConsoleWindow() }.is_null() {
                // WAM は親ウィンドウを必要とする。切り離された Host では
                // 専用コンソールだけを非表示にし、利用者の画面には触れない。
                cmd.creation_flags(CREATE_NEW_CONSOLE)
                    .args(["-WindowStyle", "Hidden"]);
            }
        }
        #[cfg(not(windows))]
        let _ = browser_login;
        cmd.arg("-File")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let executor = Builder::new_current_thread().enable_all().build()?;
        let mut child = {
            let _guard = executor.enter();
            tokio::process::Command::from(cmd).kill_on_drop(true).spawn()
                .map_err(|_|Error::new(5,"failed to start bundled PowerShell; check executable permissions and native dependencies"))?
        };
        let input = child.stdin.take().ok_or(Error::runtime())?;
        let output = BufReader::new(child.stdout.take().ok_or(Error::runtime())?);
        Ok(Self {
            child,
            input,
            output,
            executor,
        })
    }
    fn send(
        &mut self,
        method: &str,
        params: J,
        end: Instant,
        notify: &mut dyn FnMut(&str),
    ) -> Result<J> {
        let mut line =
            obj!("jsonrpc"=>"2.0","id"=>1u64,"method"=>method,"params"=>params).to_string();
        line.push('\n');
        if Instant::now() >= end {
            return Err(Error::timeout());
        }
        let input = &mut self.input;
        let output = &mut self.output;
        let exchange = async {
            input.write_all(line.as_bytes()).await?;
            input.flush().await?;
            loop {
                let mut s = String::new();
                (&mut *output)
                    .take((RESPONSE * 2) as u64)
                    .read_line(&mut s)
                    .await?;
                if !s.ends_with('\n') {
                    return Err(Error::runtime());
                }
                let v = J::parse(&s).map_err(|_| Error::runtime())?;
                if method == "transfer"
                    && let (Some(done), Some(total)) = (v["progress"].n(), v["total"].n())
                {
                    notify(&format!("{done}/{total} bytes"));
                    continue;
                }
                if v.has("device") && method == "login" {
                    notify(v["device"].text()?);
                    continue;
                }
                if v["id"].n() != Some(1) || v["jsonrpc"].s() != "2.0" {
                    return Err(Error::runtime());
                }
                return from_reply(v);
            }
        };
        self.executor.block_on(async {
            tokio::time::timeout_at(end.into(), exchange)
                .await
                .map_err(|_| Error::timeout())?
        })
    }
}
#[derive(Default)]
pub struct Engine {
    worker: Option<Worker>,
    binding: J,
}
impl Engine {
    pub fn pinned(&self) -> bool {
        self.binding["identity"]["cache"].s() == "Process" && self.worker.is_some()
    }
    pub fn reset(&mut self) {
        self.worker = None;
        self.binding = J::Null
    }
    fn send(&mut self, m: &str, p: J, end: Instant, notify: &mut dyn FnMut(&str)) -> Result<J> {
        if self.worker.is_none() {
            self.worker = Some(Worker::spawn(m == "login" && !p["deviceCode"].yes())?)
        }
        let r = self.worker.as_mut().unwrap().send(m, p, end, notify);
        if r.is_err() {
            self.reset()
        }
        r
    }
    pub fn execute(
        &mut self,
        dir: &Path,
        op: &str,
        p: J,
        timeout: u64,
        notify: &mut dyn FnMut(&str),
    ) -> Result<J> {
        let mut p = p;
        let generation = if op == "delta" {
            Some(p.take("generation"))
        } else {
            None
        };
        let end = Instant::now() + Duration::from_secs(timeout);
        if op == "doctor" {
            return self.send("doctor", obj!(), end, notify);
        }
        config::migrate(dir)?;
        let c = config::load(dir)?;
        if op == "profiles" {
            return Ok(config::profiles(&c));
        }
        match op {
            "graph" | "delta" => graph::validate(&p)?,
            "transfer" => graph::path(p["path"].text()?)?,
            "login" => p.only(&["profile", "options", "sessionOnly"])?,
            "status" | "logout" => p.only(&["profile"])?,
            _ => return Err(Error::input("unknown operation")),
        }
        let profile = if p.has("profile") {
            config::name(p["profile"].text()?)?
        } else {
            c["profile"].text()?
        }
        .to_owned();
        let file = config::binding(dir, &profile);
        let _lock = config::lock(&file.with_extension("lock"))?;
        let c = config::load(dir)?;
        let b = config::read(&file, J::Null)?;
        if b != self.binding {
            self.reset()
        }
        if b != J::Null && b["profile"].s() != profile {
            return Err(Error::new(3, "profile binding mismatch"));
        }
        let mut options = c["profiles"][&profile].clone();
        if op == "login" {
            if options == J::Null {
                options = config::profile_defaults()
            }
            if p.has("options") {
                for (k, v) in p["options"].map()? {
                    options.set(k, v.clone())
                }
            }
            config::validate_profile(&options)?;
            let mut login = options.clone();
            if p.has("sessionOnly") {
                if !matches!(p["sessionOnly"], J::Bool(_)) {
                    return Err(Error::input("sessionOnly must be a boolean"));
                }
                login.set("sessionOnly", p["sessionOnly"].clone());
            }
            if options["isolated"].yes() && !login["sessionOnly"].yes() {
                return Err(Error::input("isolated profile requires a Host session"));
            }
            self.reset();
            config::save(&file, &J::Null)?;
            let info = self.send("login", login, end, notify)?;
            check_identity(&info, &J::Null)?;
            if options["isolated"].yes() && info["cache"].s() != "Process" {
                self.reset();
                return Err(Error::auth());
            }
            config::update(dir, |current| {
                let mut profiles = current.take("profiles");
                profiles.set(&profile, options.clone());
                current.set("profiles", profiles);
                Ok(())
            })?;
            let epoch = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_string();
            let binding = obj!("profile"=>profile.as_str(),"identity"=>info.clone(),"options"=>options,"generation"=>epoch);
            config::save(&file, &binding)?;
            self.binding = binding;
            return Ok(obj!("authenticated"=>true,"profile"=>profile,"context"=>info));
        }
        if b == J::Null {
            return if op == "status" {
                Ok(obj!("profile"=>profile,"authenticated"=>false))
            } else {
                Err(Error::auth())
            };
        }
        if options != b["options"] && op != "logout" {
            return Err(Error::auth());
        }
        if let Some(g) = generation
            && (g != b["generation"] || p["method"].s() != "GET")
        {
            return Err(Error::auth());
        }
        let expected = &b["identity"];
        // プロセス限定の認証をユーザーの共有キャッシュから復元しない。
        if self.worker.is_none() && expected["cache"].s() == "Process" {
            if op == "logout" {
                config::save(&file, &J::Null)?;
                return Ok(obj!("authenticated"=>false,"localOnly"=>true));
            }
            return Err(Error::new(
                3,
                "session belongs to a Host worker; use --mode host or log in again if it stopped",
            ));
        }
        if op == "logout" {
            // SDK の復元に失敗してもローカルの関連付けを解除する。
            // 別アカウントの接続は解除しない。
            config::save(&file, &J::Null)?;
        }
        if self.worker.is_none() {
            let mut resume = b["options"].clone();
            resume.set(
                "accountSource",
                expected["accountSource"]
                    .text()
                    .map_err(|_| Error::auth())?,
            );
            let identity = self.send("resume", resume, end, notify)?;
            if let Err(e) = check_identity(&identity, expected) {
                self.reset();
                return Err(e);
            }
            self.binding = b.clone();
        }
        if op == "logout" {
            let r = self.send("logout", expected.clone(), end, notify);
            self.reset();
            return r;
        }
        if op == "status" {
            let info = self.send("status", J::Null, end, notify)?;
            if let Err(e) = check_identity(&info, expected) {
                self.reset();
                return Err(e);
            }
            return Ok(obj!("profile"=>profile,"authenticated"=>true,"context"=>info));
        };
        if op == "transfer" {
            let mut request = p;
            request.set("identity", expected.clone());
            request.set("generation", b["generation"].text()?);
            return self.send("transfer", request, end, notify);
        }
        graph::run(
            p,
            c["retries"].n().unwrap(),
            |q| {
                let mut req = q.clone();
                if req.has("body") {
                    let json = req.take("body").to_string();
                    req.set("bodyJson", json)
                }
                req.set("version", graph::version(q));
                req.set("identity", expected.clone());
                let mut r = self.send("graph", req, end, notify)?;
                if r.has("bodyJson") {
                    let raw = r.take("bodyJson");
                    let data = if raw.s().is_empty() {
                        J::Null
                    } else {
                        J::parse(raw.s()).unwrap_or(raw)
                    };
                    r.set("body", data);
                }
                Ok(r)
            },
            |s| {
                if end.saturating_duration_since(Instant::now()) <= Duration::from_secs(s) {
                    return Err(Error::timeout());
                }
                thread::sleep(Duration::from_secs(s));
                Ok(())
            },
        )
    }
}
fn check_identity(v: &J, expected: &J) -> Result<()> {
    let source = v["accountSource"].s();
    if !matches!(source, "Account" | "HomeAccountId" | "GraphUserId")
        || (expected != &J::Null && source != expected["accountSource"].s())
    {
        return Err(Error::auth());
    }
    // 個人アカウントでは組織に所属しない場合がある。
    // Graph ユーザー ID と明示的な null の組だけを認め、再開時も照合する。
    if !v.has("tenant") || (expected != &J::Null && !expected.has("tenant")) {
        return Err(Error::auth());
    }
    if v["tenant"] == J::Null {
        if source != "GraphUserId" || (expected != &J::Null && expected["tenant"] != J::Null) {
            return Err(Error::auth());
        }
    } else if v["tenant"].s().trim().is_empty()
        || (expected != &J::Null && !v["tenant"].s().eq_ignore_ascii_case(expected["tenant"].s()))
    {
        return Err(Error::auth());
    }
    for k in ["account", "clientId"] {
        if v[k].s().is_empty()
            || expected != &J::Null && !v[k].s().eq_ignore_ascii_case(expected[k].s())
        {
            return Err(Error::auth());
        }
    }
    Ok(())
}
#[test]
fn identity() {
    let a = obj!("tenant"=>"x","account"=>"a","clientId"=>"i","accountSource"=>"Account");
    let mut personal =
        obj!("tenant"=>J::Null,"account"=>"a","clientId"=>"i","accountSource"=>"GraphUserId");
    assert!(check_identity(&personal, &J::Null).is_ok());
    assert!(check_identity(&personal, &personal).is_ok());
    let mut org = personal.clone();
    org.set("tenant", "x");
    assert!(check_identity(&personal, &org).is_err());
    assert!(check_identity(&org, &personal).is_err());
    personal.set("accountSource", "HomeAccountId");
    assert!(check_identity(&personal, &J::Null).is_err());
    let mut b = a.clone();
    assert!(check_identity(&a, &b).is_ok());
    b.take("accountSource");
    assert!(check_identity(&b, &J::Null).is_err());
    assert!(check_identity(&a, &b).is_err());
    b.set("accountSource", "HomeAccountId");
    assert!(check_identity(&b, &a).is_err());
    assert!(check_identity(&b, &b).is_ok());
    b = a.clone();
    for k in ["tenant", "account", "clientId"] {
        b.set(k, "y");
        assert!(check_identity(&a, &b).is_err());
        b = a.clone()
    }
}
