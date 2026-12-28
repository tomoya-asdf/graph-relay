mod json;
pub use json::J;
pub mod config;
pub mod graph;
pub mod runtime;
pub mod worker;
use std::{
    io::{self, Read},
    path::PathBuf,
};
pub type Result<T> = std::result::Result<T, Error>;
pub const LIMIT: usize = 8 * 1024 * 1024;
pub const RESPONSE: usize = 24 * 1024 * 1024;
#[derive(Debug, thiserror::Error)]
#[error("{}", self.json())]
pub struct Error {
    pub code: u64,
    pub message: String,
    pub data: Option<Box<J>>,
}
impl Error {
    pub fn new(code: u64, msg: &str) -> Self {
        Self {
            code,
            message: msg.into(),
            data: None,
        }
    }
    pub fn input(msg: &str) -> Self {
        Self::new(2, msg)
    }
    pub fn auth() -> Self {
        Self::new(
            3,
            "authentication or profile mismatch; check consent and run auth login",
        )
    }
    pub fn runtime() -> Self {
        Self::new(5, "backend unavailable or incompatible; run doctor")
    }
    pub fn host() -> Self {
        Self::new(6, "host unavailable or busy")
    }
    pub fn timeout() -> Self {
        Self::new(7, "timeout; operation outcome may be unknown")
    }
    pub fn detail(mut self, v: J) -> Self {
        self.data = Some(Box::new(v));
        self
    }
    pub fn json(&self) -> J {
        obj!("code"=>self.code,"message"=>self.message.as_str(),"data"=>self.data.as_deref().cloned().unwrap_or_default())
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Error::timeout(),
            _ => Error::new(5, &format!("I/O error ({:?})", e.kind())),
        }
    }
}
pub fn limited(r: impl Read, max: usize) -> Result<Vec<u8>> {
    let mut v = vec![];
    r.take(max as u64 + 1).read_to_end(&mut v)?;
    if v.len() > max {
        return Err(Error::input("size limit exceeded"));
    }
    Ok(v)
}
pub fn root() -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .ok_or(Error::runtime())?
        .into())
}
pub fn bounded(v: &J, min: u64, max: u64) -> Result<u64> {
    v.n()
        .filter(|n| (min..=max).contains(n))
        .ok_or(Error::input("integer outside allowed range"))
}
pub fn reply(id: J, result: Result<J>) -> J {
    match result {
        Ok(v) => obj!("jsonrpc"=>"2.0","id"=>id,"result"=>v),
        Err(e) => obj!("jsonrpc"=>"2.0","id"=>id,"error"=>e.json()),
    }
}
pub fn from_reply(mut r: J) -> Result<J> {
    if r.has("error") {
        let mut e = r.take("error");
        let mut err = Error::new(e["code"].n().unwrap_or(5), e["message"].s());
        if e["data"] != J::Null {
            err = err.detail(e.take("data"))
        }
        Err(err)
    } else if r.has("result") {
        Ok(r.take("result"))
    } else {
        Err(Error::runtime())
    }
}
