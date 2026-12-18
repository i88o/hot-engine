//! Minimal JSON value and object builder with correct string escaping.

use std::fmt::Write as _;

use hot_engine_api::{HotEngineError, Result};

use crate::audit_export::escape_json;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Integer(i64),
    Float(f64),
    Text(String),
    Array(Vec<JsonValue>),
    Object(JsonObject),
}

impl JsonValue {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    pub fn array_of(items: Vec<JsonValue>) -> Self {
        Self::Array(items)
    }

    pub fn to_json(&self) -> String {
        let mut output = String::new();

        self.write_json(&mut output);

        output
    }

    fn write_json(&self, output: &mut String) {
        match self {
            Self::Null => output.push_str("null"),
            Self::Bool(value) => output.push_str(if *value { "true" } else { "false" }),
            Self::Integer(value) => {
                let _ = write!(output, "{}", value);
            }
            Self::Float(value) => {
                if value.is_finite() {
                    let _ = write!(output, "{}", value);
                } else {
                    output.push_str("null");
                }
            }
            Self::Text(value) => {
                let _ = write!(output, "\"{}\"", escape_json(value));
            }
            Self::Array(items) => {
                output.push('[');

                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        output.push(',');
                    }

                    item.write_json(output);
                }

                output.push(']');
            }
            Self::Object(object) => object.write_json(output),
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value.as_str()),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct JsonObject {
    entries: Vec<(String, JsonValue)>,
}

impl JsonObject {
    pub fn new() -> Self {
        Self::default()
    }

    fn validate_key(key: &str) -> Result<()> {
        if key.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "json key must not be empty".to_string(),
            ));
        }

        if key.chars().any(|character| character.is_control()) {
            return Err(HotEngineError::Configuration(
                "json key must not contain control characters".to_string(),
            ));
        }

        Ok(())
    }

    pub fn set(&mut self, key: impl Into<String>, value: JsonValue) -> Result<&mut Self> {
        let key = key.into();

        Self::validate_key(&key)?;

        match self.entries.iter_mut().find(|(existing, _)| existing == &key) {
            Some((_, slot)) => {
                *slot = value;
            }
            None => {
                self.entries.push((key, value));
            }
        }

        Ok(self)
    }

    pub fn set_text(&mut self, key: impl Into<String>, value: impl Into<String>) -> Result<&mut Self> {
        self.set(key, JsonValue::Text(value.into()))
    }

    pub fn set_integer(&mut self, key: impl Into<String>, value: i64) -> Result<&mut Self> {
        self.set(key, JsonValue::Integer(value))
    }

    pub fn set_float(&mut self, key: impl Into<String>, value: f64) -> Result<&mut Self> {
        self.set(key, JsonValue::Float(value))
    }

    pub fn set_bool(&mut self, key: impl Into<String>, value: bool) -> Result<&mut Self> {
        self.set(key, JsonValue::Bool(value))
    }

    pub fn set_null(&mut self, key: impl Into<String>) -> Result<&mut Self> {
        self.set(key, JsonValue::Null)
    }

    pub fn set_array(&mut self, key: impl Into<String>, items: Vec<JsonValue>) -> Result<&mut Self> {
        self.set(key, JsonValue::Array(items))
    }

    pub fn set_object(&mut self, key: impl Into<String>, object: JsonObject) -> Result<&mut Self> {
        self.set(key, JsonValue::Object(object))
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.entries
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, value)| value)
    }

    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.entries.len();

        self.entries.retain(|(existing, _)| existing != key);

        self.entries.len() != before
    }

    pub fn keys(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|(key, _)| key.clone())
            .collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn to_json(&self) -> String {
        let mut output = String::new();

        self.write_json(&mut output);

        output
    }

    fn write_json(&self, output: &mut String) {
        output.push('{');

        for (index, (key, value)) in self.entries.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }

            let _ = write!(output, "\"{}\":", escape_json(key));

            value.write_json(output);
        }

        output.push('}');
    }
}

pub fn json_lines(objects: &[JsonObject]) -> String {
    objects
        .iter()
        .map(|object| object.to_json())
        .collect::<Vec<String>>()
        .join("\n")
}

pub fn json_array(objects: &[JsonObject]) -> String {
    let items: Vec<String> = objects
        .iter()
        .map(|object| object.to_json())
        .collect();

    format!("[{}]", items.join(","))
}
