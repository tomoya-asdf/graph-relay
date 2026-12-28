mod http;
mod ipc;
mod pool;
use grelay_core::{Error, J, Result, bounded, config, obj, reply};
pub use ipc::call;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
const TICK: Duration = Duration::from_millis(15);
fn start(dir: &Path) -> Result<J> {
    if call(dir, "host.status", obj!(), 2).is_ok() {
        return Err(Error::new(6, "already running"));
    }
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["host", "serve"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // 端末や呼び出し元が継承可能な匿名パイプを渡した場合、
        // Stdio::null だけではハンドルの継承を防げない。
        unsafe extern "system" {
            fn GetStdHandle(kind: u32) -> *mut std::ffi::c_void;
            fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
        }
        for kind in [-10i32, -11, -12] {
            unsafe {
                SetHandleInformation(GetStdHandle(kind as u32), 1, 0);
            }
        }
        command.creation_flags(0x08000200);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    for _ in 0..150 {
        if child.try_wait()?.is_some() {
            return Err(Error::host());
        }
        if let Ok(r) = call(dir, "host.status", obj!(), 2) {
            return Ok(r);
        }
        thread::sleep(Duration::from_millis(30))
    }
    Err(Error::host())
}
pub fn manage(dir: &Path, what: &str, action: &str) -> Result<J> {
    match (what, action) {
        ("host", "serve") => serve(dir),
        ("host", "start") => start(dir),
        ("host", "stop" | "restart") => {
            let r = call(dir, "host.stop", obj!(), 5)?;
            for _ in 0..100 {
                if config::lock(&dir.join("host.lock")).is_ok() {
                    return if action == "restart" {
                        start(dir)
                    } else {
                        Ok(r)
                    };
                }
                thread::sleep(TICK)
            }
            Err(Error::timeout())
        }
        ("api", "start") => {
            if config::lock(&dir.join("host.lock")).is_ok() {
                start(dir)?;
            }
            call(dir, "api.start", obj!(), 5)
        }
        ("api", "stop") => call(dir, "api.stop", obj!(), 5),
        ("api" | "host", "status") => {
            if config::lock(&dir.join("host.lock")).is_ok() {
                return Ok(obj!("running"=>false));
            }
            call(dir, &format!("{what}.status"), obj!(), 3)
        }
        _ => Err(Error::input("invalid control command")),
    }
}
struct Host<'a> {
    dir: &'a Path,
    pool: pool::Pool,
    api: Option<http::Api>,
    stop: bool,
}
impl Host<'_> {
    fn handle(&mut self, mut req: J, stream: &mut Option<ipc::Stream>) -> Result<J> {
        req.only(&["jsonrpc", "id", "method", "params", "timeout"])?;
        if req["jsonrpc"].s() != "2.0"
            || !(matches!(req["id"], J::Str(_)) || req["id"].n().is_some())
            || req["id"].s().len() > 128
        {
            return Err(Error::input("invalid JSON-RPC envelope"));
        }
        let c = config::load(self.dir)?;
        let timeout = bounded(
            if req.has("timeout") {
                &req["timeout"]
            } else {
                &c["timeout"]
            },
            1,
            3600,
        )?;
        let p = req.take("params");
        p.map()?;
        match req["method"].s() {
            "host.status" => {
                return Ok(
                    obj!("running"=>true,"pid"=>u64::from(std::process::id()),"api"=>self.api.is_some()),
                );
            }
            "host.stop" => {
                if self.pool.busy() {
                    return Err(Error::host());
                }
                self.stop = true;
                return Ok(obj!("running"=>false));
            }
            "api.start" => {
                if self.api.is_none() {
                    self.api = Some(http::Api::start(self.dir, c["port"].n().unwrap() as u16)?)
                }
            }
            "api.stop" => self.api = None,
            "api.status" => (),
            op @ ("login" | "logout" | "status" | "profiles" | "graph" | "delta") => {
                let dir = self.dir.to_owned();
                let id = req["id"].clone();
                let op = op.to_owned();
                let mut socket = stream.as_ref().unwrap().try_clone()?;
                let queued = Instant::now();
                self.pool.submit(self.dir, p, move |engine, p| {
                    let result = if queued.elapsed() >= Duration::from_secs(1) {
                        Err(Error::host())
                    } else {
                        engine.execute(&dir, &op, p, timeout, &mut |line| {
                            let _ = writeln!(socket, "{}", obj!("device"=>line));
                        })
                    };
                    let _ = writeln!(socket, "{}", reply(id, result));
                    ipc::finish(&socket);
                })?;
                stream.take();
                return Ok(J::Null);
            }
            _ => return Err(Error::input("unknown RPC method")),
        }
        Ok(
            obj!("running"=>self.api.is_some(),"port"=>self.api.as_ref().map_or(0u64,|a|u64::from(a.port))),
        )
    }
}
fn serve(dir: &Path) -> Result<J> {
    let _lock = config::lock(&dir.join("host.lock"))?;
    let _ = fs::remove_file(dir.join("api-token.json"));
    let c = config::load(dir)?;
    let idle = Duration::from_secs(c["idle"].n().unwrap());
    let mut host = Host {
        dir,
        pool: pool::Pool::default(),
        api: None,
        stop: false,
    };
    let (accept, connections) = mpsc::sync_channel(4);
    ipc::listen(dir, accept)?;
    let (tx, rx) = mpsc::sync_channel(4);
    let readers = Arc::new(AtomicUsize::new(0));
    thread::spawn(move || {
        for mut s in connections {
            if readers.load(Ordering::Relaxed) >= 8 {
                continue;
            }
            let count = readers.clone();
            count.fetch_add(1, Ordering::Relaxed);
            let tx = tx.clone();
            thread::spawn(move || {
                let req = ipc::request(&mut s);
                let _ = tx.send((s, req, Instant::now()));
                count.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    let mut last = Instant::now();
    while !host.stop && (host.pool.busy() || idle.is_zero() || last.elapsed() < idle) {
        if let Ok((s, r, queued)) = rx.recv_timeout(TICK) {
            let id = r.as_ref().map_or(J::Null, |q| q["id"].clone());
            let mut stream = Some(s);
            let result = r.and_then(|q| {
                if queued.elapsed() > Duration::from_secs(1) {
                    Err(Error::host())
                } else {
                    host.handle(q, &mut stream)
                }
            });
            if result.is_ok() {
                last = Instant::now()
            }
            if let Some(mut s) = stream {
                let response = reply(id, result);
                let writer = thread::spawn(move || {
                    let _ = writeln!(s, "{response}");
                    ipc::finish(&s);
                });
                if host.stop {
                    let _ = writer.join();
                    break;
                }
            }
        }
        if let Some(api) = &mut host.api
            && api.poll(dir, &mut host.pool, c["timeout"].n().unwrap())
        {
            last = Instant::now()
        }
    }
    drop(host);
    for k in ["pipe", "relay.sock"] {
        let _ = fs::remove_file(dir.join(k));
    }
    Ok(obj!("running"=>false))
}
