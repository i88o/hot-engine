//! Sliding-window call and failure accounting per plugin, used to observe burst
//! rates without cumulative counters.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use hot_engine_api::{HotEngineError, PluginId, Result};

pub const DEFAULT_WINDOW_SECONDS: u64 = 60;
pub const DEFAULT_MAX_SAMPLES: usize = 8192;

#[derive(Debug)]
struct WindowState {
    samples: VecDeque<Instant>,
    capacity: usize,
}

#[derive(Debug)]
pub struct SlidingWindow {
    window: Duration,
    state: Mutex<WindowState>,
}

impl SlidingWindow {
    pub fn new(window: Duration) -> Result<Self> {
        if window.is_zero() {
            return Err(HotEngineError::Configuration(
                "sliding window duration must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            window,
            state: Mutex::new(WindowState {
                samples: VecDeque::new(),
                capacity: DEFAULT_MAX_SAMPLES,
            }),
        })
    }

    pub fn with_capacity(window: Duration, capacity: usize) -> Result<Self> {
        if capacity == 0 {
            return Err(HotEngineError::Configuration(
                "sliding window capacity must be greater than zero".to_string(),
            ));
        }

        let sliding = Self::new(window)?;

        if let Ok(mut state) = sliding.state.lock() {
            state.capacity = capacity;
        }

        Ok(sliding)
    }

    pub fn window(&self) -> Duration {
        self.window
    }

    pub fn record(&self) {
        let now = Instant::now();

        if let Ok(mut state) = self.state.lock() {
            state.samples.push_back(now);

            while state.samples.len() > state.capacity {
                state.samples.pop_front();
            }
        }
    }

    pub fn prune(&self) {
        let now = Instant::now();
        let window = self.window;

        if let Ok(mut state) = self.state.lock() {
            while let Some(front) = state.samples.front() {
                if now.duration_since(*front) > window {
                    state.samples.pop_front();
                } else {
                    break;
                }
            }
        }
    }

    pub fn count(&self) -> usize {
        self.prune();

        match self.state.lock() {
            Ok(state) => state.samples.len(),
            Err(_) => 0,
        }
    }

    pub fn rate_per_second(&self) -> f64 {
        let count = self.count() as f64;

        count / self.window.as_secs_f64()
    }

    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    pub fn clear(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.samples.clear();
        }
    }
}

#[derive(Debug)]
pub struct WindowedCounter {
    calls: SlidingWindow,
    failures: SlidingWindow,
}

impl WindowedCounter {
    pub fn new(window: Duration) -> Result<Self> {
        Ok(Self {
            calls: SlidingWindow::new(window)?,
            failures: SlidingWindow::new(window)?,
        })
    }

    pub fn window(&self) -> Duration {
        self.calls.window()
    }

    pub fn record_success(&self) {
        self.calls.record();
    }

    pub fn record_failure(&self) {
        self.calls.record();
        self.failures.record();
    }

    pub fn call_count(&self) -> usize {
        self.calls.count()
    }

    pub fn failure_count(&self) -> usize {
        self.failures.count()
    }

    pub fn failure_rate(&self) -> f64 {
        let calls = self.call_count();

        if calls == 0 {
            return 0.0;
        }

        self.failure_count() as f64 / calls as f64
    }

    pub fn calls_per_second(&self) -> f64 {
        self.calls.rate_per_second()
    }

    pub fn clear(&self) {
        self.calls.clear();
        self.failures.clear();
    }
}

#[derive(Debug, Clone)]
pub struct WindowSnapshot {
    pub plugin_id: String,
    pub window_seconds: u64,
    pub calls: usize,
    pub failures: usize,
    pub failure_rate: f64,
    pub calls_per_second: f64,
}

impl WindowSnapshot {
    pub fn is_idle(&self) -> bool {
        self.calls == 0
    }

    pub fn is_burst(&self, max_per_second: f64) -> bool {
        self.calls_per_second > max_per_second
    }
}

#[derive(Debug)]
pub struct PluginWindows {
    window: Duration,
    counters: RwLock<HashMap<PluginId, Arc<WindowedCounter>>>,
}

impl PluginWindows {
    pub fn new(window: Duration) -> Result<Self> {
        if window.is_zero() {
            return Err(HotEngineError::Configuration(
                "plugin window duration must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            window,
            counters: RwLock::new(HashMap::new()),
        })
    }

    pub fn with_default_window() -> Result<Self> {
        Self::new(Duration::from_secs(DEFAULT_WINDOW_SECONDS))
    }

    pub fn window(&self) -> Duration {
        self.window
    }

    fn counter_for(&self, plugin_id: &PluginId) -> Result<Arc<WindowedCounter>> {
        if let Ok(guard) = self.counters.read() {
            if let Some(counter) = guard.get(plugin_id) {
                return Ok(Arc::clone(counter));
            }
        }

        let mut guard = self
            .counters
            .write()
            .map_err(|_| HotEngineError::Internal("plugin windows lock poisoned".to_string()))?;

        if let Some(counter) = guard.get(plugin_id) {
            return Ok(Arc::clone(counter));
        }

        let counter = Arc::new(WindowedCounter::new(self.window)?);

        guard.insert(plugin_id.clone(), Arc::clone(&counter));

        Ok(counter)
    }

    pub fn record_success(&self, plugin_id: &PluginId) -> Result<()> {
        self.counter_for(plugin_id)?.record_success();

        Ok(())
    }

    pub fn record_failure(&self, plugin_id: &PluginId) -> Result<()> {
        self.counter_for(plugin_id)?.record_failure();

        Ok(())
    }

    pub fn snapshot(&self, plugin_id: &PluginId) -> Option<WindowSnapshot> {
        let guard = self.counters.read().ok()?;
        let counter = guard.get(plugin_id)?;

        Some(WindowSnapshot {
            plugin_id: plugin_id.as_str().to_string(),
            window_seconds: counter.window().as_secs(),
            calls: counter.call_count(),
            failures: counter.failure_count(),
            failure_rate: counter.failure_rate(),
            calls_per_second: counter.calls_per_second(),
        })
    }

    pub fn snapshots(&self) -> Vec<WindowSnapshot> {
        let entries: Vec<(PluginId, Arc<WindowedCounter>)> = match self.counters.read() {
            Ok(guard) => guard
                .iter()
                .map(|(plugin_id, counter)| (plugin_id.clone(), Arc::clone(counter)))
                .collect(),
            Err(_) => Vec::new(),
        };

        let mut snapshots: Vec<WindowSnapshot> = entries
            .into_iter()
            .map(|(plugin_id, counter)| WindowSnapshot {
                plugin_id: plugin_id.as_str().to_string(),
                window_seconds: counter.window().as_secs(),
                calls: counter.call_count(),
                failures: counter.failure_count(),
                failure_rate: counter.failure_rate(),
                calls_per_second: counter.calls_per_second(),
            })
            .collect();

        snapshots.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));

        snapshots
    }

    pub fn reset(&self, plugin_id: &PluginId) -> bool {
        match self.counters.read() {
            Ok(guard) => match guard.get(plugin_id) {
                Some(counter) => {
                    counter.clear();
                    true
                }
                None => false,
            },
            Err(_) => false,
        }
    }

    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        match self.counters.write() {
            Ok(mut guard) => guard.remove(plugin_id).is_some(),
            Err(_) => false,
        }
    }

    pub fn tracked(&self) -> usize {
        match self.counters.read() {
            Ok(guard) => guard.len(),
            Err(_) => 0,
        }
    }
}
