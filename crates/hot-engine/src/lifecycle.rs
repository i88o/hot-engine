//! Lifecycle tracking for loaded plugins: load time, reload count, generation and
//! unload cleanup.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;
use std::time::SystemTime;

use hot_engine_api::{PluginConfig, PluginId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginLifecycleRecord {
    pub plugin_id: String,
    pub name: String,
    pub wasm_path: PathBuf,
    pub loaded_at: SystemTime,
    pub reload_count: u32,
    pub last_reload_at: Option<SystemTime>,
    pub generation: u32,
}

impl PluginLifecycleRecord {
    pub fn has_been_reloaded(&self) -> bool {
        self.reload_count > 0
    }

    pub fn age(&self) -> Option<std::time::Duration> {
        SystemTime::now().duration_since(self.loaded_at).ok()
    }
}

pub struct LifecycleTracker {
    records: RwLock<HashMap<PluginId, PluginLifecycleRecord>>,
}

impl LifecycleTracker {
    pub fn new() -> Self {
        Self {
            records: RwLock::new(HashMap::new()),
        }
    }

    pub fn on_load(&self, plugin_id: &PluginId, config: &PluginConfig) {
        let record = PluginLifecycleRecord {
            plugin_id: plugin_id.as_str().to_string(),
            name: config.name.trim().to_string(),
            wasm_path: config.wasm_path.clone(),
            loaded_at: SystemTime::now(),
            reload_count: 0,
            last_reload_at: None,
            generation: 1,
        };

        let mut guard = match self.records.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        guard.insert(plugin_id.clone(), record);
    }

    pub fn on_reload(&self, plugin_id: &PluginId, config: &PluginConfig) {
        let mut guard = match self.records.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        match guard.get_mut(plugin_id) {
            Some(record) => {
                record.name = config.name.trim().to_string();
                record.wasm_path = config.wasm_path.clone();
                record.reload_count = record.reload_count.saturating_add(1);
                record.last_reload_at = Some(SystemTime::now());
                record.generation = record.generation.saturating_add(1);
            }
            None => {
                drop(guard);
                self.on_load(plugin_id, config);
            }
        }
    }

    pub fn on_unload(&self, plugin_id: &PluginId) -> Option<PluginLifecycleRecord> {
        match self.records.write() {
            Ok(mut guard) => guard.remove(plugin_id),
            Err(poisoned) => poisoned.into_inner().remove(plugin_id),
        }
    }

    pub fn get(&self, plugin_id: &PluginId) -> Option<PluginLifecycleRecord> {
        match self.records.read() {
            Ok(guard) => guard.get(plugin_id).cloned(),
            Err(poisoned) => poisoned.into_inner().get(plugin_id).cloned(),
        }
    }

    pub fn all(&self) -> Vec<PluginLifecycleRecord> {
        let records: Vec<PluginLifecycleRecord> = match self.records.read() {
            Ok(guard) => guard.values().cloned().collect(),
            Err(poisoned) => poisoned.into_inner().values().cloned().collect(),
        };

        let mut records = records;
        records.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));
        records
    }

    pub fn tracked(&self) -> usize {
        match self.records.read() {
            Ok(guard) => guard.len(),
            Err(poisoned) => poisoned.into_inner().len(),
        }
    }

    pub fn contains(&self, plugin_id: &PluginId) -> bool {
        self.get(plugin_id).is_some()
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.records.write() {
            guard.clear();
        }
    }
}

impl Default for LifecycleTracker {
    fn default() -> Self {
        Self::new()
    }
}
