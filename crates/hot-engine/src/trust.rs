//! Trusted fingerprint store: register, verify, revoke and persist plugin file
//! fingerprints as text.

use std::collections::HashMap;
use std::sync::RwLock;
use std::time::SystemTime;

use hot_engine_api::{HotEngineError, Result};

pub const TRUST_HEADER: &str = "# hot-engine trust store v1";
pub const MAX_TRUST_PLUGIN_ID_LEN: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustRecord {
    pub plugin_id: String,
    pub fingerprint: u64,
    pub version: Option<String>,
    pub trusted_at: SystemTime,
    pub note: Option<String>,
}

impl TrustRecord {
    pub fn to_text(&self) -> String {
        let version = self.version.clone().unwrap_or_else(|| "-".to_string());
        let note = self.note.clone().unwrap_or_else(|| "-".to_string());

        format!(
            "{} = {:016x} version={} note={}",
            self.plugin_id, self.fingerprint, version, note
        )
    }
}

#[derive(Debug, Default)]
pub struct TrustStore {
    records: RwLock<HashMap<String, TrustRecord>>,
}

impl TrustStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn validate_plugin_id(plugin_id: &str) -> Result<()> {
        if plugin_id.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "trust plugin_id must not be empty".to_string(),
            ));
        }

        if plugin_id.len() > MAX_TRUST_PLUGIN_ID_LEN {
            return Err(HotEngineError::Configuration(format!(
                "trust plugin_id must not exceed {} bytes",
                MAX_TRUST_PLUGIN_ID_LEN
            )));
        }

        if plugin_id.chars().any(|character| character.is_control())
            || plugin_id.chars().any(|character| character.is_whitespace())
        {
            return Err(HotEngineError::Configuration(
                "trust plugin_id must not contain whitespace or control characters".to_string(),
            ));
        }

        Ok(())
    }

    pub fn trust(&self, plugin_id: impl Into<String>, fingerprint: u64) -> Result<()> {
        self.trust_with_note(plugin_id, fingerprint, None, None)
    }

    pub fn trust_with_note(
        &self,
        plugin_id: impl Into<String>,
        fingerprint: u64,
        version: Option<String>,
        note: Option<String>,
    ) -> Result<()> {
        let plugin_id = plugin_id.into();

        Self::validate_plugin_id(&plugin_id)?;

        if fingerprint == 0 {
            return Err(HotEngineError::Configuration(
                "trust fingerprint must not be zero".to_string(),
            ));
        }

        let record = TrustRecord {
            plugin_id: plugin_id.clone(),
            fingerprint,
            version,
            trusted_at: SystemTime::now(),
            note,
        };

        let mut records = self
            .records
            .write()
            .map_err(|_| HotEngineError::Internal("trust store poisoned".to_string()))?;

        records.insert(plugin_id, record);

        Ok(())
    }

    pub fn verify(&self, plugin_id: &str, fingerprint: u64) -> Result<()> {
        let record = self.get(plugin_id).ok_or_else(|| {
            HotEngineError::Configuration(format!(
                "plugin '{}' is not present in the trust store",
                plugin_id
            ))
        })?;

        if record.fingerprint != fingerprint {
            return Err(HotEngineError::Configuration(format!(
                "plugin '{}' fingerprint mismatch: trusted {:016x}, observed {:016x}",
                plugin_id, record.fingerprint, fingerprint
            )));
        }

        Ok(())
    }

    pub fn is_trusted(&self, plugin_id: &str, fingerprint: u64) -> bool {
        match self.get(plugin_id) {
            Some(record) => record.fingerprint == fingerprint,
            None => false,
        }
    }

    pub fn get(&self, plugin_id: &str) -> Option<TrustRecord> {
        match self.records.read() {
            Ok(records) => records.get(plugin_id).cloned(),
            Err(_) => None,
        }
    }

    pub fn revoke(&self, plugin_id: &str) -> bool {
        match self.records.write() {
            Ok(mut records) => records.remove(plugin_id).is_some(),
            Err(_) => false,
        }
    }

    pub fn clear(&self) {
        if let Ok(mut records) = self.records.write() {
            records.clear();
        }
    }

    pub fn entries(&self) -> Vec<TrustRecord> {
        let mut entries: Vec<TrustRecord> = match self.records.read() {
            Ok(records) => records.values().cloned().collect(),
            Err(_) => Vec::new(),
        };

        entries.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));

        entries
    }

    pub fn len(&self) -> usize {
        match self.records.read() {
            Ok(records) => records.len(),
            Err(_) => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = vec![TRUST_HEADER.to_string()];

        for record in self.entries() {
            lines.push(record.to_text());
        }

        lines.join("\n")
    }

    pub fn parse(text: &str) -> Result<Self> {
        let store = Self::new();

        for (index, raw_line) in text.lines().enumerate() {
            let line_number = index + 1;
            let line = raw_line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let (plugin_id, rest) = line.split_once('=').ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "trust line {}: expected 'plugin_id = fingerprint ...'",
                    line_number
                ))
            })?;

            let plugin_id = plugin_id.trim();

            let mut parts = rest.split_whitespace();

            let fingerprint_text = parts.next().ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "trust line {}: fingerprint is missing",
                    line_number
                ))
            })?;

            let fingerprint = u64::from_str_radix(fingerprint_text, 16).map_err(|_| {
                HotEngineError::Configuration(format!(
                    "trust line {}: fingerprint '{}' is not hexadecimal",
                    line_number, fingerprint_text
                ))
            })?;

            let mut version: Option<String> = None;
            let mut note: Option<String> = None;

            for part in parts {
                if let Some(value) = part.strip_prefix("version=") {
                    if value != "-" {
                        version = Some(value.to_string());
                    }
                } else if let Some(value) = part.strip_prefix("note=") {
                    if value != "-" {
                        note = Some(value.to_string());
                    }
                }
            }

            store.trust_with_note(plugin_id, fingerprint, version, note)?;
        }

        Ok(store)
    }
}
