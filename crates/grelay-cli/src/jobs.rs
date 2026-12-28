//! ローカルファイル操作は CLI 内に限定し、外部 API にパスを公開しない。
mod sync;
mod transfer;
use super::{Args, confirm};
use grelay_core::{Error, J, Result, bounded, config, graph, obj, worker::Engine};
use std::path::{Path, PathBuf};
use std::{
    fs,
    io::{self, Write},
};
pub use sync::sync;
pub use transfer::transfer;
fn state(a: &Args, dir: &Path, c: &J) -> Result<(String, PathBuf)> {
    let profile = config::name(a.get("profile").unwrap_or(c["profile"].s()))?;
    let name = config::name(a.get("state").ok_or(Error::input("--state required"))?)?;
    let key = format!("{}-{}", config::key(profile), config::key(name));
    if key.len() > 190 {
        return Err(Error::input("profile and state too long"));
    }
    Ok((
        profile.to_owned(),
        dir.join(format!(
            "{}-{key}.json",
            if a.at(0) == "upload" {
                "upload"
            } else {
                "delta"
            }
        )),
    ))
}
