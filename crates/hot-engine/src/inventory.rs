//! Text based plugin inventory persistence including path, version, fingerprint,
//! enabled flag and upgrade policy.

use std::collections::BTreeMap;
use std::path::Path;

use hot_engine_api::{HotEngineError, Result};

use crate::upgrade::UpgradePolicy;

pub const INVENTORY_HEADER: &str = "# hot-engine inventory v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryEntry {
    pub plugin_id: String,
    pub wasm_path: String,
    pub version: Option<String>,
    pub fingerprint: Option<u64>,
    pub enabled: bool,
    pub policy: UpgradePolicy,
}

impl InventoryEntry {
    pub fn new(plugin_id: impl Into<String>, wasm_path: impl Into<String>) -> Result<Self> {
        let entry = Self {
            plugin_id: plugin_id.into(),
            wasm_path: wasm_path.into(),
            version: None,
            fingerprint: None,
            enabled: true,
            policy: UpgradePolicy::default(),
        };

        entry.validate()?;

        Ok(entry)
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    pub fn with_fingerprint(mut self, fingerprint: u64) -> Self {
        self.fingerprint = Some(fingerprint);
        self
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    pub fn with_policy(mut self, policy: UpgradePolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn validate(&self) -> Result<()> {
        validate_plugin_id(&self.plugin_id)?;

        if self.wasm_path.trim().is_empty() {
            return Err(HotEngineError::Configuration(format!(
                "inventory entry '{}' requires a wasm path",
                self.plugin_id
            )));
        }

        if self.wasm_path.contains('\n') || self.wasm_path.contains('\r') {
            return Err(HotEngineError::Configuration(format!(
                "inventory entry '{}' wasm path must be single line",
                self.plugin_id
            )));
        }

        if let Some(version) = &self.version {
            if crate::catalog::parse_version(version.trim()).is_none() {
                return Err(HotEngineError::Configuration(format!(
                    "inventory entry '{}' has invalid version: {version}",
                    self.plugin_id
                )));
            }
        }

        Ok(())
    }
}

pub fn validate_plugin_id(plugin_id: &str) -> Result<()> {
    let trimmed = plugin_id.trim();

    if trimmed.is_empty() {
        return Err(HotEngineError::Configuration(
            "plugin id must not be empty".to_string(),
        ));
    }

    if trimmed.len() > 128 {
        return Err(HotEngineError::Configuration(
            "plugin id exceeds 128 characters".to_string(),
        ));
    }

    if trimmed
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control() || ch == ']' || ch == '[')
    {
        return Err(HotEngineError::Configuration(format!(
            "plugin id contains invalid characters: {trimmed}"
        )));
    }

    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct PluginInventory {
    entries: BTreeMap<String, InventoryEntry>,
}

impl PluginInventory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, plugin_id: &str) -> Option<&InventoryEntry> {
        self.entries.get(plugin_id)
    }

    pub fn contains(&self, plugin_id: &str) -> bool {
        self.entries.contains_key(plugin_id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &InventoryEntry> {
        self.entries.values()
    }

    pub fn plugin_ids(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }

    pub fn upsert(&mut self, entry: InventoryEntry) -> Result<()> {
        entry.validate()?;
        self.entries.insert(entry.plugin_id.clone(), entry);

        Ok(())
    }

    pub fn remove(&mut self, plugin_id: &str) -> Option<InventoryEntry> {
        self.entries.remove(plugin_id)
    }

    pub fn enabled_entries(&self) -> Vec<&InventoryEntry> {
        self.entries
            .values()
            .filter(|entry| entry.enabled)
            .collect()
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();

        out.push_str(INVENTORY_HEADER);
        out.push('\n');

        for entry in self.entries.values() {
            out.push('\n');
            out.push_str(&format!("[plugin.{}]\n", entry.plugin_id));
            out.push_str(&format!("path = {}\n", entry.wasm_path));

            if let Some(version) = &entry.version {
                out.push_str(&format!("version = {version}\n"));
            }

            if let Some(fingerprint) = entry.fingerprint {
                out.push_str(&format!("fingerprint = {fingerprint}\n"));
            }

            out.push_str(&format!("enabled = {}\n", entry.enabled));
            out.push_str(&format!("policy = {}\n", entry.policy.as_str()));
        }

        out
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut inventory = Self::new();
        let mut current: Option<InventoryEntry> = None;

        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if line.starts_with('[') && line.ends_with(']') {
                if let Some(entry) = current.take() {
                    inventory.upsert(entry)?;
                }

                let name = &line[1..line.len() - 1];
                let plugin_id = name.strip_prefix("plugin.").ok_or_else(|| {
                    HotEngineError::Configuration(format!(
                        "invalid inventory section on line {}: {name}",
                        index + 1
                    ))
                })?;

                let mut entry = InventoryEntry {
                    plugin_id: plugin_id.to_string(),
                    wasm_path: String::new(),
                    version: None,
                    fingerprint: None,
                    enabled: true,
                    policy: UpgradePolicy::default(),
                };

                validate_plugin_id(&entry.plugin_id)?;
                entry.wasm_path = String::new();
                current = Some(entry);

                continue;
            }

            let (key, value) = line.split_once('=').ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "invalid inventory line {}: {line}",
                    index + 1
                ))
            })?;

            let entry = current.as_mut().ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "inventory property outside section on line {}",
                    index + 1
                ))
            })?;

            let key = key.trim();
            let value = value.trim();

            match key {
                "path" => entry.wasm_path = value.to_string(),
                "version" => entry.version = Some(value.to_string()),
                "fingerprint" => {
                    entry.fingerprint = Some(value.parse().map_err(|_| {
                        HotEngineError::Configuration(format!(
                            "invalid fingerprint on line {}: {value}",
                            index + 1
                        ))
                    })?);
                }
                "enabled" => {
                    entry.enabled = match value {
                        "true" | "1" | "yes" => true,
                        "false" | "0" | "no" => false,
                        other => {
                            return Err(HotEngineError::Configuration(format!(
                                "invalid enabled flag on line {}: {other}",
                                index + 1
                            )));
                        }
                    };
                }
                "policy" => entry.policy = UpgradePolicy::parse(value)?,
                other => {
                    return Err(HotEngineError::Configuration(format!(
                        "unknown inventory key on line {}: {other}",
                        index + 1
                    )));
                }
            }
        }

        if let Some(entry) = current.take() {
            inventory.upsert(entry)?;
        }

        Ok(inventory)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        std::fs::write(path.as_ref(), self.to_text()).map_err(|error| {
            HotEngineError::Configuration(format!(
                "inventory is not writable: {}: {error}",
                path.as_ref().display()
            ))
        })
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let text = std::fs::read_to_string(path.as_ref()).map_err(|error| {
            HotEngineError::Configuration(format!(
                "inventory is not readable: {}: {error}",
                path.as_ref().display()
            ))
        })?;

        Self::parse(&text)
    }
}
