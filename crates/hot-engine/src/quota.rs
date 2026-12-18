//! Per-plugin call and failure quotas with exhaustion detection and snapshots.

use std::collections::HashMap;
use std::sync::RwLock;

use hot_engine_api::{HotEngineError, PluginId, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginQuota {
    max_calls: u64,
    max_failures: u64,
}

impl PluginQuota {
    pub fn new(max_calls: u64, max_failures: u64) -> Result<Self> {
        if max_calls == 0 && max_failures == 0 {
            return Err(HotEngineError::Configuration(
                "quota requires max_calls or max_failures greater than zero".to_string(),
            ));
        }

        if max_calls > 0 && max_failures > max_calls {
            return Err(HotEngineError::Configuration(
                "quota max_failures must not exceed max_calls".to_string(),
            ));
        }

        Ok(Self {
            max_calls,
            max_failures,
        })
    }

    pub fn unlimited() -> Self {
        Self {
            max_calls: 0,
            max_failures: 0,
        }
    }

    pub fn max_calls(&self) -> u64 {
        self.max_calls
    }

    pub fn max_failures(&self) -> u64 {
        self.max_failures
    }

    pub fn is_unlimited(&self) -> bool {
        self.max_calls == 0 && self.max_failures == 0
    }

    pub fn validate(&self) -> Result<()> {
        if self.is_unlimited() {
            return Ok(());
        }

        Self::new(self.max_calls, self.max_failures).map(|_| ())
    }
}

impl Default for PluginQuota {
    fn default() -> Self {
        Self::unlimited()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QuotaUsage {
    pub calls: u64,
    pub failures: u64,
}

impl QuotaUsage {
    pub fn remaining_calls(&self, quota: &PluginQuota) -> Option<u64> {
        if quota.max_calls() == 0 {
            None
        } else {
            Some(quota.max_calls().saturating_sub(self.calls))
        }
    }

    pub fn remaining_failures(&self, quota: &PluginQuota) -> Option<u64> {
        if quota.max_failures() == 0 {
            None
        } else {
            Some(quota.max_failures().saturating_sub(self.failures))
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuotaSnapshot {
    pub plugin_id: String,
    pub usage: QuotaUsage,
    pub exhausted: bool,
}

pub struct QuotaTracker {
    quota: RwLock<PluginQuota>,
    usage: RwLock<HashMap<PluginId, QuotaUsage>>,
}

impl QuotaTracker {
    pub fn new(quota: PluginQuota) -> Self {
        Self {
            quota: RwLock::new(quota),
            usage: RwLock::new(HashMap::new()),
        }
    }

    pub fn quota(&self) -> PluginQuota {
        match self.quota.read() {
            Ok(guard) => *guard,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    pub fn configure(&self, quota: PluginQuota) -> Result<()> {
        quota.validate()?;

        if let Ok(mut guard) = self.quota.write() {
            *guard = quota;
        }

        Ok(())
    }

    pub fn check(&self, plugin_id: &PluginId) -> Result<()> {
        let quota = self.quota();

        if quota.is_unlimited() {
            return Ok(());
        }

        let usage = self.usage(plugin_id);

        if quota.max_calls() > 0 && usage.calls >= quota.max_calls() {
            return Err(HotEngineError::Internal(format!(
                "call quota exhausted for plugin '{plugin_id}' ({}/{})",
                usage.calls,
                quota.max_calls()
            )));
        }

        if quota.max_failures() > 0 && usage.failures >= quota.max_failures() {
            return Err(HotEngineError::Internal(format!(
                "failure quota exhausted for plugin '{plugin_id}' ({}/{})",
                usage.failures,
                quota.max_failures()
            )));
        }

        Ok(())
    }

    pub fn record_call(&self, plugin_id: &PluginId) {
        self.update(plugin_id, |usage| {
            usage.calls = usage.calls.saturating_add(1);
        });
    }

    pub fn record_failure(&self, plugin_id: &PluginId) {
        self.update(plugin_id, |usage| {
            usage.failures = usage.failures.saturating_add(1);
        });
    }

    pub fn usage(&self, plugin_id: &PluginId) -> QuotaUsage {
        self.usage
            .read()
            .ok()
            .and_then(|guard| guard.get(plugin_id).copied())
            .unwrap_or_default()
    }

    pub fn is_exhausted(&self, plugin_id: &PluginId) -> bool {
        self.check(plugin_id).is_err()
    }

    pub fn snapshots(&self) -> Vec<QuotaSnapshot> {
        let quota = self.quota();

        let entries: Vec<(String, QuotaUsage)> = match self.usage.read() {
            Ok(guard) => guard
                .iter()
                .map(|(plugin_id, usage)| (plugin_id.as_str().to_string(), *usage))
                .collect(),
            Err(_) => Vec::new(),
        };

        let mut snapshots: Vec<QuotaSnapshot> = entries
            .into_iter()
            .map(|(plugin_id, usage)| {
                let exhausted = (quota.max_calls() > 0 && usage.calls >= quota.max_calls())
                    || (quota.max_failures() > 0 && usage.failures >= quota.max_failures());

                QuotaSnapshot {
                    plugin_id,
                    usage,
                    exhausted,
                }
            })
            .collect();

        snapshots.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));
        snapshots
    }

    pub fn reset(&self, plugin_id: &PluginId) {
        if let Ok(mut guard) = self.usage.write() {
            guard.remove(plugin_id);
        }
    }

    pub fn reset_all(&self) {
        if let Ok(mut guard) = self.usage.write() {
            guard.clear();
        }
    }

    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        match self.usage.write() {
            Ok(mut guard) => guard.remove(plugin_id).is_some(),
            Err(poisoned) => poisoned.into_inner().remove(plugin_id).is_some(),
        }
    }

    fn update(&self, plugin_id: &PluginId, apply: impl FnOnce(&mut QuotaUsage)) {
        let mut guard = match self.usage.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        let usage = guard.entry(plugin_id.clone()).or_default();
        apply(usage);
    }
}

impl Default for QuotaTracker {
    fn default() -> Self {
        Self::new(PluginQuota::unlimited())
    }
}
