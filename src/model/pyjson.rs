//! Ordered JSON values and Python-compatible JSON string emission.

/// An ordered JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// The JSON null value.
    Null,
    /// A JSON boolean.
    Bool(bool),
    /// A signed 64-bit JSON integer.
    Int(i64),
    /// A finite JSON floating-point number.
    Float(f64),
    /// A JSON string.
    Str(String),
    /// A JSON array whose elements retain their order.
    Array(Vec<Json>),
    /// An insertion-ordered object; duplicate keys are allowed by construction.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Serialises this value with Python `json.dumps` defaults.
    pub fn to_python_json(&self) -> String {
        let mut out = String::new();
        self.write_python_json(&mut out);
        out
    }

    /// Converts a parsed `serde_json::Value`, preserving object order.
    pub fn from_serde(value: &serde_json::Value) -> Json {
        match value {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(*value),
            serde_json::Value::Number(value) => value.as_i64().map_or_else(
                || {
                    Self::Float(
                        value
                            .as_f64()
                            .expect("serde_json numbers are representable as f64"),
                    )
                },
                Self::Int,
            ),
            serde_json::Value::String(value) => Self::Str(value.clone()),
            serde_json::Value::Array(values) => {
                Self::Array(values.iter().map(Self::from_serde).collect())
            }
            serde_json::Value::Object(values) => Self::Object(
                values
                    .iter()
                    .map(|(key, value)| (key.clone(), Self::from_serde(value)))
                    .collect(),
            ),
        }
    }

    /// Parses JSON text and converts it to an ordered JSON value.
    pub fn parse(text: &str) -> Option<Json> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        Some(Self::from_serde(&value))
    }

    /// Returns the value associated with an object key, if present.
    ///
    /// For duplicate keys, the last value is returned, matching JSON object lookup
    /// behavior while leaving all entries available in the ordered representation.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(entries) => entries
                .iter()
                .rev()
                .find_map(|(entry_key, value)| (entry_key == key).then_some(value)),
            _ => None,
        }
    }

    fn write_python_json(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(true) => out.push_str("true"),
            Self::Bool(false) => out.push_str("false"),
            Self::Int(value) => out.push_str(&value.to_string()),
            Self::Float(value) => {
                out.push_str(&crate::model::pyfloat::format_py_float(*value));
            }
            Self::Str(value) => write_python_string(out, value),
            Self::Array(values) => {
                out.push('[');
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    value.write_python_json(out);
                }
                out.push(']');
            }
            Self::Object(entries) => {
                out.push('{');
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    write_python_string(out, key);
                    out.push_str(": ");
                    value.write_python_json(out);
                }
                out.push('}');
            }
        }
    }
}

/// Appends a Python-compatible JSON string literal, including surrounding quotes.
pub fn write_python_string(out: &mut String, value: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    fn write_u16_escape(out: &mut String, value: u16, hex: &[u8; 16]) {
        out.push_str("\\u");
        out.push(hex[(value >> 12) as usize] as char);
        out.push(hex[((value >> 8) & 0x0f) as usize] as char);
        out.push(hex[((value >> 4) & 0x0f) as usize] as char);
        out.push(hex[(value & 0x0f) as usize] as char);
    }

    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            // Python-compatible JSON leaves DEL literal, alongside slash.
            '\u{007f}' | '/' => out.push(character),
            '\u{0000}'..='\u{001f}' => write_u16_escape(out, character as u16, HEX),
            '\u{0020}'..='\u{007e}' => out.push(character),
            _ => {
                let mut utf16 = [0; 2];
                let encoded = character.encode_utf16(&mut utf16);
                for unit in encoded.iter() {
                    write_u16_escape(out, *unit, HEX);
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{Json, write_python_string};

    fn corpus() -> Vec<Value> {
        serde_json::from_str(include_str!("../../tests/fixtures/pyjson.json"))
            .expect("valid pyjson fixture")
    }

    #[test]
    fn matches_python_json_fixture_byte_for_byte() {
        for entry in corpus() {
            let value = &entry["value"];
            let expected = entry["python_json"].as_str().expect("Python JSON string");
            assert_eq!(Json::from_serde(value).to_python_json(), expected);
        }
    }

    #[test]
    fn escapes_surrogate_pairs_and_preserves_del_and_slash() {
        let mut output = String::new();
        write_python_string(&mut output, "😀 /\u{007f}");
        assert_eq!(output, "\"\\ud83d\\ude00 /\u{007f}\"");
    }

    #[test]
    fn uses_short_and_unicode_control_escapes() {
        let mut output = String::new();
        write_python_string(&mut output, "\u{0008}\t\n\u{000c}\r\u{0000}\u{001f}");
        assert_eq!(output, r#""\b\t\n\f\r\u0000\u001f""#);
    }

    #[test]
    fn writes_empty_and_nested_containers_with_python_separators() {
        assert_eq!(Json::Object(Vec::new()).to_python_json(), "{}");
        assert_eq!(Json::Array(Vec::new()).to_python_json(), "[]");
        let nested = Json::Object(vec![(
            "outer".to_owned(),
            Json::Array(vec![Json::Object(vec![("x".to_owned(), Json::Int(1))])]),
        )]);
        assert_eq!(nested.to_python_json(), r#"{"outer": [{"x": 1}]}"#);
    }

    #[test]
    fn duplicate_keys_emit_in_order_and_lookup_uses_last_value() {
        let value = Json::Object(vec![
            ("second".to_owned(), Json::Int(1)),
            ("first".to_owned(), Json::Int(2)),
            ("second".to_owned(), Json::Int(3)),
        ]);
        assert_eq!(
            value.to_python_json(),
            r#"{"second": 1, "first": 2, "second": 3}"#
        );
        assert_eq!(value.get("second"), Some(&Json::Int(3)));

        let parsed = Json::parse(&value.to_python_json()).expect("valid duplicate-key JSON");
        assert_eq!(parsed.to_python_json(), r#"{"second": 3, "first": 2}"#);
        assert_eq!(parsed.get("second"), Some(&Json::Int(3)));
    }

    #[test]
    fn escapes_an_inner_json_string_again_when_embedded() {
        let inner_status = r#"{"SimulationSpeed": 1.0}"#;
        let value = Json::Str(inner_status.to_owned());
        assert_eq!(value.to_python_json(), r#""{\"SimulationSpeed\": 1.0}""#);
    }

    #[test]
    fn parse_and_emit_round_trip_the_corpus() {
        for entry in corpus() {
            let encoded_value =
                serde_json::to_string(&entry["value"]).expect("serialize fixture value");
            let parsed = Json::parse(&encoded_value).expect("parse fixture value");
            assert_eq!(
                parsed.to_python_json(),
                entry["python_json"].as_str().expect("Python JSON string")
            );
        }
    }
}
