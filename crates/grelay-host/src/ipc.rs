use grelay_core::{Error, J, LIMIT, RESPONSE, Result};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    sync::mpsc,
    thread,
    time::Duration,
};
#[cfg(windows)]
#[path = "windows.rs"]
mod native;
#[cfg(unix)]
mod native {
    use super::*;
    use std::{
        fs,
        os::unix::net::{UnixListener, UnixStream},
    };
    pub type Stream = UnixStream;
    pub fn random(b: &mut [u8]) -> Result<()> {
        fs::File::open("/dev/urandom")?.read_exact(b)?;
        Ok(())
    }
    pub fn connect(dir: &Path) -> Result<Stream> {
        Ok(Stream::connect(dir.join("relay.sock"))?)
    }
    pub fn listen(dir: &Path, tx: mpsc::SyncSender<Stream>) -> Result<()> {
        let path = dir.join("relay.sock");
        if path.exists() {
            fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(path)?;
        thread::spawn(move || {
            for s in listener.incoming().flatten() {
                if tx.send(s).is_err() {
                    break;
                }
            }
        });
        Ok(())
    }
    pub fn finish(_: &Stream) {}
}
pub use native::{Stream, finish, listen};
pub fn write_key(path: &Path, key: &str) -> Result<()> {
    #[cfg(windows)]
    {
        native::write_key(path, key)
    }
    #[cfg(unix)]
    {
        grelay_core::config::save(path, &J::from(key))
    }
}
pub fn secret() -> Result<String> {
    use std::fmt::Write as _;
    let mut b = [0u8; 32];
    native::random(&mut b)?;
    let mut s = String::new();
    for x in b {
        write!(s, "{x:02x}").unwrap()
    }
    Ok(s)
}
fn read(r: &mut impl BufRead, limit: usize) -> Result<J> {
    let mut s = String::new();
    r.take(limit as u64 + 1).read_line(&mut s)?;
    if s.len() > limit || !s.ends_with('\n') {
        return Err(Error::input("invalid frame"));
    }
    J::parse(&s)
}
pub fn request(s: &mut Stream) -> Result<J> {
    read(&mut BufReader::new(s), LIMIT)
}
pub fn call(dir: &Path, op: &str, p: J, timeout: u64) -> Result<J> {
    let req =
        grelay_core::obj!("jsonrpc"=>"2.0","id"=>1u64,"method"=>op,"params"=>p,"timeout"=>timeout)
            .to_string();
    if req.len() >= LIMIT {
        return Err(Error::input("request too large"));
    }
    let mut s = native::connect(dir).map_err(|_| Error::host())?;
    let (tx, rx) = mpsc::channel();
    let login = op == "login";
    thread::spawn(move || {
        let result = (|| -> Result<J> {
            writeln!(s, "{req}")?;
            let mut input = BufReader::new(s);
            loop {
                let value = read(&mut input, RESPONSE + 4096)?;
                if login && value.has("device") {
                    eprintln!("{}", value["device"].s());
                    continue;
                }
                if value["id"].n() != Some(1) || value["jsonrpc"].s() != "2.0" {
                    return Err(Error::host());
                }
                return grelay_core::from_reply(value);
            }
        })();
        let _ = tx.send(result);
    });
    rx.recv_timeout(Duration::from_secs(timeout + 3))
        .map_err(|_| Error::timeout())?
}
