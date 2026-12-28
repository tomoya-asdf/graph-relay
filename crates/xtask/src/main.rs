use grelay_core::runtime::{self, sha256, system_tool};
use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CLIENT_FILES: &[&str] = &[
    "LICENSE",
    "clients/vba/GraphRelayClient.cls",
    "clients/vba/GraphRelayExcel.bas",
    "clients/python/graphrelay.py",
    "examples/python/client.py",
    "examples/python/cli.py",
    "examples/csharp/Program.cs",
    "examples/rust/ipc.rs",
    "examples/typescript/rest.ts",
    "examples/vba/AccessExample.bas",
    "examples/vba/ExcelExample.bas",
    "docs/python.md",
    "docs/office.md",
    "docs/interfaces.md",
    "docs/cli.md",
    "docs/design.md",
];

fn run(c: &mut Command) -> Result<()> {
    if !c.status()?.success() {
        return Err(format!("failed: {c:?}").into());
    }
    Ok(())
}
fn copy_files(base: &Path, files: &[&str]) -> Result<()> {
    for name in files {
        let path = base.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(name, path)?;
    }
    Ok(())
}
// 両エディションに各依存クレートのライセンスを収録する。
fn rust_notices(base: &Path) -> Result<()> {
    use std::fmt::Write;
    let result = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--offline", "--locked"])
        .output()?;
    if !result.status.success() {
        return Err("cargo metadata failed; run cargo fetch --locked".into());
    }
    let metadata = grelay_core::J::parse(std::str::from_utf8(&result.stdout)?)?;
    let mut notices =
        String::from("Rust dependencies (including build and target-specific packages)\n");
    for pkg in metadata["packages"].arr()? {
        if pkg["source"].s().is_empty() {
            continue;
        }
        let dir = Path::new(pkg["manifest_path"].text()?)
            .parent()
            .ok_or("missing package directory")?;
        writeln!(
            notices,
            "\n===== {} {} | {} =====",
            pkg["name"].text()?,
            pkg["version"].text()?,
            pkg["license"].s()
        )?;
        let mut files = Vec::new();
        for entry in fs::read_dir(dir)? {
            let file = entry?;
            let name = file.file_name().to_string_lossy().to_ascii_uppercase();
            if file.file_type()?.is_file()
                && ["LICENSE", "LICENCE", "NOTICE", "COPYING", "COPYRIGHT"]
                    .iter()
                    .any(|p| name.starts_with(p))
            {
                files.push(file.path());
            }
        }
        files.sort();
        for path in files {
            writeln!(notices, "{}", String::from_utf8_lossy(&fs::read(path)?))?;
        }
    }
    fs::write(base.join("THIRD-PARTY-NOTICES.txt"), notices)?;
    Ok(())
}
fn artifact(dir: &Path, name: &str) -> PathBuf {
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    dir.join(format!("GraphRelay-{VERSION}-{name}.{ext}"))
}
fn checksum(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.sha256", path.display()))
}
fn archive(base: &Path, path: &Path) -> Result<()> {
    // ZIP の先頭が「./」だと Explorer では中身が見えない。
    // サブディレクトリを含め、直下の実際の項目名を tar に渡す。
    let mut members = fs::read_dir(base)?
        .map(|e| e.map(|entry| entry.file_name()))
        .collect::<std::io::Result<Vec<_>>>()?;
    if members.is_empty() {
        return Err("cannot package an empty directory".into());
    }
    members.sort();
    let mut tar = system_tool("tar");
    tar.arg(if cfg!(windows) { "-acf" } else { "-czf" })
        .arg(path)
        .arg("-C")
        .arg(base)
        .arg("--")
        .args(members);
    run(&mut tar)?;
    fs::write(
        checksum(path),
        format!(
            "{}  {}\n",
            sha256(path)?,
            path.file_name().unwrap().to_string_lossy()
        ),
    )?;
    Ok(())
}
fn validate_listing(listing: &[u8]) -> Result<()> {
    let mut has_file = false;
    for entry in String::from_utf8_lossy(listing).lines() {
        let mut parts = entry.split(['/', '\\']);
        if matches!(parts.next(), None | Some("" | "." | "..")) || parts.any(|p| p == "..") {
            return Err(format!("invalid archive member: {entry}").into());
        }
        has_file |= !entry.ends_with(['/', '\\']);
    }
    if !has_file {
        return Err("archive contains no files".into());
    }
    Ok(())
}

