use crate::{Error, J, RESPONSE, Result, config, obj};
pub const ORIGIN: &str = "https://graph.microsoft.com/";
pub fn encode(s: &str) -> String {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    const QUERY: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    utf8_percent_encode(s, QUERY).to_string()
}
pub fn path(s: &str) -> Result<()> {
    let bad = Error::input("expected a safe Graph path beginning with /");
    if s.len() > 16384
        || !s.starts_with('/')
        || s.starts_with("//")
        || s.contains(['\\', '#'])
        || s.chars().any(char::is_control)
    {
        return Err(bad);
    }
    let base = url::Url::parse(ORIGIN).expect("fixed Graph origin");
    let parsed = base
        .join(s)
        .map_err(|_| Error::input("invalid Graph URL"))?;
    if parsed.origin() != base.origin() || parsed.fragment().is_some() {
        return Err(bad);
    }
    // URL 正規化でドットセグメントが消える前に元のパスを検査する。
    let p = s.split('?').next().unwrap().to_ascii_lowercase();
    if p.contains("://")
        || p.contains("%5c")
        || p.contains("%2f")
        || p.contains("%25")
        || p.split('/')
            .any(|x| matches!(x.replace("%2e", ".").as_str(), "." | ".."))
    {
        return Err(bad);
    }
    Ok(())
}
fn validate_headers(h: &J) -> Result<()> {
    if h.map()?.len() > 32 {
        return Err(Error::input("too many headers"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (k, v) in h.map()? {
        let key = k.to_ascii_lowercase();
        if !matches!(
            key.as_str(),
            "accept"
                | "content-type"
                | "consistencylevel"
                | "prefer"
                | "if-match"
                | "if-none-match"
                | "range"
                | "client-request-id"
                | "return-client-request-id"
                | "ocp-client-name"
                | "ocp-client-version"
                | "content-language"
                | "accept-language"
        ) || !seen.insert(key)
            || v.text()?.len() > 4096
            || v.s().chars().any(char::is_control)
        {
            return Err(Error::input("forbidden or invalid header"));
        }
    }
    Ok(())
}
fn basic(q: &J, p: &str) -> Result<()> {
    path(p)?;
    if !matches!(q["method"].s(), "GET" | "POST" | "PATCH" | "PUT" | "DELETE") {
        return Err(Error::input("unsupported Graph method"));
    }
    if q.has("headers") {
        validate_headers(&q["headers"])?
    }
    if matches!(q["method"].s(), "GET" | "DELETE") && q.has("body") {
        return Err(Error::input("unexpected request body"));
    }
    Ok(())
}
pub fn validate(q: &J) -> Result<()> {
    q.only(&[
        "profile", "method", "path", "version", "headers", "body", "all", "upload", "download",
    ])?;
    if q.has("profile") {
        config::name(q["profile"].s())?;
    }
    if q.has("version") && !matches!(q["version"].s(), "beta" | "v1.0") {
        return Err(Error::input("bad Graph version"));
    }
    let p = q["path"].text()?;
    basic(q, p)?;
    for k in ["all", "download"] {
        if q.has(k) && !matches!(q[k], J::Bool(_)) {
            return Err(Error::input("expected boolean"));
        }
    }
    if (q["all"].yes() || q["download"].yes()) && q["method"].s() != "GET"
        || q["all"].yes() && q["download"].yes()
    {
        return Err(Error::input("invalid GET options"));
    }
    if q.has("upload")
        && (q["method"].s() != "PUT"
            || q.has("body")
            || !q["upload"].text()?.bytes().all(|c| c.is_ascii_hexdigit())
            || !q["upload"].s().len().is_multiple_of(2))
    {
        return Err(Error::input("invalid upload"));
    }
    if p.split('?')
        .next()
        .unwrap()
        .trim_end_matches('/')
        .replace("%24", "$")
        .eq_ignore_ascii_case("/$batch")
    {
        if q["method"].s() != "POST" || q.has("upload") {
            return Err(Error::input("POST required for batch"));
        }
        q["body"].only(&["requests"])?;
        let items = q["body"]["requests"].arr()?;
        let mut ids = std::collections::BTreeSet::new();
        if items.is_empty() || items.len() > 20 {
            return Err(Error::input("batch requires 1-20 items"));
        }
        for r in items {
            r.only(&["id", "method", "url", "headers", "body", "dependsOn"])?;
            let url = r["url"].text()?;
            basic(r, url)?;
            if url
                .to_ascii_lowercase()
                .replace("%24", "$")
                .contains("$batch")
                || r["id"].s().is_empty()
                || !ids.insert(r["id"].s().to_lowercase())
            {
                return Err(Error::input("nested batch or invalid id"));
            }
        }
    }
    Ok(())
}
pub fn version(q: &J) -> &str {
    if q["version"].s() == "beta" {
        "beta"
    } else {
        "v1.0"
    }
}
pub fn next(url: &str, ver: &str) -> Result<String> {
    let parsed = url::Url::parse(url).map_err(|_| Error::input("invalid Graph nextLink"))?;
    if parsed.origin()
        != url::Url::parse(ORIGIN)
            .expect("fixed Graph origin")
            .origin()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || !parsed.path().starts_with(&format!("/{ver}/"))
    {
        return Err(Error::input("invalid Graph nextLink"));
    }
    let p = url
        .strip_prefix(ORIGIN)
        .and_then(|u| u.strip_prefix(ver))
        .ok_or(Error::input("invalid Graph nextLink"))?;
    path(p)?;
    Ok(p.to_owned())
}
pub fn retry(method: &str, status: u64, attempt: u64, max: u64, after: Option<u64>) -> Option<u64> {
    if method != "GET" || attempt >= max || !matches!(status, 408 | 429 | 502 | 503 | 504) {
        return None;
    }
    Some(after.unwrap_or(1 << attempt.min(6)).max(1))
}
// Graph 応答に別のリソースの資格情報が含まれる場合がある。
// トークンや事前認証 URL の既知のフィールドは中継しない。
pub fn redact(v: &mut J) {
    match v {
        J::Object(m) => {
            for (k, val) in m {
                if matches!(
                    k.to_ascii_lowercase().as_str(),
                    "access_token"
                        | "refresh_token"
                        | "accesstoken"
                        | "refreshtoken"
                        | "clientsecret"
                        | "secrettext"
                        | "@microsoft.graph.downloadurl"
                        | "uploadurl"
                        | "authorization"
                        | "client_secret"
                        | "id_token"
                        | "password"
                        | "secret"
                        | "token"
                ) {
                    *val = J::from("[redacted]");
                } else {
                    redact(val)
                }
            }
        }
        J::Array(a) => {
            for val in a {
                redact(val)
            }
        }
        _ => (),
    }
}
pub fn run(
    mut q: J,
    max: u64,
    mut send: impl FnMut(&J) -> Result<J>,
    mut sleep: impl FnMut(u64) -> Result<()>,
) -> Result<J> {
    validate(&q)?;
    let mut rows = vec![];
    let mut size = 0;
    for _ in 0..1000 {
        let mut attempt = 0;
        let mut r = loop {
            let r = send(&q)?;
            let status = r["status"].n().ok_or(Error::runtime())?;
            let after = r["retryAfter"].n();
            if let Some(n) = retry(q["method"].s(), status, attempt, max, after) {
                sleep(n)?;
                attempt += 1;
                continue;
            }
            if !(200..300).contains(&status) {
                let code = r["body"]["error"]["code"].s();
                let safe = if code.len() <= 100
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    code
                } else {
                    ""
                };
                return Err(Error::new(
                    if matches!(status, 401 | 403) { 3 } else { 4 },
                    match status {
                        401 => "sign in again",
                        403 => "insufficient permission or policy restriction",
                        429 => "Graph throttling",
                        300..=399 => "redirect refused",
                        _ => "Graph request failed",
                    },
                )
                .detail(
                    obj!("status"=>status,"graphCode"=>safe,"retryAfter"=>r["retryAfter"].clone()),
                ));
            }
            break r;
        };
        let mut body = r.take("body");
        redact(&mut body);
        if !q["all"].yes() {
            return Ok(body);
        }
        size += body.to_string().len();
        if size > RESPONSE {
            return Err(Error::input("pagination exceeds limit"));
        }
        if let J::Array(mut a) = body.take("value") {
            rows.append(&mut a)
        } else {
            return Err(Error::input("expected Graph collection"));
        }
        if body["@odata.nextLink"] == J::Null {
            return Ok(obj!("value"=>rows));
        }
        let p = next(body["@odata.nextLink"].text()?, version(&q))?;
        q.set("path", p);
    }
    Err(Error::input("pagination limit exceeded"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sensitive_response() {
        let mut v = obj!("value"=>vec![obj!("access_token"=>"SECRET","@microsoft.graph.downloadUrl"=>"SECRET","id"=>"plain")]);
        redact(&mut v);
        assert!(!v.to_string().contains("SECRET"));
        assert!(v.to_string().contains("plain"))
    }
    #[test]
    fn url_validation() {
        for p in [
            "https://evil/",
            "//evil",
            "/\\evil",
            "/x#y",
            "/%2e./me",
            "/me\r\n",
            "/%2Fevil",
            "/%252F",
        ] {
            assert!(path(p).is_err())
        }
        for u in [
            "https://graph.microsoft.com.evil/v1.0/me",
            "https://graph.microsoft.com@evil/v1.0/me",
            "https://graph.microsoft.com/v1.0//evil",
            "https://graph.microsoft.com/beta/me",
            "https://graph.microsoft.com/v1.0/a/%2e%2e/me",
            "https://graph.microsoft.com:8443/v1.0/me",
        ] {
            assert!(next(u, "v1.0").is_err())
        }
        assert_eq!(
            next(
                "https://graph.microsoft.com/v1.0/me?$skiptoken=a%2Fb%3D",
                "v1.0"
            )
            .unwrap(),
            "/me?$skiptoken=a%2Fb%3D"
        );
        assert_eq!(encode("a+ b&"), "a%2B%20b%26")
    }
    #[test]
    fn header_guards() {
        for k in [
            "authorization",
            "HOST",
            "cookie",
            "X-HTTP-Method",
            "Transfer-Encoding",
        ] {
            assert!(validate_headers(&obj!(k=>"x")).is_err())
        }
        assert!(validate_headers(&obj!("Prefer"=>"a\nb")).is_err())
    }
    #[test]
    fn batch() {
        assert!(validate(&obj!("path"=>"/$batch","method"=>"POST","body"=>obj!("requests"=>vec![obj!("id"=>"1","method"=>"GET","url"=>"//evil")]))).is_err())
    }
    #[test]
    fn throttle_and_pages() {
        let mut n = 0;
        let r=run(obj!("method"=>"GET","path"=>"/me","all"=>true),2,|q|{n+=1;Ok(match n{
 1=>obj!("status"=>429u64,"retryAfter"=>3u64),
 2=>obj!("status"=>200u64,"body"=>obj!("value"=>vec![J::Null],"@odata.nextLink"=>"https://graph.microsoft.com/v1.0/items?t=2")),
 _=>{assert_eq!(q["path"].s(),"/items?t=2");obj!("status"=>200u64,"body"=>obj!("value"=>vec![J::from(true)]))}
 })},|s|{assert_eq!(s,3);Ok(())}).unwrap();
        assert_eq!(r["value"].arr().unwrap().len(), 2)
    }
    #[test]
    fn never_replay_mutations() {
        for m in ["POST", "PATCH", "PUT", "DELETE"] {
            let mut n = 0;
            assert!(
                run(
                    obj!("method"=>m,"path"=>"/me"),
                    3,
                    |_| {
                        n += 1;
                        Ok(obj!("status"=>429u64))
                    },
                    |_| panic!()
                )
                .is_err()
            );
            assert_eq!(n, 1)
        }
    }
}
