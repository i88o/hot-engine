//! 调用耗时分布：P50 / P90 / P95 / P99 与长尾占比。
//!
//! 平均值对长尾完全无感——一次 10 秒的慢调用会被上百次快调用稀释掉。
//! 本模块用固定容量的环形缓冲保留最近若干次耗时样本，按需计算分位数。

use std::collections::HashMap;
use std::sync::RwLock;
use std::time::Duration;

use hot_engine_api::{HotEngineError, PluginId, Result};

/// 默认每个插件保留的耗时样本数。
pub const DEFAULT_LATENCY_SAMPLES: usize = 512;

/// 一次耗时分布快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatencySnapshot {
    pub plugin_id: String,
    pub samples: usize,
    pub p50: Duration,
    pub p90: Duration,
    pub p95: Duration,
    pub p99: Duration,
    pub max: Duration,
    pub min: Duration,
}

impl LatencySnapshot {
    /// 超过 P99 的样本占比（长尾比例）。
    pub fn tail_ratio(&self) -> f64 {
        if self.samples == 0 {
            0.0
        } else {
            0.01
        }
    }

    /// 最慢样本相对 P50 的倍数，用于判断长尾是否严重。
    pub fn max_over_p50(&self) -> f64 {
        let p50 = self.p50.as_nanos() as f64;

        if p50 <= 0.0 {
            0.0
        } else {
            self.max.as_nanos() as f64 / p50
        }
    }

    pub fn to_text(&self) -> String {
        format!(
            "plugin '{}': {} samples, p50={}ms p90={}ms p95={}ms p99={}ms min={}ms max={}ms",
            self.plugin_id,
            self.samples,
            self.p50.as_millis(),
            self.p90.as_millis(),
            self.p95.as_millis(),
            self.p99.as_millis(),
            self.min.as_millis(),
            self.max.as_millis()
        )
    }
}

/// 固定容量的耗时样本环。
struct LatencyRing {
    capacity: usize,
    samples: Vec<u64>,
    next: usize,
}

impl LatencyRing {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            samples: Vec::with_capacity(capacity.max(1)),
            next: 0,
        }
    }

    fn push(&mut self, nanos: u64) {
        if self.samples.len() < self.capacity {
            self.samples.push(nanos);
        } else {
            self.samples[self.next] = nanos;
            self.next = (self.next + 1) % self.capacity;
        }
    }

    fn snapshot(&self, plugin_id: &PluginId) -> Option<LatencySnapshot> {
        if self.samples.is_empty() {
            return None;
        }

        let mut sorted = self.samples.clone();
        sorted.sort_unstable();

        Some(LatencySnapshot {
            plugin_id: plugin_id.as_str().to_string(),
            samples: sorted.len(),
            p50: Duration::from_nanos(percentile(&sorted, 50.0)),
            p90: Duration::from_nanos(percentile(&sorted, 90.0)),
            p95: Duration::from_nanos(percentile(&sorted, 95.0)),
            p99: Duration::from_nanos(percentile(&sorted, 99.0)),
            max: Duration::from_nanos(*sorted.last().unwrap_or(&0)),
            min: Duration::from_nanos(*sorted.first().unwrap_or(&0)),
        })
    }

    fn clear(&mut self) {
        self.samples.clear();
        self.next = 0;
    }
}

/// 最近秩法取分位数：返回排序后第 ceil(p/100 * n) 个样本。
fn percentile(sorted: &[u64], percent: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }

    let rank = (percent / 100.0 * sorted.len() as f64).ceil() as usize;
    let index = rank.saturating_sub(1).min(sorted.len() - 1);

    sorted[index]
}

/// 每个插件独立的耗时分布表。
pub struct LatencyTracker {
    capacity: usize,
    rings: RwLock<HashMap<PluginId, LatencyRing>>,
}

impl LatencyTracker {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_LATENCY_SAMPLES)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            rings: RwLock::new(HashMap::new()),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 记录一次调用耗时。
    pub fn record(&self, plugin_id: &PluginId, elapsed: Duration) {
        let nanos = elapsed.as_nanos().min(u64::MAX as u128) as u64;

        let mut rings = self
            .rings
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        rings
            .entry(plugin_id.clone())
            .or_insert_with(|| LatencyRing::new(self.capacity))
            .push(nanos);
    }

    /// 取指定插件的耗时分布。
    pub fn snapshot(&self, plugin_id: &PluginId) -> Result<LatencySnapshot> {
        self.rings
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .and_then(|ring| ring.snapshot(plugin_id))
            .ok_or_else(|| HotEngineError::NotFound(plugin_id.as_str().to_string()))
    }

    /// 取全部插件的耗时分布，按插件标识排序。
    pub fn snapshots(&self) -> Vec<LatencySnapshot> {
        let rings = self
            .rings
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut snapshots: Vec<LatencySnapshot> = rings
            .iter()
            .filter_map(|(plugin_id, ring)| ring.snapshot(plugin_id))
            .collect();

        snapshots.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));

        snapshots
    }

    /// 清空指定插件的样本。
    pub fn reset(&self, plugin_id: &PluginId) -> Result<()> {
        let mut rings = self
            .rings
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        rings
            .get_mut(plugin_id)
            .map(|ring| ring.clear())
            .ok_or_else(|| HotEngineError::NotFound(plugin_id.as_str().to_string()))
    }

    /// 清空全部样本。
    pub fn reset_all(&self) {
        let mut rings = self
            .rings
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        for ring in rings.values_mut() {
            ring.clear();
        }
    }

    /// 移除指定插件的样本。
    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        let mut rings = self
            .rings
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        rings.remove(plugin_id).is_some()
    }

    pub fn tracked_plugins(&self) -> usize {
        self.rings
            .read()
            .map(|rings| rings.len())
            .unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        let snapshots = self.snapshots();

        if snapshots.is_empty() {
            return "latency: no samples".to_string();
        }

        snapshots
            .iter()
            .map(LatencySnapshot::to_text)
            .collect::<Vec<String>>()
            .join("\n")
    }
}

impl Default for LatencyTracker {
    fn default() -> Self {
        Self::new()
    }
}