fn unpack(path: &Path, base: &Path) -> Result<()> {
    let digest = fs::read_to_string(checksum(path))?;
    if digest.split_whitespace().next() != Some(sha256(path)?.as_str()) {
        return Err("archive checksum mismatch".into());
    }
    // 展開すると問題の接頭辞が消えるため、展開前にも検査する。
    let listing = system_tool("tar").arg("-tf").arg(path).output()?;
    if !listing.status.success() {
        return Err(format!("cannot list {}", path.display()).into());
    }
    validate_listing(&listing.stdout)?;
    fs::create_dir_all(base)?;
    run(system_tool("tar").arg("-xf").arg(path).arg("-C").arg(base))
}
fn readmes() -> Result<(String, String)> {
    let source = fs::read_to_string("README.md")?;
    let (usage, rest) = source
        .split_once("<!-- clients -->")
        .ok_or("README missing clients marker")?;
    let (clients, _) = rest
        .split_once("<!-- development -->")
        .ok_or("README missing development marker")?;
    if usage.trim().is_empty() || clients.trim().is_empty() {
        return Err("empty README section".into());
    }
    Ok((usage.to_owned(), format!("{usage}{clients}")))
}

fn verify(stage: &Path, dir: &Path, name: &str, lite: bool) -> Result<()> {
    let base = stage.join("expanded");
    unpack(&artifact(dir, name), &base)?;
    for path in [
        "README.md",
        "LICENSE",
        "docs/cli.md",
        "THIRD-PARTY-NOTICES.txt",
    ] {
        if !base.join(path).is_file() {
            return Err(format!("package missing {path}").into());
        }
    }
    for path in [
        "Cargo.toml",
        "Cargo.lock",
        ".github",
        "crates",
        "xtask",
        "tests",
        "examples",
        "clients",
        "src",
    ] {
        if base.join(path).exists() {
            return Err("source files in runtime package".into());
        }
    }
    let exe = base.join(format!("grelay{}", env::consts::EXE_SUFFIX));
    let mut cli = Command::new(exe);
    cli.env("GRELAY_HOME", stage.join("smoke-home"))
        .env("PSModulePath", "");
    if lite {
        run(cli.args(["get", "/me", "--dry-run"]))?;
    } else {
        run(cli.arg("doctor"))?;
    }
    let extra = stage.join("expanded-clients");
    unpack(&artifact(dir, "clients"), &extra)?;
    let (usage, clients) = readmes()?;
    if fs::read_to_string(base.join("README.md"))? != usage
        || fs::read_to_string(extra.join("README.md"))? != clients
    {
        return Err("packaged README mismatch".into());
    }
    for path in CLIENT_FILES {
        if fs::read(extra.join(path))? != fs::read(path)? {
            return Err(format!("client file mismatch: {path}").into());
        }
    }
    Ok(())
}
// すべて一時ディレクトリまたは利用者が明示した専用環境で起動する。
fn test_tools(args: &[String]) -> Result<()> {
    let pwsh = env::var_os("GRELAY_PWSH").unwrap_or_else(|| "pwsh".into());
    let python = env::var_os("GRELAY_PYTHON").unwrap_or_else(|| "python".into());
    let cargo = || Command::new(env!("CARGO"));
    match args.first().map(String::as_str) {
        Some("all") if args.len() == 1 => {
            run(cargo().args(["test", "--workspace", "--locked", "--offline"]))?;
            for script in [
                "tests/worker.ps1",
                "tests/install-module.ps1",
                "tests/transfer.ps1",
            ] {
                run(Command::new(&pwsh).args(["-NoProfile", "-File", script]))?;
            }
            run(cargo().args([
                "build",
                "--locked",
                "--offline",
                "-p",
                "grelay-cli",
                "--bins",
                "--example",
                "mock",
            ]))?;
            run(Command::new(python).args(["-B", "tests/python_client.py"]))
        }
        Some("coverage") => run(cargo().args([
            "llvm-cov",
            "--locked",
            "--workspace",
            "--lcov",
            "--output-path",
            "target/lcov.info",
        ])),
        Some("audit") => run(cargo().arg("audit")),
        Some("bench") => run(cargo().env("GRELAY_BENCH", "1").args([
            "test",
            "--release",
            "--locked",
            "--offline",
            "-p",
            "grelay-cli",
            "--test",
            "integration",
        ])),
        Some("live") if args.len() == 2 || (args.len() == 3 && args[2] == "--device-code") => {
            live(Path::new(&args[1]), args.len() == 3)
        }
        _ => Err("test [all|coverage|audit|bench|live ABSOLUTE_EXE [--device-code]]".into()),
    }
}

// 実認証は明示指定時だけ。識別子やレスポンスをログに残さない。
fn live(exe: &Path, device: bool) -> Result<()> {
    use grelay_core::J;
    if !exe.is_absolute() || env::var_os("GRELAY_HOME").is_none() {
        return Err("set GRELAY_HOME and specify an absolute executable".into());
    }
    let call = |args: &[&str]| -> Result<J> {
        let out = Command::new(exe)
            .args(args)
            .stderr(std::process::Stdio::inherit())
            .output()?;
        if !out.status.success() {
            return Err("live command failed".into());
        }
        Ok(J::parse(std::str::from_utf8(&out.stdout)?)?)
    };
    if call(&["host", "status"])?["running"].yes()
        || call(&["auth", "status", "--mode", "direct"])?["authenticated"].yes()
    {
        return Err("use a signed-out test environment".into());
    }
    call(&[
        "auth",
        "login",
        "--scopes",
        "User.Read",
        "--mode",
        "direct",
        if device { "--device-code" } else { "--browser" },
    ])?;
    let mut started = false;
    let result = (|| -> Result<()> {
        let mut id = String::new();
        for mode in ["direct", "host"] {
            if mode == "host" {
                call(&["host", "start"])?;
                started = true;
            }
            for _ in 0..2 {
                let user = call(&["get", "/me?$select=id", "--mode", mode])?;
                let current = user["id"].text()?;
                if current.is_empty() || !id.is_empty() && current != id {
                    return Err("identity mismatch".into());
                }
                id = current.to_owned();
            }
        }
        Ok(())
    })();
    let stop = if started {
        call(&["host", "stop"]).map(|_| ())
    } else {
        Ok(())
    };
    call(&["auth", "logout", "--mode", "direct"])?;
    stop?;
    result
}

