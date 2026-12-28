use super::*;
pub struct App {
    pub dir: PathBuf,
}
impl App {
    pub fn install() -> Self {
        let dir = env::temp_dir().join(format!(
            "gr-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir_all(dir.join("runtime/powershell")).unwrap();
        fs::create_dir(dir.join("backend")).unwrap();
        fs::create_dir_all(dir.join("modules/Microsoft.Graph.Authentication")).unwrap();
        fs::write(
            dir.join("modules/Microsoft.Graph.Authentication/Microsoft.Graph.Authentication.psd1"),
            "",
        )
        .unwrap();
        for file in ["worker.ps1", "transfer.ps1", "transport.ps1"] {
            fs::write(dir.join("backend").join(file), "").unwrap();
        }
        fs::copy(
            env!("CARGO_BIN_EXE_grelay"),
            dir.join(format!("grelay{}", env::consts::EXE_SUFFIX)),
        )
        .unwrap();
        fs::copy(
            env::current_exe().unwrap(),
            dir.join(format!(
                "runtime/powershell/pwsh{}",
                env::consts::EXE_SUFFIX
            )),
        )
        .unwrap();
        Self { dir }
    }
    pub fn cmd(&self) -> Command {
        let mut c = Command::new(self.dir.join(format!("grelay{}", env::consts::EXE_SUFFIX)));
        c.env("GRELAY_HOME", self.dir.join("data"))
            .env_remove("MOCK_MISMATCH");
        c
    }
    pub fn raw(&self, args: &[&str]) -> Output {
        self.cmd().args(args).output().unwrap()
    }
    pub fn ok(&self, args: &[&str]) -> J {
        let r = self.raw(args);
        assert!(
            r.status.success(),
            "{args:?} {:?}",
            String::from_utf8_lossy(&r.stderr)
        );
        J::parse(std::str::from_utf8(&r.stdout).unwrap()).unwrap()
    }
    pub fn fail(&self, args: &[&str], code: i32) {
        let r = self.raw(args);
        assert_eq!(r.status.code(), Some(code), "{args:?} {r:?}");
        assert!(r.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&r.stderr).contains("SECRET"))
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.raw(&["host", "stop"]);
        let _ = fs::remove_dir_all(&self.dir);
    }
}
