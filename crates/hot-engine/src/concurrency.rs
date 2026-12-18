//! 插件级并发度上限。
//!
//! Worker 是单线程串行的，命令队列容量固定；队列满时 `send().await` 会阻塞，
//! 高并发下调用方全部堆积在发送端。本模块在进入队列之前就限制在途调用数，
//! 超出上限立即失败，让调用方快速拿到明确错误而不是无限等待。

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use hot_engine_api::{HotEngineError, PluginId, Result};

/// 默认单插件并发上限。
pub const DEFAULT_MAX_CONCURRENCY: usize = 16;

/// 并发许可：持有期间占用一个并发名额，释放时自动归还。
pub struct ConcurrencyPermit {
    plugin_id: PluginId,
    registry: Arc<ConcurrencyRegistry>,
}

impl ConcurrencyPermit {
    pub fn plugin_id(&self) -> &PluginId {
        &self.plugin_id
    }
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        self.registry.release(&self.plugin_id);
    }
}

struct Slot {
    limit: usize,
    in_flight: usize,
}

/// 每个插件独立的并发名额表。
pub struct ConcurrencyRegistry {
    default_limit: usize,
    slots: RwLock<HashMap<PluginId, Slot>>,
}

impl ConcurrencyRegistry {
    /// 以默认上限创建。
    pub fn new() -> Self {
        Self::with_default_limit(DEFAULT_MAX_CONCURRENCY)
    }

    /// 以自定义默认上限创建。
    pub fn with_default_limit(default_limit: usize) -> Self {
        Self {
            default_limit: default_limit.max(1),
            slots: RwLock::new(HashMap::new()),
        }
    }

    pub fn default_limit(&self) -> usize {
        self.default_limit
    }

    /// 设置插件级并发上限。
    pub fn set_limit(&self, plugin_id: &PluginId, limit: usize) -> Result<()> {
        if limit == 0 {
            return Err(HotEngineError::Configuration(
                "plugin concurrency limit must be greater than zero".to_string(),
            ));
        }

        let mut slots = self
            .slots
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let slot = slots.entry(plugin_id.clone()).or_insert(Slot {
            limit: self.default_limit,
            in_flight: 0,
        });

        slot.limit = limit;

        Ok(())
    }

    /// 移除插件级上限，返回此前是否存在。
    pub fn clear_limit(&self, plugin_id: &PluginId) -> bool {
        let mut slots = self
            .slots
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        slots.remove(plugin_id).is_some()
    }

    /// 插件当前生效的并发上限。
    pub fn limit(&self, plugin_id: &PluginId) -> usize {
        self.slots
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .map(|slot| slot.limit)
            .unwrap_or(self.default_limit)
    }

    /// 插件当前在途调用数。
    pub fn in_flight(&self, plugin_id: &PluginId) -> usize {
        self.slots
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .map(|slot| slot.in_flight)
            .unwrap_or(0)
    }

    /// 尝试占用一个并发名额；已满时立即返回错误。
    pub fn try_acquire(self: &Arc<Self>, plugin_id: &PluginId) -> Result<ConcurrencyPermit> {
        let mut slots = self
            .slots
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let default_limit = self.default_limit;

        let slot = slots.entry(plugin_id.clone()).or_insert(Slot {
            limit: default_limit,
            in_flight: 0,
        });

        if slot.in_flight >= slot.limit {
            return Err(HotEngineError::Configuration(format!(
                "plugin '{}' reached its concurrency limit of {} in-flight calls",
                plugin_id, slot.limit
            )));
        }

        slot.in_flight += 1;

        Ok(ConcurrencyPermit {
            plugin_id: plugin_id.clone(),
            registry: Arc::clone(self),
        })
    }

    fn release(&self, plugin_id: &PluginId) {
        let mut slots = self
            .slots
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(slot) = slots.get_mut(plugin_id) {
            slot.in_flight = slot.in_flight.saturating_sub(1);
        }
    }

    /// 已登记上限的插件数量。
    pub fn tracked_plugins(&self) -> usize {
        self.slots
            .read()
            .map(|slots| slots.len())
            .unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        let slots = self
            .slots
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut lines = vec![format!("default concurrency limit: {}", self.default_limit)];

        let mut plugin_ids: Vec<&PluginId> = slots.keys().collect();
        plugin_ids.sort_by(|left, right| left.as_str().cmp(right.as_str()));

        for plugin_id in plugin_ids {
            if let Some(slot) = slots.get(plugin_id) {
                lines.push(format!(
                    "{}: limit = {}, in flight = {}",
                    plugin_id, slot.limit, slot.in_flight
                ));
            }
        }

        lines.join("\n")
    }
}

impl Default for ConcurrencyRegistry {
    fn default() -> Self {
        Self::new()
    }
}
