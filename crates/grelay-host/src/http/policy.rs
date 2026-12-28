//! クライアントごとのキーを発行し、許可された操作とリソースを照合する。
use grelay_core::{Error, J, Result, obj};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub(super) struct Client {
    pub(super) token: String,
    pub(super) policy: J,
    path: PathBuf,
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
pub(super) fn clients(dir: &Path) -> Result<Vec<Client>> {
    let mut result = Vec::new();
    let rules = grelay_core::config::read(&dir.join("clients.json"), obj!())?;
    if rules.map()?.len() > 64 {
        return Err(Error::input("too many clients"));
    }
    for (name, rule) in rules.map()? {
        grelay_core::config::name(name)?;
        rule.only(&["profile", "methods", "paths"])?;
        grelay_core::config::name(rule["profile"].text()?)?;
        for m in rule["methods"].arr()? {
            if !matches!(m.s(), "GET" | "POST" | "PUT" | "DELETE" | "PATCH") {
                return Err(Error::input("invalid method"));
            }
        }
        for p in rule["paths"].arr()? {
            grelay_core::graph::path(p.text()?)?;
            if p.s().contains(['%', '$', '?']) {
                return Err(Error::input("literal resource path required"));
            }
        }
        let path = dir.join(format!("client-{}.json", grelay_core::config::key(name)));
        let token = crate::ipc::secret()?;
        crate::ipc::write_key(&path, &token)?;
        result.push(Client {
            token,
            path,
            policy: rule.clone(),
        });
    }
    Ok(result)
}
pub(super) fn authorize(rule: &J, p: &mut J) -> Result<()> {
    grelay_core::graph::validate(p)?;
    if (p.has("profile") && p["profile"] != rule["profile"])
        || p["all"].yes()
        || p.has("headers") && !p["headers"].map()?.is_empty()
        || grelay_core::graph::version(p) != "v1.0"
        || !rule["methods"].arr()?.contains(&p["method"])
        || !rule["paths"].arr()?.contains(&p["path"])
    {
        return Err(Error::auth());
    }
    p.set("profile", rule["profile"].clone());
    Ok(())
}
