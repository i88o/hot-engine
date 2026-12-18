//! 插件级资源配额：限制单个插件能占用的内存、实例数与输出体积。
//!
//! 引擎级上限只能保证"整体不炸"，挡不住单个插件把额度吃光导致其他插件饿死。
//! 本模块按插件分配资源额度，并在加载前做预算校验。

use std::collections::BTreeMap;
use std::sync::RwLock;

use hot_engine_api::{HotEngineError, PluginId, Result};

/// 默认单插件内存额度：32 MiB。
pub const DEFAULT_PLUGIN_MEMORY_BYTES: usize = 32 * 1024 * 1024;

/// 默认单插件实例额度。
pub const DEFAULT_PLUGIN_INSTANCES: usize = 4;

/// 默认单插件输出额度：8 MiB。
pub const DEFAULT_PLUGIN_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// 单个插件的资源额度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginResourceQuota {
    memory_bytes: usize,
    instances: usize,
    output_bytes: usize,
}

impl PluginResourceQuota {
    pub fn new(memory_bytes: usize, instances: usize, output_bytes: usize) -> Result<Self> {
        let quota = Self {
            memory_bytes,
            instances,
            output_bytes,
        };

        quota.validate()?;

        Ok(quota)
    }

    pub fn with_memory_bytes(mut self, memory_bytes: usize) -> Result<Self> {
        if memory_bytes == 0 {
            return Err(HotEngineError::Configuration(
                "plugin memory quota must be greater than zero".to_string(),
            ));
        }

        self.memory_bytes = memory_bytes;
        Ok(self)
    }

    pub fn with_instances(mut self, instances: usize) -> Result<Self> {
        if instances == 0 {
            return Err(HotEngineError::Configuration(
                "plugin instance quota must be greater than zero".to_string(),
            ));
        }

        self.instances = instances;
        Ok(self)
    }

    pub fn with_output_bytes(mut self, output_bytes: usize) -> Result<Self> {
        if output_bytes == 0 {
            return Err(HotEngineError::Configuration(
                "plugin output quota must be greater than zero".to_string(),
            ));
        }

        self.output_bytes = output_bytes;
        Ok(self)
    }

    pub fn memory_bytes(&self) -> usize {
        self.memory_bytes
    }

    pub fn instances(&self) -> usize {
        self.instances
    }

    pub fn output_bytes(&self) -> usize {
        self.output_bytes
    }

    pub fn validate(&self) -> Result<()> {
        if self.memory_bytes == 0 {
            return Err(HotEngineError::Configuration(
                "plugin memory quota must be greater than zero".to_string(),
            ));
        }

        if self.instances == 0 {
            return Err(HotEngineError::Configuration(
                "plugin instance quota must be greater than zero".to_string(),
            ));
        }

        if self.output_bytes == 0 {
            return Err(HotEngineError::Configuration(
                "plugin output quota must be greater than zero".to_string(),
            ));
        }

        Ok(())
    }

    /// 校验一次输出是否在额度内。
    pub fn check_output(&self, length: usize) -> Result<()> {
        if length <= self.output_bytes {
            return Ok(());
        }

        Err(HotEngineError::Configuration(format!(
            "plugin output of {length} bytes exceeds quota of {} bytes",
            self.output_bytes
        )))
    }

    pub fn to_text(&self) -> String {
        format!(
            "memory={}MiB instances={} output={}MiB",
            self.memory_bytes / (1024 * 1024),
            self.instances,
            self.output_bytes / (1024 * 1024)
        )
    }
}

impl Default for PluginResourceQuota {
    fn default() -> Self {
        Self {
            memory_bytes: DEFAULT_PLUGIN_MEMORY_BYTES,
            instances: DEFAULT_PLUGIN_INSTANCES,
            output_bytes: DEFAULT_PLUGIN_OUTPUT_BYTES,
        }
    }
}

/// 按插件分配的资源额度表。
pub struct ResourceQuotaRegistry {
    default_quota: PluginResourceQuota,
    overrides: RwLock<BTreeMap<String, PluginResourceQuota>>,
}

impl ResourceQuotaRegistry {
    pub fn new() -> Self {
        Self {
            default_quota: PluginResourceQuota::default(),
            overrides: RwLock::new(BTreeMap::new()),
        }
    }

    pub fn with_default(quota: PluginResourceQuota) -> Self {
        Self {
            default_quota: quota,
            overrides: RwLock::new(BTreeMap::new()),
        }
    }

    pub fn default_quota(&self) -> PluginResourceQuota {
        self.default_quota
    }

    /// 为指定插件设置额度。
    pub fn set(&self, plugin_id: &PluginId, quota: PluginResourceQuota) -> Result<()> {
        quota.validate()?;

        let mut overrides = self
            .overrides
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        overrides.insert(plugin_id.as_str().to_string(), quota);

        Ok(())
    }

    /// 移除插件额度，回落到默认值。
    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        let mut overrides = self
            .overrides
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        overrides.remove(plugin_id.as_str()).is_some()
    }

    /// 取插件实际生效的额度。
    pub fn quota_for(&self, plugin_id: &PluginId) -> PluginResourceQuota {
        self.overrides
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id.as_str())
            .copied()
            .unwrap_or(self.default_quota)
    }

    /// 校验插件输出是否在额度内。
    pub fn check_output(&self, plugin_id: &PluginId, length: usize) -> Result<()> {
        self.quota_for(plugin_id).check_output(length)
    }

    /// 校验插件声明的内存需求是否在额度内。
    pub fn check_memory(&self, plugin_id: &PluginId, requested: usize) -> Result<()> {
        let quota = self.quota_for(plugin_id);

        if requested <= quota.memory_bytes() {
            return Ok(());
        }

        Err(HotEngineError::Configuration(format!(
            "plugin '{}' requests {} bytes of memory but quota is {} bytes",
            plugin_id,
            requested,
            quota.memory_bytes()
        )))
    }

    pub fn tracked_plugins(&self) -> usize {
        self.overrides
            .read()
            .map(|overrides| overrides.len())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        let mut overrides = self
            .overrides
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        overrides.clear();
    }

    pub fn to_text(&self) -> String {
        let overrides = self
            .overrides
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut out = String::new();

        out.push_str(&format!("default: {}\n", self.default_quota.to_text()));

        for (plugin_id, quota) in overrides.iter() {
            out.push_str(&format!("{plugin_id}: {}\n", quota.to_text()));
        }

        out
    }
}

impl Default for ResourceQuotaRegistry {
    fn default() -> Self {
        Self::new()
    }
}
