//! Serde handles JSON syntax and number precision. Enforce protocol limits and unique object keys.
use crate::{Error, Result};
use serde::{
    Deserializer, Serialize,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, fmt};

#[derive(Clone, Debug, PartialEq, Default, Serialize)]
#[serde(untagged)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Str(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}
pub use Json as J;
impl From<String> for J {
    fn from(v: String) -> Self {
        J::Str(v)
    }
}
impl From<&str> for J {
    fn from(v: &str) -> Self {
        J::Str(v.to_owned())
    }
}
impl From<bool> for J {
    fn from(v: bool) -> Self {
        J::Bool(v)
    }
}
impl From<u64> for J {
    fn from(v: u64) -> Self {
        J::Num(v.into())
    }
}
impl From<Vec<J>> for J {
    fn from(v: Vec<J>) -> Self {
        J::Array(v)
    }
}
#[macro_export]
macro_rules! obj {
 ($($k:expr => $v:expr),* $(,)?) => {
  $crate::J::Object(std::collections::BTreeMap::from([$(($k.to_string(),$crate::J::from($v))),*]))
 }
}
impl std::ops::Index<&str> for J {
    type Output = J;
    fn index(&self, k: &str) -> &J {
        if let J::Object(m) = self {
            m.get(k).unwrap_or(&J::Null)
        } else {
            &J::Null
        }
    }
}
impl J {
    pub fn set(&mut self, k: &str, v: impl Into<J>) {
        if let J::Object(m) = self {
            m.insert(k.into(), v.into());
        } else {
            panic!("expected object")
        }
    }
    pub fn take(&mut self, k: &str) -> J {
        if let J::Object(m) = self {
            m.remove(k).unwrap_or_default()
        } else {
            J::Null
        }
    }
    pub fn has(&self, k: &str) -> bool {
        matches!(self,J::Object(m) if m.contains_key(k))
    }
    pub fn text(&self) -> Result<&str> {
        if let J::Str(s) = self {
            Ok(s)
        } else {
            Err(Error::input("expected string"))
        }
    }
    pub fn s(&self) -> &str {
        self.text().unwrap_or_default()
    }
    pub fn arr(&self) -> Result<&[J]> {
        if let J::Array(a) = self {
            Ok(a)
        } else {
            Err(Error::input("expected array"))
        }
    }
    pub fn map(&self) -> Result<&BTreeMap<String, J>> {
        if let J::Object(m) = self {
            Ok(m)
        } else {
            Err(Error::input("expected object"))
        }
    }
    pub fn only(&self, keys: &[&str]) -> Result<()> {
        if self.map()?.keys().any(|k| !keys.contains(&k.as_str())) {
            return Err(Error::input("unknown field"));
        }
        Ok(())
    }
    pub fn n(&self) -> Option<u64> {
        if let J::Num(n) = self {
            n.as_u64()
        } else {
            None
        }
    }
    pub fn yes(&self) -> bool {
        *self == J::Bool(true)
    }
    pub fn parse(s: &str) -> Result<Self> {
        let bad = |_| Error::input("invalid or excessive JSON");
        let raw =
            serde_json::from_str::<&RawValue>(s.trim_start_matches('\u{feff}')).map_err(bad)?;
        Limits {
            depth: 0,
            remaining: &mut 300_000,
        }
        .decode(raw)
        .map_err(bad)
    }
}

impl fmt::Display for J {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&serde_json::to_string(self).map_err(|_| fmt::Error)?)
    }
}

struct Limits<'a> {
    depth: u8,
    remaining: &'a mut usize,
}

impl Limits<'_> {
    fn decode(mut self, raw: &RawValue) -> serde_json::Result<J> {
        if self.depth > 64 || *self.remaining == 0 {
            return Err(de::Error::custom("excessive JSON"));
        }
        *self.remaining -= 1;
        self.depth += 1;
        let text = raw.get();
        let mut decoder = serde_json::Deserializer::from_str(text);
        match text.as_bytes()[0] {
            b'{' => decoder.deserialize_map(self),
            b'[' => decoder.deserialize_seq(self),
            b'"' => serde_json::from_str(text).map(J::Str),
            b't' | b'f' => serde_json::from_str(text).map(J::Bool),
            b'n' => Ok(J::Null),
            _ => serde_json::from_str(text).map(J::Num),
        }
    }
    fn child(&mut self, value: &RawValue) -> serde_json::Result<J> {
        Limits {
            depth: self.depth,
            remaining: self.remaining,
        }
        .decode(value)
    }
}

impl<'de> Visitor<'de> for Limits<'_> {
    type Value = J;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON object or array")
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut input: A) -> std::result::Result<J, A::Error> {
        let mut entries = BTreeMap::new();
        while let Some((key, raw)) = input.next_entry::<String, &'de RawValue>()? {
            let value = self.child(raw).map_err(de::Error::custom)?;
            if entries.insert(key, value).is_some() {
                return Err(de::Error::custom("duplicate JSON key"));
            }
        }
        Ok(J::Object(entries))
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut input: A) -> std::result::Result<J, A::Error> {
        let mut entries = Vec::new();
        while let Some(raw) = input.next_element::<&'de RawValue>()? {
            entries.push(self.child(raw).map_err(de::Error::custom)?);
        }
        Ok(J::Array(entries))
    }
}

#[test]
fn bounds_and_precision() {
    assert!(J::parse(&format!("{}0{}", "[".repeat(65), "]".repeat(65))).is_err());
    assert!(J::parse(r#"[{"a":0,"\u0061":1}]"#).is_err());
    let number = "123456789012345678901234567890";
    assert_eq!(J::parse(number).unwrap().to_string(), number);
}

#[test]
fn codec() {
    for s in [
        r#"{"x":[null,true,false,1.9E-3,-0,99999999999999999999,"あ\n\ud83d\ude00"]}"#,
        "[]",
        "{}",
    ] {
        let v = J::parse(s).unwrap();
        assert_eq!(J::parse(&v.to_string()).unwrap(), v)
    }
    for s in [
        r#"{"a":1,"a":2}"#,
        r#""\uD800""#,
        "01",
        "+.1",
        "1.",
        "[true,]",
        "null!",
        "{",
        "",
    ] {
        assert!(J::parse(s).is_err())
    }
}
