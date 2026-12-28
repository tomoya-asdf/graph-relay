use grelay_core::{Error, J, Result};
fn cell(v: &J) -> String {
    match v {
        J::Null => String::new(),
        J::Str(s) => s.clone(),
        _ => v.to_string(),
    }
}
fn csv(s: &str) -> String {
    let prefix =
        if s.trim_start().starts_with(['=', '+', '-', '@']) || s.starts_with(['\r', '\n', '\t']) {
            "'"
        } else {
            ""
        };
    format!("\"{prefix}{}\"", s.replace('"', "\"\""))
}
pub fn render(v: &J, fmt: &str) -> Result<String> {
    if fmt == "ascii" {
        use std::fmt::Write;
        let mut result = String::new();
        for unit in v.to_string().encode_utf16() {
            if unit < 127 {
                result.push(unit as u8 as char)
            } else {
                write!(result, "\\u{unit:04X}").unwrap()
            }
        }
        return Ok(result);
    }
    if fmt == "json" {
        return Ok(v.to_string());
    }
    let rows = v["value"]
        .arr()
        .or_else(|_| v.arr())
        .unwrap_or_else(|_| std::slice::from_ref(v));
    let mut keys = std::collections::BTreeSet::new();
    for r in rows {
        if let J::Object(m) = r {
            keys.extend(m.keys().cloned())
        } else {
            keys.insert("value".into());
        }
    }
    if rows.len().saturating_mul(keys.len()) > 1_000_000 {
        return Err(Error::input("table too large; use JSON"));
    }
    if fmt == "vba" {
        if v == &J::Null {
            return Ok(String::new());
        }
        // WScript のパイプでは各セルを UTF-16 単位で ASCII 化し、区切り文字と Unicode を保つ。
        use std::fmt::Write;
        let mut out = String::new();
        if keys.is_empty() {
            return Ok(out);
        }
        for row in std::iter::once(None).chain(rows.iter().map(Some)) {
            if row.is_some() {
                out.push('\n');
            }
            for (i, key) in keys.iter().enumerate() {
                if i != 0 {
                    out.push('\t');
                }
                out.push('u');
                let text = match row {
                    None => key.clone(),
                    Some(r) => {
                        let value = if matches!(r, J::Object(_)) {
                            &r[key]
                        } else if key == "value" {
                            r
                        } else {
                            &J::Null
                        };
                        if matches!(value, J::Object(_) | J::Array(_)) {
                            continue;
                        }
                        cell(value)
                    }
                };
                for unit in text.encode_utf16() {
                    write!(out, "{unit:04X}").unwrap();
                }
            }
        }
        return Ok(out);
    }
    let mut lines = vec![keys.iter().cloned().collect::<Vec<_>>()];
    for r in rows {
        lines.push(
            keys.iter()
                .map(|k| {
                    if matches!(r, J::Object(_)) {
                        cell(&r[k])
                    } else if k == "value" {
                        cell(r)
                    } else {
                        String::new()
                    }
                })
                .collect(),
        )
    }
    if fmt == "csv" {
        return Ok(lines
            .iter()
            .map(|r| r.iter().map(|s| csv(s)).collect::<Vec<_>>().join(","))
            .collect::<Vec<_>>()
            .join("\r\n"));
    }
    for r in &mut lines {
        for s in r {
            s.retain(|c| !c.is_control())
        }
    }
    let widths = (0..keys.len())
        .map(|i| lines.iter().map(|r| r[i].chars().count()).max().unwrap())
        .collect::<Vec<_>>();
    if widths.iter().sum::<usize>().saturating_mul(lines.len()) > 32 * 1024 * 1024 {
        return Err(Error::input("table too wide; use JSON"));
    }
    Ok(lines
        .iter()
        .map(|r| {
            r.iter()
                .zip(&widths)
                .map(|(s, w)| format!("{s:<w$}"))
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .collect::<Vec<_>>()
        .join("\n"))
}
#[test]
fn escape() {
    assert_eq!(csv(" =1\""), "\"' =1\"\"\"")
}

#[test]
fn vba_rows() {
    use grelay_core::obj;
    let value = obj!("value"=>vec![obj!("a"=>"日😀\t\r\n","b"=>obj!("nested"=>true)),obj!("a"=>J::Null,"b"=>"=1")]);
    assert_eq!(
        render(&value, "vba").unwrap(),
        "u0061\tu0062\nu65E5D83DDE000009000D000A\tu\nu\tu003D0031"
    );
    assert_eq!(render(&J::Null, "vba").unwrap(), "");
    assert_eq!(render(&obj!("value"=>J::Array(vec![])), "vba").unwrap(), "");
}
