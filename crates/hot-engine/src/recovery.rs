//! 版本历史与回滚栈。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use hot_engine_api::{HotEngineError, PluginConfig, PluginId, Result};

/// 默认保留的历史版本数量。
pub const DEFAULT_ROLLBACK_DEPTH: usize = 8;

/// 历史版本数量上限。
pub const MAX_ROLLBACK_DEPTH: usize = 64;

/// 一次成功装载的版本记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRecord {
    pub plugin_id: String,
    pub name: String,
    pub wasm_path: PathBuf,
    pub version: Option<String>,
    pub fingerprint: Option<u64>,
}

impl VersionRecord {
    pub fn new(
        plugin_id: impl Into<String>,
        name: impl Into<String>,
        wasm_path: impl Into<PathBuf>,
    ) -> Result<Self> {
        let record = Self {
            plugin_id: plugin_id.into(),
            name: name.into(),
            wasm_path: wasm_path.into(),
            version: None,
            fingerprint: None,
        };

        record.validate()?;

        Ok(record)
    }

    /// 从插件配置生成版本记录。
    pub fn from_config(plugin_id: &PluginId, config: &PluginConfig) -> Result<Self> {
        Self::new(plugin_id.as_str(), config.name.clone(), config.wasm_path.clone())
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        let version = version.into();

        if version.trim().is_empty() {
            self.version = None;
        } else {
            self.version = Some(version);
        }

        self
    }

    pub fn with_fingerprint(mut self, fingerprint: u64) -> Self {
        self.fingerprint = Some(fingerprint);

        self
    }

    pub fn validate(&self) -> Result<()> {
        let plugin_id = self.plugin_id.trim();

        if plugin_id.is_empty() {
            return Err(HotEngineError::Configuration(
                "version record plugin id must not be empty".to_string(),
            ));
        }

        if plugin_id.chars().any(char::is_control) {
            return Err(HotEngineError::Configuration(
                "version record plugin id must not contain control characters".to_string(),
            ));
        }

        if self.name.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "version record plugin name must not be empty".to_string(),
            ));
        }

        if self.wasm_path.file_name().is_none() {
            return Err(HotEngineError::Configuration(format!(
                "version record wasm path must point to a file: {}",
                self.wasm_path.to_string_lossy()
            )));
        }

        Ok(())
    }

    pub fn to_config(&self) -> PluginConfig {
        PluginConfig::new(self.name.clone(), self.wasm_path.clone())
    }

    pub fn plugin(&self) -> Result<PluginId> {
        if self.plugin_id.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "version record plugin id must not be empty".to_string(),
            ));
        }

        Ok(PluginId::from(self.plugin_id.as_str()))
    }

    pub fn to_text(&self) -> String {
        let version = self.version.clone().unwrap_or_else(|| "-".to_string());
        let fingerprint = match self.fingerprint {
            Some(value) => format!("{value:016x}"),
            None => "-".to_string(),
        };

        format!(
            "{} v{} ({}), fingerprint {}",
            self.plugin_id,
            version,
            self.wasm_path.to_string_lossy(),
            fingerprint
        )
    }
}

/// 每个插件独立的版本回滚栈。
pub struct RollbackStack {
    capacity: usize,
    inner: Mutex<HashMap<String, Vec<VersionRecord>>>,
}

impl Default for RollbackStack {
    fn default() -> Self {
        Self::new()
    }
}

impl RollbackStack {
    pub fn new() -> Self {
        Self::with_depth(DEFAULT_ROLLBACK_DEPTH)
            .unwrap_or_else(|_| Self {
                capacity: DEFAULT_ROLLBACK_DEPTH,
                inner: Mutex::new(HashMap::new()),
            })
    }

    pub fn with_depth(depth: usize) -> Result<Self> {
        if depth == 0 || depth > MAX_ROLLBACK_DEPTH {
            return Err(HotEngineError::Configuration(format!(
                "rollback depth must be between 1 and {MAX_ROLLBACK_DEPTH}"
            )));
        }

        Ok(Self {
            capacity: depth,
            inner: Mutex::new(HashMap::new()),
        })
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<VersionRecord>>> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 记录一次装载版本；与最新记录完全相同时不重复入栈。
    pub fn push(&self, record: VersionRecord) -> bool {
        if record.validate().is_err() {
            return false;
        }

        let mut guard = self.lock();
        let stack = guard.entry(record.plugin_id.clone()).or_default();

        if stack.last() == Some(&record) {
            return false;
        }

        stack.push(record);

        while stack.len() > self.capacity {
            stack.remove(0);
        }

        true
    }

    /// 当前生效版本。
    pub fn current(&self, plugin_id: &str) -> Option<VersionRecord> {
        let guard = self.lock();

        guard.get(plugin_id).and_then(|stack| stack.last()).cloned()
    }

    /// 上一个可回滚版本。
    pub fn previous(&self, plugin_id: &str) -> Option<VersionRecord> {
        let guard = self.lock();

        let stack = guard.get(plugin_id)?;

        if stack.len() < 2 {
            return None;
        }

        stack.get(stack.len() - 2).cloned()
    }

    /// 按从旧到新的顺序返回历史。
    pub fn history(&self, plugin_id: &str) -> Vec<VersionRecord> {
        let guard = self.lock();

        guard.get(plugin_id).cloned().unwrap_or_default()
    }

    pub fn depth_of(&self, plugin_id: &str) -> usize {
        let guard = self.lock();

        guard.get(plugin_id).map(|stack| stack.len()).unwrap_or(0)
    }

    /// 丢弃指定插件的全部历史，返回丢弃数量。
    pub fn forget(&self, plugin_id: &str) -> usize {
        let mut guard = self.lock();

        guard
            .remove(plugin_id)
            .map(|stack| stack.len())
            .unwrap_or(0)
    }

    /// 弹出最新一条记录。
    pub fn pop(&self, plugin_id: &str) -> Option<VersionRecord> {
        let mut guard = self.lock();
        let stack = guard.get_mut(plugin_id)?;

        let record = stack.pop();

        if stack.is_empty() {
            guard.remove(plugin_id);
        }

        record
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    pub fn plugins(&self) -> Vec<String> {
        let guard = self.lock();
        let mut plugin_ids: Vec<String> = guard.keys().cloned().collect();

        plugin_ids.sort();

        plugin_ids
    }

    pub fn total_records(&self) -> usize {
        self.lock().values().map(|stack| stack.len()).sum()
    }

    pub fn to_text(&self) -> String {
        let guard = self.lock();
        let mut plugin_ids: Vec<&String> = guard.keys().collect();

        plugin_ids.sort();

        let mut lines = Vec::new();

        for plugin_id in plugin_ids {
            if let Some(stack) = guard.get(plugin_id) {
                let records: Vec<String> = stack.iter().map(|record| record.to_text()).collect();

                lines.push(format!("{plugin_id}: {}", records.join(" -> ")));
            }
        }

        lines.join("\n")
    }
}

impl crate::HotEngine {
    /// 记录一次成功装载的版本。
    pub fn remember_loaded(&self, plugin_id: &PluginId, config: &PluginConfig) -> bool {
        match VersionRecord::from_config(plugin_id, config) {
            Ok(record) => self.history.push(record),
            Err(_) => false,
        }
    }
}
