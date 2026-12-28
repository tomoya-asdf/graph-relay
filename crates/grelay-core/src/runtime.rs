//! 同梱版と初回セットアップで同じ固定バージョンを使用し、
//! アーカイブの内容を実行する前に検証する。
use crate::{Error, J, Result, config, obj, root};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
const SPEC: &str = include_str!("../powershell/runtime.json");
const WORKER: &[u8] = include_bytes!("../powershell/worker.ps1");
const INSTALL: &[u8] = include_bytes!("../powershell/install-module.ps1");
const MODULE: &str = "modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1";
const SCRIPT: &str = "backend/worker.ps1";
pub fn rid() -> Result<String> {
    let os = match env::consts::OS {
        "windows" => "win",
        "macos" => "osx",
        "linux" => "linux",
        _ => return Err(Error::new(5, "unsupported OS")),
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err(Error::new(5, "unsupported CPU")),
    };
    Ok(format!("{os}-{arch}"))
}
pub fn spec() -> J {
    J::parse(SPEC).expect("invalid embedded runtime manifest")
}
pub fn pwsh(base: &Path) -> PathBuf {
    base.join("runtime/powershell")
        .join(format!("pwsh{}", env::consts::EXE_SUFFIX))
}
fn cache_root(home: &Path) -> Result<PathBuf> {
    let m = spec();
    Ok(home.join(format!(
        "backend-{}-{}-{}-{}-r2",
        env!("CARGO_PKG_VERSION"),
        rid()?,
        m["powershell"].s(),
        m["module"].s()
    )))
}
fn bundled(base: &Path) -> bool {
    base.join("manifest.json").is_file() || pwsh(base).is_file()
}
fn check(base: &Path, portable: bool) -> Result<()> {
    let missing = [
        pwsh(base),
        base.join(SCRIPT),
        base.join("backend/transfer.ps1"),
        base.join("backend/transport.ps1"),
        base.join(MODULE),
    ]
    .into_iter()
    .filter(|p| !p.is_file())
    .map(|p| {
        J::from(
            p.strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/"),
        )
    })
    .collect::<Vec<_>>();
    if !missing.is_empty() {
        let msg = if portable {
            "incomplete portable package; extract the full ZIP again"
        } else {
            "runtime missing; run grelay runtime install or grelay auth login --device-code"
        };
        return Err(Error::new(5, msg)
            .detail(obj!("missing"=>missing,"directory"=>base.to_string_lossy().into_owned())));
    }
    Ok(())
}
pub fn resolve() -> Result<PathBuf> {
    let base = root()?;
    let portable = bundled(&base);
    let path = if portable {
        base
    } else {
        cache_root(&config::home()?)?
    };
    check(&path, portable)?;
    Ok(path)
}
pub fn system_tool(name: &str) -> Command {
    #[cfg(windows)]
    {
        let root = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Command::new(
            PathBuf::from(root)
                .join("System32")
                .join(format!("{name}.exe")),
        )
    }
    #[cfg(not(windows))]
    {
        let path = Path::new("/usr/bin").join(name);
        Command::new(if path.is_file() {
            path
        } else {
            Path::new("/bin").join(name)
        })
    }
}
pub fn sha256(file: &Path) -> Result<String> {
    let mut cmd = if cfg!(windows) {
        let mut c = system_tool("certutil");
        c.arg("-hashfile").arg(file).arg("SHA256");
        c
    } else if cfg!(target_os = "macos") {
        let mut c = system_tool("shasum");
        c.args(["-a", "256"]).arg(file);
        c
    } else {
        let mut c = system_tool("sha256sum");
        c.arg(file);
        c
    };
    let bad = || Error::new(5, "SHA256 check failed; check the system checksum tool");
    let output = cmd.output().map_err(|_| bad())?;
    if !output.status.success() {
        return Err(bad());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_ascii_whitespace()
        .find(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(bad)?
        .to_ascii_uppercase())
}
fn fetch(cache: &Path, file: &str, url: &str, offline: bool) -> Result<PathBuf> {
    let path = cache.join(file);
    if path.is_file() {
        return Ok(path);
    }
    if offline {
        return Err(Error::new(5, "missing offline dependency").detail(obj!("file"=>file)));
    }
    let temp = cache.join(format!("{file}.part"));
    let status = system_tool("curl")
        .args([
            "--disable",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--fail",
            "--silent",
            "--location",
            "--connect-timeout",
            "15",
            "--max-time",
            "180",
            "--retry",
            "1",
            "--output",
        ])
        .arg(&temp)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| Error::new(5, "curl is required for runtime setup"))?;
    if !status.success() {
        let _ = fs::remove_file(temp);
        return Err(Error::new(
            5,
            "runtime download failed; check HTTPS access or use the full package",
        )
        .detail(obj!("url"=>url,"curlCode"=>status.code().unwrap_or(0)as u64)));
    }
    fs::rename(temp, &path)?;
    Ok(path)
}
pub fn provision(stage: &Path, cache: &Path, offline: bool) -> Result<()> {
    let m = spec();
    let target = rid()?;
    let v = m["powershell"].text()?;
    let module = m["module"].text()?;
    fs::create_dir_all(cache)?;
    let _lock = config::lock(&cache.join("fetch.lock"))?;
    let file = if cfg!(windows) {
        format!("PowerShell-{v}-{target}.zip")
    } else {
        format!("powershell-{v}-{target}.tar.gz")
    };
    let archive = fetch(
        cache,
        &file,
        &format!("https://github.com/PowerShell/PowerShell/releases/download/v{v}/{file}"),
        offline,
    )?;
    if sha256(&archive)? != m["sha256"][&target].text()? {
        return Err(
            Error::new(5, "PowerShell SHA256 mismatch; replace the cached archive")
                .detail(obj!("file"=>file)),
        );
    }
    let gallery = "https://www.powershellgallery.com/api/v2";
    fetch(
        cache,
        &format!("graph-{module}.xml"),
        &format!("{gallery}/Packages(Id='Microsoft.Graph.Authentication',Version='{module}')"),
        offline,
    )?;
    fetch(
        cache,
        &format!("graph-{module}.nupkg"),
        &format!("{gallery}/package/Microsoft.Graph.Authentication/{module}"),
        offline,
    )?;
    let dir = stage.join("runtime/powershell");
    fs::create_dir_all(&dir)?;
    if !system_tool("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(&dir)
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err(Error::new(
            5,
            "PowerShell extraction failed; check tar and free disk space",
        ));
    }
    let exe = pwsh(stage);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755))?;
    }
    let installer = stage.join("install-module.ps1");
    fs::write(&installer, INSTALL)?;
    let mut cmd = Command::new(&exe);
    if cfg!(windows) {
        cmd.args(["-ExecutionPolicy", "RemoteSigned"]);
    }
    let result = cmd
        .current_dir(stage)
        .env("PSModulePath", dir.join("Modules"))
        .env("POWERSHELL_TELEMETRY_OPTOUT", "1")
        .env("POWERSHELL_UPDATECHECK", "Off")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
        .arg(&installer)
        .arg("-Cache")
        .arg(cache)
        .arg("-Version")
        .arg(module)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| Error::new(5, "could not start the downloaded PowerShell runtime"))?;
    fs::remove_file(installer)?;
    if !result.status.success() {
        return Err(Error::new(
            5,
            match result.status.code() {
                Some(11) => {
                    "Graph module SHA512 mismatch or invalid Gallery metadata; replace cached graph files"
                }
                Some(12) => "Graph module extraction or import failed",
                _ => {
                    "PowerShell setup failed; check runtime dependencies and script execution policy"
                }
            },
        ));
    }
    fs::create_dir_all(stage.join("backend"))?;
    fs::write(stage.join(SCRIPT), WORKER)?;
    fs::write(
        stage.join("backend/transport.ps1"),
        include_bytes!("../powershell/transport.ps1"),
    )?;
    fs::write(
        stage.join("backend/transfer.ps1"),
        include_bytes!("../powershell/transfer.ps1"),
    )?;
    check(stage, true)
}
/// Called by explicit install and interactive CLI login only, never by REST.
pub fn ensure(home: &Path, offline: bool) -> Result<()> {
    let base = root()?;
    if bundled(&base) {
        return check(&base, true);
    }
    let dest = cache_root(home)?;
    if dest.exists() {
        return check(&dest, false);
    }
    let _lock = config::lock(&home.join("install.lock"))?;
    if dest.exists() {
        return check(&dest, false);
    }
    let stage = home.join(format!(
        ".install-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir(&stage)?;
    eprintln!(
        "GraphRelay: preparing PowerShell {} and Microsoft.Graph.Authentication {}...",
        spec()["powershell"].s(),
        spec()["module"].s()
    );
    let result = provision(&stage, &home.join("downloads"), offline)
        .and_then(|_| Ok(fs::rename(&stage, &dest)?));
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result
}
#[test]
fn pins() {
    let m = spec();
    assert_eq!(m["sha256"].map().unwrap().len(), 6);
    for d in m["sha256"].map().unwrap().values() {
        assert_eq!(d.s().len(), 64)
    }
    let worker = std::str::from_utf8(WORKER).unwrap();
    assert!(worker.contains(m["powershell"].s()) && worker.contains(m["module"].s()))
}
