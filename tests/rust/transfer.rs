//! 配布用 Worker の認証と HTTP 通信だけを差し替え、別プロセスから転送を再開する。
use super::App;
use grelay_core::J;
use std::{ffi::OsStr, fs};

const FIXTURE: &str = r#"
Add-Type -Path "$PSScriptRoot/Transfer.cs"
$script:loaded = $true
function Open-Session { @{tenant='test';clientId='test';account='test';accountSource='Account';cache='CurrentUser'} }
function Confirm-Identity {}
function Send-Graph($p) { @{status=200;bodyJson='{"uploadUrl":"https://x.up.1drv.com/mock"}'} }
function Set-SafeTransport {}
function New-TransferClient { [Net.Http.HttpClient]::new([TransferFixture]::new()) }
$script:client = New-TransferClient
"#;

pub fn test(pwsh: &OsStr) {
    assert!(std::path::Path::new(pwsh).is_absolute());
    let app = App::install();
    let backend = app.dir.join("backend");
    let worker = include_str!("../../crates/grelay-core/powershell/worker.ps1");
    let marker = "while ($null -ne ($line";
    assert!(worker.contains(marker));
    fs::write(
        backend.join("worker.ps1"),
        worker.replacen(marker, &format!("{FIXTURE}\n{marker}"), 1),
    )
    .unwrap();
    fs::write(
        backend.join("transfer.ps1"),
        include_str!("../../crates/grelay-core/powershell/transfer.ps1"),
    )
    .unwrap();
    fs::write(
        backend.join("Transfer.cs"),
        include_str!("../fixtures/Transfer.cs"),
    )
    .unwrap();
    let run = |args: &[&str], code: i32| {
        let r = app
            .cmd()
            .current_dir(&app.dir)
            .env("GRELAY_TRANSFER_FIXTURE", pwsh)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(r.status.code(), Some(code), "{args:?} {r:?}");
        assert!(!String::from_utf8_lossy(&r.stderr).contains("1drv.com"));
        assert!(!String::from_utf8_lossy(&r.stdout).contains("1drv.com"));
        r
    };
    let login = ["auth", "login", "--device-code"];
    run(&login, 0);
    let file = app.dir.join("file.bin");
    fs::write(&file, vec![0u8; 5242881]).unwrap();
    let args = [
        "upload",
        "/me/drive/items/test/createUploadSession",
        "file.bin",
        "--session",
        "--state",
        "test",
        "--yes",
    ];
    let r = run(&args, 4);
    assert!(String::from_utf8_lossy(&r.stderr).contains("5242880/5242881 bytes"));
    let state = fs::read_dir(app.dir.join("data"))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("upload-"))
        .unwrap()
        .path();
    // 認証世代の違う状態ファイルからの再開を拒否する。
    let saved = fs::read_to_string(&state).unwrap();
    let mut changed = J::parse(&saved).unwrap();
    changed.set("generation", "other");
    fs::write(&state, changed.to_string()).unwrap();
    run(&args, 4);
    fs::write(&state, saved).unwrap();
    let done = run(&args, 0);
    assert!(J::parse(std::str::from_utf8(&done.stdout).unwrap()).unwrap()["complete"].yes());
    assert!(!state.exists());
    let args = [
        "download",
        "/me/drive/items/test/content",
        "new.bin",
        "--stream",
    ];
    let r = run(&args, 0);
    assert_eq!(
        J::parse(std::str::from_utf8(&r.stdout).unwrap()).unwrap()["bytes"].n(),
        Some(6000000)
    );
    let dest = app.dir.join("new.bin");
    assert_eq!(dest.metadata().unwrap().len(), 6000000);
    fs::write(&dest, "preserve").unwrap();
    run(&args, 2);
    assert_eq!(fs::read_to_string(dest).unwrap(), "preserve");
    assert!(
        !fs::read_dir(&app.dir)
            .unwrap()
            .flatten()
            .any(|e| e.path().extension() == Some(OsStr::new("part")))
    );
    println!("CLI transfer and cross-process resume passed");
}
