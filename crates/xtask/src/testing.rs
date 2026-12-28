use super::{Result, run};
use std::{env, path::Path, process::Command};
// すべて一時ディレクトリまたは利用者が明示した専用環境で起動する。
pub(super) fn execute(args: &[String]) -> Result<()> {
    let pwsh = env::var_os("GRELAY_PWSH").unwrap_or_else(|| "pwsh".into());
    let python = env::var_os("GRELAY_PYTHON").unwrap_or_else(|| "python".into());
    let cargo = || Command::new(env!("CARGO"));
    match args.first().map(String::as_str) {
        Some("all") if args.len() == 1 => {
            // モックも pwsh という名前なので、テスト用ディレクトリに移る前に実体を確定する。
            let location = Command::new(&pwsh)
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "[Environment]::ProcessPath",
                ])
                .output()?;
            let pwsh = Path::new(std::str::from_utf8(&location.stdout)?.trim());
            if !location.status.success() || !pwsh.is_absolute() || !pwsh.is_file() {
                return Err("PowerShell 7 executable unavailable".into());
            }
            run(cargo()
                .env("GRELAY_TEST_PWSH", pwsh)
                .env_remove("GRELAY_BENCH")
                .args(["test", "--workspace", "--locked", "--offline"]))?;
            for script in [
                "tests/powershell/worker.ps1",
                "tests/powershell/install-module.ps1",
            ] {
                run(Command::new(pwsh).args(["-NoProfile", "-File", script]))?;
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
            run(Command::new(python).args(["-B", "tests/python/client.py"]))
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
        Some("explorer") if args.len() == 1 => explorer(),
        Some("bench") if args.len() <= 2 => {
            let n = args.get(1).map_or(Ok(20), |s| s.parse::<usize>())?;
            if !(1..=10000).contains(&n) {
                return Err("bench count must be 1..10000".into());
            }
            run(cargo().env("GRELAY_BENCH", n.to_string()).args([
                "test",
                "--release",
                "--locked",
                "--offline",
                "-p",
                "grelay-cli",
                "--test",
                "integration",
            ]))
        }
        Some("live") if args.len() == 2 || (args.len() == 3 && args[2] == "--device-code") => {
            live(Path::new(&args[1]), args.len() == 3)
        }
        _ => Err(
            "test [all|coverage|audit|bench [COUNT]|explorer|live ABSOLUTE_EXE [--device-code]]"
                .into(),
        ),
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

// Explorer が表示した各ファイルのサイズだけを COM 経由で受け取る。
// 検査対象の選定と空ファイル・欠落の判定は Rust 側で行う。
fn explorer() -> Result<()> {
    if !cfg!(windows) {
        return Err("Windows Explorer required".into());
    }
    let mut count = 0;
    for entry in std::fs::read_dir("dist")? {
        let path = entry?.path();
        let name = path.file_name().unwrap().to_string_lossy();
        if !name.starts_with("GraphRelay-") || !name.ends_with(".zip") {
            continue;
        }
        let payload = if name.ends_with("-clients.zip") {
            "clients/python/graphrelay.py"
        } else {
            "grelay.exe"
        };
        let files = ["README.md", "LICENSE", "docs/cli.md", payload];
        let result = Command::new("powershell.exe")
            .env("GRELAY_ARCHIVE", std::path::absolute(&path)?)
            .env("GRELAY_EXPECTED", files.join("|"))
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                r#"
                $ErrorActionPreference='Stop'
                $folder=(New-Object -ComObject Shell.Application).NameSpace($env:GRELAY_ARCHIVE)
                $folder.Items().Count
                foreach ($path in $env:GRELAY_EXPECTED.Split('|')) {
                    $current=$folder
                    foreach ($part in $path.Split('/')) {
                        $item=$current.ParseName($part)
                        if ($item.IsFolder) { $current=$item.GetFolder }
                    }
                    if (!$item.IsFolder) { $item.Size }
                }"#,
            ])
            .output()?;
        let sizes = std::str::from_utf8(&result.stdout)?
            .lines()
            .map(|s| s.trim().parse::<u64>())
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if !result.status.success() || sizes.len() != files.len() + 1 || sizes.contains(&0) {
            return Err(format!(
                "Explorer cannot read {name}: {}",
                String::from_utf8_lossy(&result.stderr)
            )
            .into());
        }
        println!("{name}: {} visible entries", sizes[0]);
        count += 1;
    }
    if count == 0 {
        return Err("No GraphRelay ZIP files found".into());
    }
    Ok(())
}
