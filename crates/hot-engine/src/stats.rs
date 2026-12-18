//! Per-plugin call statistics: success and failure counters, accumulated duration,
//! last error and derived failure rate / average duration.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use hot_engine_api::{HotEngineError, PluginId, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallStatsSnapshot {
    pub plugin_id: String,
    pub total_calls: u64,
    pub successful_calls: u64,
    pub failed_calls: u64,
    pub total_duration: Duration,
    pub total_fuel: u64,
    pub measured_calls: u64,
    pub last_call_at: Option<SystemTime>,
    pub last_error: Option<String>,
}

impl CallStatsSnapshot {
    pub fn failure_rate(&self) -> f64 {
        if self.total_calls == 0 {
            0.0
        } else {
            self.failed_calls as f64 / self.total_calls as f64
        }
    }

    pub fn average_duration(&self) -> Option<Duration> {
        if self.total_calls == 0 {
            None
        } else {
            Some(Duration::from_nanos(
                self.total_duration.as_nanos() as u64 / self.total_calls,
            ))
        }
    }

    /// 已回传 fuel 的调用平均指令消耗。
    pub fn average_fuel(&self) -> Option<u64> {
        if self.measured_calls == 0 {
            None
        } else {
            Some(self.total_fuel / self.measured_calls)
        }
    }

    pub fn is_healthy(&self, max_failure_rate: f64) -> bool {
        self.failure_rate() <= max_failure_rate
    }
}

#[derive(Default)]
struct CallStats {
    total: AtomicU64,
    successes: AtomicU64,
    failures: AtomicU64,
    total_nanos: AtomicU64,
    total_fuel: AtomicU64,
    measured_calls: AtomicU64,
    last_call_at: Mutex<Option<SystemTime>>,
    last_error: Mutex<Option<String>>,
}

impl CallStats {
    fn observe(&self, elapsed: Duration, error: Option<String>) {
        self.observe_measured(elapsed, error, None);
    }

    fn observe_measured(&self, elapsed: Duration, error: Option<String>, fuel: Option<u64>) {
        self.total.fetch_add(1, Ordering::Relaxed);
        self.total_nanos
            .fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);

        if let Some(fuel) = fuel {
            self.total_fuel.fetch_add(fuel, Ordering::Relaxed);
            self.measured_calls.fetch_add(1, Ordering::Relaxed);
        }

        match &error {
            Some(_) => {
                self.failures.fetch_add(1, Ordering::Relaxed);
            }
            None => {
                self.successes.fetch_add(1, Ordering::Relaxed);
            }
        }

        if let Ok(mut slot) = self.last_call_at.lock() {
            *slot = Some(SystemTime::now());
        }

        if let Ok(mut slot) = self.last_error.lock() {
            if error.is_some() {
                *slot = error;
            }
        }
    }

    fn snapshot(&self, plugin_id: &PluginId) -> CallStatsSnapshot {
        CallStatsSnapshot {
            plugin_id: plugin_id.as_str().to_string(),
            total_calls: self.total.load(Ordering::Relaxed),
            successful_calls: self.successes.load(Ordering::Relaxed),
            failed_calls: self.failures.load(Ordering::Relaxed),
            total_duration: Duration::from_nanos(self.total_nanos.load(Ordering::Relaxed)),
            total_fuel: self.total_fuel.load(Ordering::Relaxed),
            measured_calls: self.measured_calls.load(Ordering::Relaxed),
            last_call_at: self.last_call_at.lock().ok().and_then(|slot| *slot),
            last_error: self.last_error.lock().ok().and_then(|slot| slot.clone()),
        }
    }

    fn reset(&self) {
        self.total.store(0, Ordering::Relaxed);
        self.successes.store(0, Ordering::Relaxed);
        self.failures.store(0, Ordering::Relaxed);
        self.total_nanos.store(0, Ordering::Relaxed);
        self.total_fuel.store(0, Ordering::Relaxed);
        self.measured_calls.store(0, Ordering::Relaxed);

        if let Ok(mut slot) = self.last_call_at.lock() {
            *slot = None;
        }

        if let Ok(mut slot) = self.last_error.lock() {
            *slot = None;
        }
    }
}

