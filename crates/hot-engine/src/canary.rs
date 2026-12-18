//! Stable-hash canary policy used for percentage based rollout decisions per
//! plugin.

use std::collections::HashMap;
use std::sync::RwLock;

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_CANARY_SALT: u64 = 0x2545_f491_4f6c_dd1d;
pub const MAX_CANARY_PLUGIN_ID_LEN: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanaryPolicy {
    percent: u8,
    salt: u64,
}

impl CanaryPolicy {
    pub fn new(percent: u8) -> Result<Self> {
        if percent > 100 {
            return Err(HotEngineError::Configuration(
                "canary percent must be within 0..=100".to_string(),
            ));
        }

        Ok(Self {
            percent,
            salt: DEFAULT_CANARY_SALT,
        })
    }

    pub fn with_salt(mut self, salt: u64) -> Self {
        self.salt = salt;
        self
    }

    pub fn disabled() -> Self {
        Self {
            percent: 0,
            salt: DEFAULT_CANARY_SALT,
        }
    }

    pub fn full() -> Self {
        Self {
            percent: 100,
            salt: DEFAULT_CANARY_SALT,
        }
    }

    pub fn percent(&self) -> u8 {
        self.percent
    }

    pub fn salt(&self) -> u64 {
        self.salt
    }

    pub fn is_disabled(&self) -> bool {
        self.percent == 0
    }

    pub fn is_full(&self) -> bool {
        self.percent == 100
    }

    pub fn bucket(&self, plugin_id: &str) -> u8 {
        let mut hash = self.salt;

        for byte in plugin_id.as_bytes() {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }

        (hash % 100) as u8
    }

    pub fn admits(&self, plugin_id: &str) -> bool {
        if self.is_disabled() {
            return false;
        }

        if self.is_full() {
            return true;
        }

        self.bucket(plugin_id) < self.percent
    }

    pub fn to_text(&self) -> String {
        format!("canary percent={} salt={:016x}", self.percent, self.salt)
    }
}

impl Default for CanaryPolicy {
    fn default() -> Self {
        Self::disabled()
    }
}

#[derive(Debug, Clone)]
pub struct CanaryEntry {
    pub plugin_id: String,
    pub policy: CanaryPolicy,
    pub admitted: bool,
    pub bucket: u8,
}

#[derive(Debug, Default)]
pub struct CanaryRegistry {
    default_percent: RwLock<u8>,
    overrides: RwLock<HashMap<String, CanaryPolicy>>,
}

impl CanaryRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_default_percent(percent: u8) -> Result<Self> {
        let registry = Self::new();

        registry.set_default_percent(percent)?;

        Ok(registry)
    }

    pub fn set_default_percent(&self, percent: u8) -> Result<()> {
        if percent > 100 {
            return Err(HotEngineError::Configuration(
                "canary default percent must be within 0..=100".to_string(),
            ));
        }

        let mut guard = self
            .default_percent
            .write()
            .map_err(|_| HotEngineError::Internal("canary registry poisoned".to_string()))?;

        *guard = percent;

        Ok(())
    }

    pub fn default_percent(&self) -> u8 {
        match self.default_percent.read() {
            Ok(guard) => *guard,
            Err(_) => 0,
        }
    }

    fn validate_plugin_id(plugin_id: &str) -> Result<()> {
        if plugin_id.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "canary plugin_id must not be empty".to_string(),
            ));
        }

        if plugin_id.len() > MAX_CANARY_PLUGIN_ID_LEN {
            return Err(HotEngineError::Configuration(format!(
                "canary plugin_id must not exceed {} bytes",
                MAX_CANARY_PLUGIN_ID_LEN
            )));
        }

        if plugin_id.chars().any(|character| character.is_control())
            || plugin_id.chars().any(|character| character.is_whitespace())
        {
            return Err(HotEngineError::Configuration(
                "canary plugin_id must not contain whitespace or control characters".to_string(),
            ));
        }

        Ok(())
    }

    pub fn set(&self, plugin_id: impl Into<String>, policy: CanaryPolicy) -> Result<()> {
        let plugin_id = plugin_id.into();

        Self::validate_plugin_id(&plugin_id)?;

        let mut overrides = self
            .overrides
            .write()
            .map_err(|_| HotEngineError::Internal("canary registry poisoned".to_string()))?;

        overrides.insert(plugin_id, policy);

        Ok(())
    }

    pub fn set_percent(&self, plugin_id: impl Into<String>, percent: u8) -> Result<()> {
        self.set(plugin_id, CanaryPolicy::new(percent)?)
    }

    pub fn remove(&self, plugin_id: &str) -> bool {
        match self.overrides.write() {
            Ok(mut overrides) => overrides.remove(plugin_id).is_some(),
            Err(_) => false,
        }
    }

    pub fn policy_for(&self, plugin_id: &str) -> CanaryPolicy {
        match self.overrides.read() {
            Ok(overrides) => match overrides.get(plugin_id) {
                Some(policy) => *policy,
                None => CanaryPolicy {
                    percent: self.default_percent(),
                    salt: DEFAULT_CANARY_SALT,
                },
            },
            Err(_) => CanaryPolicy::disabled(),
        }
    }

    pub fn admits(&self, plugin_id: &str) -> bool {
        self.policy_for(plugin_id).admits(plugin_id)
    }

    pub fn entry(&self, plugin_id: &str) -> CanaryEntry {
        let policy = self.policy_for(plugin_id);

        CanaryEntry {
            plugin_id: plugin_id.to_string(),
            policy,
            admitted: policy.admits(plugin_id),
            bucket: policy.bucket(plugin_id),
        }
    }

    pub fn entries(&self) -> Vec<CanaryEntry> {
        let plugin_ids: Vec<String> = match self.overrides.read() {
            Ok(overrides) => overrides.keys().cloned().collect(),
            Err(_) => Vec::new(),
        };

        let mut entries: Vec<CanaryEntry> = plugin_ids
            .into_iter()
            .map(|plugin_id| self.entry(&plugin_id))
            .collect();

        entries.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));

        entries
    }

    pub fn tracked(&self) -> usize {
        match self.overrides.read() {
            Ok(overrides) => overrides.len(),
            Err(_) => 0,
        }
    }

    pub fn clear(&self) {
        if let Ok(mut overrides) = self.overrides.write() {
            overrides.clear();
        }
    }

    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = vec![format!(
            "canary default_percent={} tracked={}",
            self.default_percent(),
            self.tracked()
        )];

        for entry in self.entries() {
            lines.push(format!(
                "  {} percent={} bucket={} admitted={}",
                entry.plugin_id,
                entry.policy.percent(),
                entry.bucket,
                entry.admitted
            ));
        }

        lines.join("\n")
    }
}
