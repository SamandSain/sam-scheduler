//! Bounded JSON decoding with unique keys, including opaque nested maps.
use serde::{
    Deserialize,
    de::{self, DeserializeOwned, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;
pub fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    parse_bounded(bytes, crate::request_policy::MAX_REQUEST_BYTES)
}

/// `parse` for the contents of a named file: an error says which file, and that a file which is not JSON is not JSON
/// (instead of "expected value at line 1 column 1").
pub fn parse_named<T: DeserializeOwned>(bytes: &[u8], file: &str) -> Result<T, String> {
    // A file saved by Windows PowerShell may start with a UTF-8 or UTF-16 byte-order mark: read it as plain UTF-8.
    let plain = crate::text_input::utf8_bytes(bytes).map_err(|e| format!("The file {file}: {e}"))?;
    let bytes: &[u8] = &plain;
    if bytes.len() <= crate::request_policy::MAX_REQUEST_BYTES
        && let Err(e) = serde_json::from_slice::<Value>(bytes)
        && (e.is_syntax() || e.is_eof())
    {
        return Err(crate::file_messages::not_json(file, &e, bytes));
    }
    parse(bytes).map_err(|e| format!("The file {file}: {e}"))
}

pub fn parse_bounded<T: DeserializeOwned>(bytes: &[u8], max_bytes: usize) -> Result<T, String> {
    if bytes.len() > max_bytes {
        let limit = if max_bytes % (1 << 20) == 0 {
            format!("{} MiB", max_bytes >> 20)
        } else {
            format!("{max_bytes} bytes")
        };
        return Err(format!("JSON exceeds {limit}"));
    }
    let plain = crate::text_input::utf8_bytes(bytes)?;
    let mut unique: UniqueValue = serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
    crate::legacy_names::translate(&mut unique.0);
    serde_json::from_value(unique.0).map_err(|e| e.to_string())
}
struct UniqueValue(Value);
impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct UniqueVisitor;
        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = UniqueValue;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON with unique object keys")
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(UniqueValue(v.into()))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(UniqueValue(v.into()))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(UniqueValue(v.into()))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                serde_json::Number::from_f64(v)
.map(|n| UniqueValue(Value::Number(n)))
.ok_or_else(|| E::custom("Invalid JSON number"))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(UniqueValue(v.into()))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(UniqueValue(v.into()))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Null))
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut values = vec![];
                while let Some(value) = seq.next_element::<UniqueValue>()? {
                    values.push(value.0);
                }
                Ok(UniqueValue(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut values = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if values.contains_key(&key) {
                        return Err(de::Error::custom(format!(
                            "Duplicate JSON object key: {key:?}"
)));
                    }
                    let value = map.next_value::<UniqueValue>()?;
                    values.insert(key, value.0);
                }
                Ok(UniqueValue(Value::Object(values)))
            }
        }
        d.deserialize_any(UniqueVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JSON file saved by Windows PowerShell (UTF-8 or UTF-16 with a byte-order mark) reads like plain UTF-8, through
    /// every entry point the command line and the server use.
    #[test]
    fn json_with_a_byte_order_mark_is_read() {
        let text = "{\"name\":\"Plan\",\"n\":3}";
        let mut utf8 = vec![0xEF, 0xBB, 0xBF];
        utf8.extend_from_slice(text.as_bytes());
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        for bytes in [text.as_bytes().to_vec(), utf8, utf16] {
            let value: Value = parse(&bytes).unwrap();
            assert_eq!(value["n"], 3);
            let named: Value = parse_named(&bytes, "REQUEST.json").unwrap();
            assert_eq!(named["name"], "Plan");
        }
        assert!(parse_named::<Value>(b"\xEF\xBB\xBF{not json", "REQUEST.json").unwrap_err().contains("REQUEST.json"));
    }

    /// A text that hides nesting inside a private marker of the JSON library went around its depth limit and ended the
    /// whole program (RUSTSEC-2026-0650, fixed in serde_json 1.0.157). It has to be an ordinary refusal.
    #[test]
    fn hidden_nesting_is_refused_and_does_not_end_the_program() {
        let mut nested = "1".to_owned();
        for _ in 0..400 {
            let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120)).replace('\\', "\\u005c").replace('"', "\\u0022");
            nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
        }
        // As much room as a thread of the server has.
        let refused = std::thread::Builder::new().stack_size(2 << 20).spawn(move || {
            (serde_json::from_str::<Value>(&nested).is_err(), parse::<Value>(nested.as_bytes()).is_err())
        }).unwrap().join().unwrap();
        assert_eq!(refused, (true, true));
    }
}
