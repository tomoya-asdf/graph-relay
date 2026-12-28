//! プロファイル設定の更新とログイン時のオプション解決。
use super::{Args, Error, J, Result, config, obj};
use std::path::Path;
pub(super) fn manage(a: &Args, dir: &Path, c: J) -> Result<J> {
    match (a.at(0), a.at(1)) {
        ("config", "show") => Ok(c),
        ("config", "set") => {
            a.len(4)?;
            config::update(dir, |c| {
                let k = a.at(2);
                if matches!(k, "profiles" | "profile") {
                    return Err(Error::input("use profile commands"));
                }
                c.set(
                    k,
                    if k == "mode" {
                        a.at(3).into()
                    } else {
                        J::parse(a.at(3))?
                    },
                );
                Ok(())
            })
        }
        ("profile", "list") => Ok(config::profiles(&c)),
        ("profile", "show" | "use") => {
            a.len(3)?;
            let name = config::name(a.at(2))?;
            if !c["profiles"].has(name) {
                return Err(Error::input("unknown profile"));
            }
            if a.at(1) == "use" {
                config::update(dir, |c| {
                    c.set("profile", name);
                    Ok(())
                })?;
            }
            Ok(c["profiles"][name].clone())
        }
        _ => Err(Error::input("unknown settings command")),
    }
}
pub(super) fn login(a: &Args, c: &J, mode: &str, p: &mut J) -> Result<()> {
    if a.has("--non-interactive") {
        return Err(Error::input("interactive login required"));
    }
    let mut options = obj!();
    if a.has("isolated") && a.has("shared-cache") {
        return Err(Error::input("choose one cache policy"));
    }
    if a.has("isolated") || a.has("shared-cache") {
        options.set("isolated", a.has("isolated"))
    }
    let name = a.get("profile").unwrap_or(c["profile"].s());
    let isolated =
        a.has("isolated") || (!a.has("shared-cache") && c["profiles"][name]["isolated"].yes());
    if a.has("session-only") || isolated {
        if mode != "host" {
            return Err(Error::input("process cache requires --mode host"));
        }
        p.set("sessionOnly", true);
    }
    if a.has("--browser") && a.has("--device-code") {
        return Err(Error::input("choose a login method"));
    }
    if a.has("--browser") || a.has("--device-code") {
        options.set("deviceCode", a.has("--device-code"))
    }
    for (flag, k) in [("--client-id", "clientId"), ("--tenant", "tenant")] {
        if let Some(s) = a.get(flag) {
            options.set(k, s)
        }
    }
    if let Some(s) = a.get("--scopes") {
        options.set(
            "scopes",
            s.split(',').map(|v| J::from(v.trim())).collect::<Vec<_>>(),
        )
    }
    p.set("options", options);
    Ok(())
}