pub struct EngineStats {
    plugins: RwLock<HashMap<PluginId, Arc<CallStats>>>,
}

impl EngineStats {
    pub fn new() -> Self {
        Self {
            plugins: RwLock::new(HashMap::new()),
        }
    }

    pub fn record_success(&self, plugin_id: &PluginId, elapsed: Duration) {
        self.entry(plugin_id).observe(elapsed, None);
    }

    pub fn record_failure(
        &self,
        plugin_id: &PluginId,
        elapsed: Duration,
        error: impl Into<String>,
    ) {
        self.entry(plugin_id).observe(elapsed, Some(error.into()));
    }

    /// 记录一次成功调用，并累计其 fuel 消耗。
    pub fn record_success_measured(&self, plugin_id: &PluginId, elapsed: Duration, fuel: u64) {
        self.entry(plugin_id)
            .observe_measured(elapsed, None, Some(fuel));
    }

    /// 记录一次失败调用，并累计其 fuel 消耗。
    pub fn record_failure_measured(
        &self,
        plugin_id: &PluginId,
        elapsed: Duration,
        error: impl Into<String>,
        fuel: u64,
    ) {
        self.entry(plugin_id)
            .observe_measured(elapsed, Some(error.into()), Some(fuel));
    }

    pub fn snapshot(&self, plugin_id: &PluginId) -> Result<CallStatsSnapshot> {
        self.plugins
            .read()
            .ok()
            .and_then(|guard| guard.get(plugin_id).cloned())
            .map(|stats| stats.snapshot(plugin_id))
            .ok_or_else(|| HotEngineError::NotFound(plugin_id.as_str().to_string()))
    }

    pub fn snapshots(&self) -> Vec<CallStatsSnapshot> {
        let entries: Vec<(PluginId, Arc<CallStats>)> = match self.plugins.read() {
            Ok(guard) => guard
                .iter()
                .map(|(plugin_id, stats)| (plugin_id.clone(), Arc::clone(stats)))
                .collect(),
            Err(_) => Vec::new(),
        };

        let mut snapshots: Vec<CallStatsSnapshot> = entries
            .into_iter()
            .map(|(plugin_id, stats)| stats.snapshot(&plugin_id))
            .collect();

        snapshots.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));
        snapshots
    }

    pub fn reset(&self, plugin_id: &PluginId) -> Result<()> {
        self.plugins
            .read()
            .ok()
            .and_then(|guard| guard.get(plugin_id).cloned())
            .map(|stats| stats.reset())
            .ok_or_else(|| HotEngineError::NotFound(plugin_id.as_str().to_string()))
    }

    pub fn reset_all(&self) {
        if let Ok(guard) = self.plugins.read() {
            for stats in guard.values() {
                stats.reset();
            }
        }
    }

    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        match self.plugins.write() {
            Ok(mut guard) => guard.remove(plugin_id).is_some(),
            Err(poisoned) => poisoned.into_inner().remove(plugin_id).is_some(),
        }
    }

    pub fn tracked_plugins(&self) -> usize {
        self.plugins
            .read()
            .map(|guard| guard.len())
            .unwrap_or_default()
    }

    fn entry(&self, plugin_id: &PluginId) -> Arc<CallStats> {
        if let Some(existing) = self
            .plugins
            .read()
            .ok()
            .and_then(|guard| guard.get(plugin_id).cloned())
        {
            return existing;
        }

        let mut guard = match self.plugins.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        Arc::clone(
            guard
                .entry(plugin_id.clone())
                .or_insert_with(|| Arc::new(CallStats::default())),
        )
    }
}

impl Default for EngineStats {
    fn default() -> Self {
        Self::new()
    }
}
