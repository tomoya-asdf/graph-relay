use super::*;
pub fn transfer(a: &Args) -> Result<J> {
    a.len(3)?;
    let upload = a.has("session");
    if !matches!(
        (a.at(0), upload, a.has("stream")),
        ("upload", true, false) | ("download", false, true)
    ) || a.get("mode").is_some_and(|m| m != "direct")
        || !a.query.is_empty()
        || !a.headers.is_empty()
        || a.has("body")
        || a.has("all")
    {
        return Err(Error::input(
            "use direct upload --session or download --stream",
        ));
    }
    let path = a.at(1);
    graph::path(path)?;
    if !path.ends_with(if upload {
        "/createUploadSession"
    } else {
        "/content"
    }) || path.contains('?')
    {
        return Err(Error::input("invalid drive transfer path"));
    }
    if a.has("dry-run") {
        return Ok(obj!("dryRun"=>true,"path"=>path));
    }
    let dir = config::home()?;
    let c = config::load(&dir)?;
    if a.get("mode").unwrap_or(c["mode"].s()) != "direct" {
        return Err(Error::input("transfer requires --mode direct"));
    }
    let file = std::path::absolute(a.at(2))?;
    let mut p = obj!("path"=>path,"upload"=>upload,"version"=>if a.has("beta"){"beta"}else{"v1.0"});
    a.profile(&mut p)?;
    let temp = if upload {
        let (profile, state) = state(a, &dir, &c)?;
        p.set("profile", profile);
        p.set("state", state.to_string_lossy().as_ref());
        if !file.is_file() {
            return Err(Error::input("source file required"));
        }
        confirm(a)?;
        file.clone()
    } else {
        if file.exists() {
            return Err(Error::input("destination exists"));
        }
        file.with_file_name(format!(
            ".grelay-{}-{}.part",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ))
    };
    p.set(
        "file",
        temp.to_str().ok_or(Error::input("invalid filename"))?,
    );
    let timeout = bounded(&J::parse(a.get("timeout").unwrap_or("3600"))?, 1, 3600)?;
    let result = Engine::default().execute(&dir, "transfer", p, timeout, &mut |line| {
        if !a.has("non-interactive") {
            eprintln!("{line}")
        }
    });
    if !upload {
        // 同じディレクトリ内で完成したファイルだけを公開。既存ファイルへの上書きを防ぐ。
        let published = result.and_then(|info| {
            if info["bytes"].n() != Some(temp.metadata()?.len()) {
                return Err(Error::runtime());
            }
            fs::hard_link(&temp, &file)?;
            Ok(info)
        });
        let _ = fs::remove_file(temp);
        return published;
    }
    result
}
