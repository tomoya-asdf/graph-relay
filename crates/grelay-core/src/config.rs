use crate::{Error, J, Result, bounded, obj};
use std::{
    env,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
pub fn home() -> Result<PathBuf> {
    let path = if let Some(p) = env::var_os("GRELAY_HOME") {
        PathBuf::from(p)
    } else {
        PathBuf::from(
            env::var_os(if cfg!(windows) {
                "LOCALAPPDATA"
            } else {
                "HOME"
            })
            .ok_or(Error::input("missing home"))?,
        )
        .join(if cfg!(windows) {
            "GraphRelay"
        } else {
            ".graph-relay"
        })
    };
    if !path.is_absolute() {
        return Err(Error::input("GRELAY_HOME must be absolute"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        if !path.exists() {
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        let m = fs::symlink_metadata(&path)?;
        if !m.is_dir() || m.uid() != unsafe { geteuid() } || m.permissions().mode() & 0o077 != 0 {
            return Err(Error::input("private user directory (0700) required"));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if !path.exists() {
            match fs::create_dir(&path) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
        }
        if fs::symlink_metadata(&path)?.file_attributes() & 0x400 != 0 {
            return Err(Error::input("unsafe home directory"));
        }
    }
    Ok(path)
}
pub fn lock(path: &Path) -> Result<File> {
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    f.try_lock()
        .map_err(|_| Error::new(6, "session busy; retry later"))?;
    Ok(f)
}
pub fn save(path: &Path, value: &J) -> Result<()> {
    let tmp = path.with_extension(format!("{}.part", std::process::id()));
    let mut opts = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.create_new(true).write(true).open(&tmp)?;
    let res = (|| -> Result<()> {
        writeln!(f, "{value}")?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(tmp);
    }
    res
}
pub fn defaults() -> J {
    obj!("mode"=>"direct","profile"=>"default","profiles"=>obj!("default"=>profile_defaults()),"timeout"=>60u64,"retries"=>2u64,"idle"=>900u64,"port"=>47651u64,"verbose"=>false)
}
pub fn profile_defaults() -> J {
    obj!("scopes"=>vec![J::from("User.Read")],"deviceCode"=>false)
}
pub fn name(s: &str) -> Result<&str> {
    if s.is_empty()
        || s.len() > 64
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    {
        return Err(Error::input("invalid profile name"));
    }
    Ok(s)
}
pub fn validate_profile(v: &J) -> Result<()> {
    v.only(&["scopes", "clientId", "tenant", "deviceCode", "isolated"])?;
    if v.has("isolated") && !matches!(v["isolated"], J::Bool(_)) {
        return Err(Error::input("invalid isolation flag"));
    }
    let scopes = v["scopes"].arr()?;
    if scopes.is_empty() || scopes.len() > 100 || !matches!(v["deviceCode"], J::Bool(_)) {
        return Err(Error::input("invalid scopes or deviceCode"));
    }
    for scope in scopes {
        if scope.s().is_empty()
            || scope.s().len() > 150
            || !scope
                .s()
                .bytes()
                .all(|x| x.is_ascii_alphanumeric() || b"._-".contains(&x))
        {
            return Err(Error::input("invalid delegated scope"));
        }
    }
    for k in ["clientId", "tenant"] {
        if v.has(k)
            && (v[k].s().is_empty()
                || v[k].s().len() > 255
                || !v[k]
                    .s()
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)))
        {
            return Err(Error::input("invalid client or tenant"));
        }
    }
    Ok(())
}
pub fn validate(c: &J) -> Result<()> {
    c.only(&[
        "mode", "profile", "profiles", "timeout", "retries", "idle", "port", "verbose",
    ])?;
    if !matches!(c["mode"].s(), "direct" | "host")
        || !c["profiles"].has(c["profile"].s())
        || !matches!(c["verbose"], J::Bool(_))
    {
        return Err(Error::input("invalid configuration"));
    }
    for (k, v) in c["profiles"].map()? {
        name(k)?;
        validate_profile(v)?;
    }
    bounded(&c["timeout"], 1, 3600)?;
    bounded(&c["retries"], 0, 6)?;
    bounded(&c["idle"], 0, 86400)?;
    bounded(&c["port"], 1024, 65535)?;
    Ok(())
}
pub fn read(path: &Path, default: J) -> Result<J> {
    match fs::read_to_string(path) {
        Ok(s) => J::parse(&s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(default),
        Err(e) => Err(e.into()),
    }
}
pub fn load(dir: &Path) -> Result<J> {
    let c = read(&dir.join("config.json"), defaults())?;
    validate(&c)?;
    Ok(c)
}
fn settings_lock(dir: &Path) -> Result<File> {
    // 別プロファイルのログイン完了時にも設定の更新を失わない。
    let mut attempts = 0;
    let _lock = loop {
        match lock(&dir.join("session.lock")) {
            Ok(file) => break file,
            Err(e) if e.code == 6 && attempts < 50 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(e),
        }
    };
    Ok(_lock)
}
pub fn update(dir: &Path, f: impl FnOnce(&mut J) -> Result<()>) -> Result<J> {
    let _lock = settings_lock(dir)?;
    let mut c = load(dir)?;
    f(&mut c)?;
    validate(&c)?;
    save(&dir.join("config.json"), &c)?;
    Ok(c)
}
pub fn profiles(c: &J) -> J {
    obj!("active"=>c["profile"].clone(),"profiles"=>c["profiles"].map().unwrap().keys().cloned().map(J::from).collect::<Vec<_>>())
}

/// 大文字小文字を区別しないファイルシステムでも衝突しない名前。
pub fn key(name: &str) -> String {
    name.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}
pub fn binding(dir: &Path, profile: &str) -> PathBuf {
    dir.join(format!("binding-{}.json", key(profile)))
}
pub fn migrate(dir: &Path) -> Result<()> {
    let old = dir.join("binding.json");
    if !old.exists() {
        return Ok(());
    }
    let _lock = settings_lock(dir)?;
    let record = read(&old, J::Null)?;
    if record != J::Null {
        let dest = binding(dir, name(record["profile"].text()?)?);
        if dest.exists() {
            return Err(Error::new(3, "conflicting legacy session"));
        }
        fs::rename(old, dest)?;
    } else if old.exists() {
        fs::remove_file(old)?
    }
    Ok(())
}
