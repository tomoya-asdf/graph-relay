use super::*;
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
        let mut page =
            crate::dispatch(&mut engine, dir, mode, "delta", p, timeout).map_err(|e| {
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
