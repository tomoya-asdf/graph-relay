//! VBA からの表形式入力を Graph の要求に変換する。WScript が扱うのは ASCII のみ。
use grelay_core::{Error, J, Result, obj};

fn invalid() -> Error {
    Error::input("invalid VBA request")
}
fn decode(s: &str) -> Result<String> {
    if !s.is_ascii() || !s.len().is_multiple_of(4) {
        return Err(invalid());
    }
    let units = (0..s.len())
        .step_by(4)
        .map(|i| u16::from_str_radix(&s[i..i + 4], 16).map_err(|_| invalid()))
        .collect::<Result<Vec<_>>>()?;
    String::from_utf16(&units).map_err(|_| invalid())
}

pub fn request(input: &str) -> Result<J> {
    let mut lines = input.lines();
    let (method, path) = lines
        .next()
        .and_then(|s| s.split_once('\t'))
        .ok_or_else(invalid)?;
    if !matches!(method, "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err(invalid());
    }
    let mut q = obj!("method"=>method,"path"=>decode(path)?);
    let mut fields = obj!();
    for line in lines {
        if method == "DELETE" || q.has("body") {
            return Err(invalid());
        }
        let (key, cell) = line.split_once('\t').ok_or_else(invalid)?;
        let key = decode(key)?;
        let (kind, data) = cell.split_at_checked(1).ok_or_else(invalid)?;
        // 旧版の文字列入力は単独の本文として受け取り、通常の JSON 検査を通す。
        if kind == "j" && key.is_empty() && fields.map()?.is_empty() {
            q.set("body", J::parse(&decode(data)?)?);
            continue;
        }
        if key.is_empty() || fields.has(&key) {
            return Err(invalid());
        }
        let value = match (kind, data) {
            ("s", s) => J::from(decode(s)?),
            ("b", "1") => J::from(true),
            ("b", "0") => J::from(false),
            ("z", "") => J::Null,
            ("n", n) => match J::parse(n)? {
                x @ J::Num(_) => x,
                _ => return Err(invalid()),
            },
            _ => return Err(invalid()),
        };
        fields.set(&key, value);
    }
    if !fields.map()?.is_empty() {
        q.set("body", fields);
    }
    Ok(q)
}

#[test]
fn typed_fields() {
    let q = request(
        "PATCH\t002F006D0065\r\n0061\ts65E5D83DDE000009000A\r\n0062\tb1\r\n0063\tn-1.25\r\n0064\tz",
    )
    .unwrap();
    assert_eq!(q["path"].s(), "/me");
    assert_eq!(
        q["body"],
        J::parse(r#"{"a":"日😀\t\n","b":true,"c":-1.25,"d":null}"#).unwrap()
    );
    assert!(!request("DELETE\t002F0061").unwrap().has("body"));
    assert_eq!(
        request("POST\t002F0061\n\tj007B007D").unwrap()["body"],
        obj!()
    );
    for bad in [
        "0061\tsD800",
        "0061\tnfalse",
        "0061\tb0\n0061\tb1",
        "0061\tszzzz",
        "0061\tb2",
        "\tj007B007D\n0061\tb0",
    ] {
        assert!(request(&format!("POST\t002F0061\n{bad}")).is_err());
    }
}
