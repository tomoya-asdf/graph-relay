//! ローカルファイル操作は CLI 内に限定し、外部 API にパスを公開しない。
use super::*;
use std::path::{Path, PathBuf};
fn state(a: &Args, dir: &Path, c: &J) -> Result<(String, PathBuf)> {
    let profile = config::name(a.get("profile").unwrap_or(c["profile"].s()))?;
    let name = config::name(a.get("state").ok_or(Error::input("--state required"))?)?;
    let key = format!("{}-{}", config::key(profile), config::key(name));
    if key.len() > 190 {
        return Err(Error::input("profile and state too long"));
    }
    Ok((
        profile.to_owned(),
        dir.join(format!(
            "{}-{key}.json",
            if a.at(0) == "upload" {
                "upload"
            } else {
                "delta"
            }
        )),
    ))
}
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

pub fn sync(a: &Args, dir: &Path, c: &J, mode: &str, timeout: u64) -> Result<J> {
    a.len(2)?;
    let (profile, file) = state(a, dir, c)?;
    let _lock = config::lock(&file.with_extension("lock"))?;
    let resource = a.at(1);
    graph::path(resource)?;
    let version = if a.has("beta") { "beta" } else { "v1.0" };
    if !resource.split('?').next().unwrap().ends_with("/delta")
        || a.has("body")
        || !a.query.is_empty()
        || !a.headers.is_empty()
        || a.has("out")
    {
        return Err(Error::input(
            "use /resource/delta with query in path and --state",
        ));
    }
    let interval = a
        .get("interval")
        .map(|s| bounded(&J::parse(s)?, 5, 86400))
        .transpose()?;
    if interval.is_some() && a.at(0) != "sync" {
        return Err(Error::input("interval requires sync"));
    }
    config::migrate(dir)?;
    let binding = config::read(&config::binding(dir, &profile), J::Null)?;
    let generation = binding["generation"].text().map_err(|_| Error::auth())?;
    let mut checkpoint = config::read(&file, J::Null)?;
    let mut path = resource.to_owned();
    if checkpoint != J::Null && !a.has("reset") {
        if checkpoint["resource"].s() != resource
            || checkpoint["version"].s() != version
            || checkpoint["generation"].s() != generation
        {
            return Err(Error::input(
                "sync context changed; use --reset for full sync",
            ));
        }
        path = checkpoint["next"].text()?.to_owned();
    }
    let sink = a.get("directory").map(Path::new);
    if let Some(d) = sink
        && !d.is_dir()
    {
        return Err(Error::input("existing sync directory required"));
    }
    let mut engine = Engine::default();
    let mut pages = 0u64;
    let mut count = 0u64;
    loop {
        let p = obj!("profile"=>profile.as_str(),"path"=>path.as_str(),"method"=>"GET","version"=>version,"generation"=>generation);
        let mut page = if mode == "host" {
            grelay_host::call(dir, "delta", p, timeout)
        } else {
            engine.execute(dir, "delta", p, timeout, &mut |_| {})
        }
        .map_err(|e| {
            if e.data
                .as_deref()
                .is_some_and(|v| v["status"].n() == Some(410))
            {
                Error::new(4, "delta expired; use --reset for full sync")
            } else {
                e
            }
        })?;
        let last = page.has("@odata.deltaLink");
        if last == page.has("@odata.nextLink") {
            return Err(Error::runtime());
        }
        path = graph::next(
            page[if last {
                "@odata.deltaLink"
            } else {
                "@odata.nextLink"
            }]
            .text()?,
            version,
        )?;
        let rows = page.take("value");
        count += rows.arr()?.len() as u64;
        pages += 1;
        let batch = obj!("value"=>rows,"complete"=>last);
        // stdout の書き込み成功後にだけ次の位置を確定する。中断による重複は利用側で ID 照合。
        if let Some(d) = sink {
            if !batch["value"].arr()?.is_empty() {
                let target = d.join(format!(
                    "page-{}-{}-{pages}.json",
                    jiff::Timestamp::now().as_nanosecond(),
                    std::process::id()
                ));
                config::save(&target, &batch)?;
            }
        } else {
            writeln!(io::stdout().lock(), "{batch}")?;
        }
        checkpoint = obj!("resource"=>resource,"version"=>version,"generation"=>generation,"next"=>path.as_str());
        config::save(&file, &checkpoint)?;
        if a.has("one-page") {
            return Ok(obj!("pages"=>pages,"items"=>count,"complete"=>last));
        }
        if last {
            if let Some(seconds) = interval {
                std::thread::sleep(std::time::Duration::from_secs(seconds));
                pages = 0;
                count = 0;
                continue;
            }
            return Ok(obj!("pages"=>pages,"items"=>count,"complete"=>true));
        }
        if pages >= 1000 {
            return Err(Error::input("page limit; resume with same state"));
        }
    }
}
