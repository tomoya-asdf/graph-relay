use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=../../assets/GraphRelay.ico");
    println!("cargo:rerun-if-env-changed=RC");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let icon = out.join("GraphRelay.ico");
    fs::copy("../../assets/GraphRelay.ico", icon).unwrap();
    let res = out.join("grelay.res");
    let version = env!("CARGO_PKG_VERSION");
    let numbers = version.replace('.', ",");
    let rc = format!(
        r#"
1 ICON "GraphRelay.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "GraphRelay contributors\0"
   VALUE "FileDescription", "GraphRelay CLI\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "OriginalFilename", "grelay.exe\0"
   VALUE "ProductName", "GraphRelay\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
    );
    fs::write(out.join("grelay.rc"), rc).unwrap();
    let compiler = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| {
            let kits = PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
            let arch = if env::consts::ARCH == "aarch64" {
                "arm64"
            } else {
                "x64"
            };
            fs::read_dir(kits)
                .ok()?
                .flatten()
                .map(|e| e.path().join(arch).join("rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| "rc.exe".into());
    let status = Command::new(compiler)
        .current_dir(out)
        .args(["/nologo", "/fo", "grelay.res", "grelay.rc"])
        .status()
        .expect("Windows SDK rc.exe required (or set RC)");
    assert!(status.success(), "Windows icon compilation failed");
    println!("cargo:rustc-link-arg-bin=grelay={}", res.display());
}
