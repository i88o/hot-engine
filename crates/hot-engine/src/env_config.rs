//! Environment variable configuration with prefix filtering and typed accessors.

use std::collections::BTreeMap;
use std::time::Duration;

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_ENV_PREFIX: &str = "HOT_ENGINE_";

#[derive(Debug, Clone, Default)]
pub struct EnvConfig {
    prefix: String,
    entries: BTreeMap<String, String>,
}

impl EnvConfig {
    pub fn capture(prefix: impl Into<String>) -> Result<Self> {
        let prefix = prefix.into();

        if prefix.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "env prefix must not be empty".to_string(),
            ));
        }

        let mut entries: BTreeMap<String, String> = BTreeMap::new();

        for (name, value) in std::env::vars() {
            if let Some(stripped) = name.strip_prefix(prefix.as_str()) {
                if stripped.is_empty() {
                    continue;
                }

                entries.insert(stripped.to_ascii_lowercase(), value);
            }
        }

        Ok(Self { prefix, entries })
    }

    pub fn with_default_prefix() -> Result<Self> {
        Self::capture(DEFAULT_ENV_PREFIX)
    }

    pub fn from_pairs(prefix: impl Into<String>, pairs: &[(&str, &str)]) -> Result<Self> {
        let mut config = Self {
            prefix: prefix.into(),
            entries: BTreeMap::new(),
        };

        for (key, value) in pairs {
            config.set(key, *value)?;
        }

        Ok(config)
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn set(&mut self, key: impl AsRef<str>, value: impl Into<String>) -> Result<()> {
        let key = key.as_ref().trim().to_ascii_lowercase();

        if key.is_empty() {
            return Err(HotEngineError::Configuration(
                "env config key must not be empty".to_string(),
            ));
        }

        if key.len() > 128 {
            return Err(HotEngineError::Configuration(
                "env config key must not exceed 128 bytes".to_string(),
            ));
        }

        if key
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        {
            return Err(HotEngineError::Configuration(
                "env config key must not contain whitespace or control characters".to_string(),
            ));
        }

        self.entries.insert(key, value.into());

        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .get(&key.trim().to_ascii_lowercase())
            .map(|value| value.as_str())
    }

    pub fn get_str(&self, key: &str) -> Result<&str> {
        self.get(key).ok_or_else(|| {
            HotEngineError::Configuration(format!(
                "env config key missing: {}{}",
                self.prefix,
                key.trim().to_ascii_uppercase()
            ))
        })
    }

    pub fn get_or(&self, key: &str, fallback: &str) -> String {
        match self.get(key) {
            Some(value) => value.to_string(),
            None => fallback.to_string(),
        }
    }

    pub fn get_u64(&self, key: &str) -> Result<u64> {
        let value = self.get_str(key)?;

        value.parse::<u64>().map_err(|_| {
            HotEngineError::Configuration(format!(
                "env config value for '{}' is not a u64: '{}'",
                key, value
            ))
        })
    }

    pub fn get_u64_or(&self, key: &str, fallback: u64) -> Result<u64> {
        match self.get(key) {
            Some(_) => self.get_u64(key),
            None => Ok(fallback),
        }
    }

    pub fn get_i64(&self, key: &str) -> Result<i64> {
        let value = self.get_str(key)?;

        value.parse::<i64>().map_err(|_| {
            HotEngineError::Configuration(format!(
                "env config value for '{}' is not an i64: '{}'",
                key, value
            ))
        })
    }

    pub fn get_f64(&self, key: &str) -> Result<f64> {
        let value = self.get_str(key)?;

        value.parse::<f64>().map_err(|_| {
            HotEngineError::Configuration(format!(
                "env config value for '{}' is not an f64: '{}'",
                key, value
            ))
        })
    }

    pub fn get_bool(&self, key: &str) -> Result<bool> {
        let value = self.get_str(key)?;

        match value.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" | "on" => Ok(true),
            "false" | "no" | "0" | "off" => Ok(false),
            _ => Err(HotEngineError::Configuration(format!(
                "env config value for '{}' is not a bool: '{}'",
                key, value
            ))),
        }
    }

    pub fn get_bool_or(&self, key: &str, fallback: bool) -> Result<bool> {
        match self.get(key) {
            Some(_) => self.get_bool(key),
            None => Ok(fallback),
        }
    }

    pub fn get_duration_ms(&self, key: &str) -> Result<Duration> {
        let value = self.get_u64(key)?;

        if value == 0 {
            return Err(HotEngineError::Configuration(format!(
                "env config duration for '{}' must be greater than zero",
                key
            )));
        }

        Ok(Duration::from_millis(value))
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(&key.trim().to_ascii_lowercase())
    }

    pub fn keys(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = vec![format!("env config prefix={}", self.prefix)];

        for (key, value) in &self.entries {
            lines.push(format!("  {}={}", key, value));
        }

        lines.join("\n")
    }
}