fn main() -> Result<()> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    env::set_current_dir(repo)?;
    let args: Vec<_> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let lite = args.iter().any(|s| s == "--lite");
    let offline = args.iter().any(|s| s == "--offline");
    if cmd == "test" && args.len() > 1 {
        return test_tools(&args[1..]);
    }
    if cmd == "test" {
        return run(Command::new(env!("CARGO")).args([
            "test",
            "--locked",
            "--workspace",
            "--offline",
        ]));
    }
    if !matches!(cmd, "dist" | "verify" | "clean" | "fetch")
        || args
            .iter()
            .skip(1)
            .any(|s| !matches!(s.as_str(), "--offline" | "--release" | "--lite"))
    {
        return Err(
            "cargo xtask dist|verify [--lite] [--offline] [--release], fetch, test, clean".into(),
        );
    }
    let stage = repo.join("target/relay-stage");
    if stage.exists() {
        if stage.is_symlink()
            || fs::canonicalize(&stage)? != fs::canonicalize(repo)?.join("target/relay-stage")
        {
            return Err("unsafe staging directory".into());
        }
        fs::remove_dir_all(&stage)?;
    }
    if cmd == "clean" {
        return Ok(());
    }
    let target = runtime::rid()?;
    let name = if lite {
        format!("lite-{target}")
    } else {
        target.clone()
    };
    let dist = repo.join("dist");
    if cmd == "verify" {
        verify(&stage, &dist, &name, lite)?;
        println!("Verified {name} and clients");
        return Ok(());
    }
    let base = stage.join("app");
    fs::create_dir_all(&base)?;
    if !lite || cmd == "fetch" {
        runtime::provision(&base, &repo.join(".cache"), offline)?;
    }
    if cmd == "fetch" {
        return Ok(());
    }
    run(Command::new(env!("CARGO")).args([
        "build",
        "-p",
        "grelay-cli",
        "--locked",
        "--offline",
        "--release",
    ]))?;
    let bin = format!("grelay{}", env::consts::EXE_SUFFIX);
    fs::copy(repo.join("target/release").join(&bin), base.join(&bin))?;
    // プロジェクトや Python キャッシュの混入を防ぐため、配布対象を列挙する。
    copy_files(&base, &["LICENSE", "docs/cli.md", "docs/design.md"])?;
    rust_notices(&base)?;
    let (usage, clients) = readmes()?;
    fs::write(base.join("README.md"), usage)?;
    if !lite {
        let mut ps = Command::new(runtime::pwsh(&base));
        if cfg!(windows) {
            ps.args(["-ExecutionPolicy", "RemoteSigned"]);
        }
        ps.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-File",
            "crates/xtask/package.ps1",
        ])
        .arg(&base)
        .arg(&target)
        .arg(VERSION);
        run(&mut ps)?;
    }
    let extra = stage.join("clients");
    copy_files(&extra, CLIENT_FILES)?;
    fs::write(extra.join("README.md"), clients)?;

    // 圧縮と検証が完了するまで既存のパッケージを残す。
    let pending = stage.join("artifacts");
    fs::create_dir(&pending)?;
    archive(&base, &artifact(&pending, &name))?;
    archive(&extra, &artifact(&pending, "clients"))?;
    verify(&stage, &pending, &name, lite)?;
    fs::create_dir_all(&dist)?;
    for kind in [name.as_str(), "clients"] {
        let src = artifact(&pending, kind);
        let dst = artifact(&dist, kind);
        fs::rename(&src, &dst)?;
        fs::rename(checksum(&src), checksum(&dst))?;
        println!("Verified {}", dst.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_visible_archive_members() {
        for listing in [
            "",
            "docs/\n",
            "./\n./grelay.exe\n",
            ".\\README.md\r\n",
            "docs/\n./docs/cli.md\n",
            "../x\n",
        ] {
            assert!(validate_listing(listing.as_bytes()).is_err(), "{listing:?}");
        }
        validate_listing(b"grelay.exe\r\ndocs/\r\ndocs/cli.md\r\n").unwrap();
        validate_listing(b"clients/python/graphrelay.py\n").unwrap();
    }
}
