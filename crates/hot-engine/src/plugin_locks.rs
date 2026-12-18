//! Per-plugin reader / writer gates that serialize operations on the same plugin
//! while allowing parallel access across plugins.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use hot_engine_api::{HotEngineError, PluginId, Result};

#[derive(Debug, Default)]
pub struct PluginLocks {
    gates: RwLock<HashMap<PluginId, Arc<RwLock<()>>>>,
}

impl PluginLocks {
    pub fn new() -> Self {
        Self::default()
    }

    fn gate(&self, plugin_id: &PluginId) -> Result<Arc<RwLock<()>>> {
        if let Ok(guard) = self.gates.read() {
            if let Some(gate) = guard.get(plugin_id) {
                return Ok(Arc::clone(gate));
            }
        }

        let mut guard = self
            .gates
            .write()
            .map_err(|_| HotEngineError::Internal("plugin locks map poisoned".to_string()))?;

        if let Some(gate) = guard.get(plugin_id) {
            return Ok(Arc::clone(gate));
        }

        let gate = Arc::new(RwLock::new(()));

        guard.insert(plugin_id.clone(), Arc::clone(&gate));

        Ok(gate)
    }

    pub fn with_read<T>(&self, plugin_id: &PluginId, action: impl FnOnce() -> T) -> Result<T> {
        let gate = self.gate(plugin_id)?;

        let _guard = gate
            .read()
            .map_err(|_| HotEngineError::Internal("plugin read lock poisoned".to_string()))?;

        Ok(action())
    }

    pub fn with_write<T>(&self, plugin_id: &PluginId, action: impl FnOnce() -> T) -> Result<T> {
        let gate = self.gate(plugin_id)?;

        let _guard = gate
            .write()
            .map_err(|_| HotEngineError::Internal("plugin write lock poisoned".to_string()))?;

        Ok(action())
    }

    pub fn contains(&self, plugin_id: &PluginId) -> bool {
        match self.gates.read() {
            Ok(guard) => guard.contains_key(plugin_id),
            Err(_) => false,
        }
    }

    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        match self.gates.write() {
            Ok(mut guard) => guard.remove(plugin_id).is_some(),
            Err(_) => false,
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.gates.write() {
            guard.clear();
        }
    }

    pub fn tracked(&self) -> usize {
        match self.gates.read() {
            Ok(guard) => guard.len(),
            Err(_) => 0,
        }
    }
}
