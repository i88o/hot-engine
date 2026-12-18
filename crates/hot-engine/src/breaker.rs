//! Per-plugin circuit breaker implementing a Closed / Open / HalfOpen state machine
//! with configurable failure and success thresholds.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use hot_engine_api::{HotEngineError, PluginId, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakerState {
    Closed,
    Open,
    HalfOpen,
}

impl BreakerState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open => "open",
            Self::HalfOpen => "half_open",
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self, Self::Open)
    }
}

#[derive(Debug, Clone)]
pub struct BreakerConfig {
    pub enabled: bool,
    pub failure_threshold: u32,
    pub success_threshold: u32,
    pub open_duration: Duration,
}

impl BreakerConfig {
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.failure_threshold == 0 {
            return Err(HotEngineError::Configuration(
                "breaker failure_threshold must be greater than zero".to_string(),
            ));
        }

        if self.success_threshold == 0 {
            return Err(HotEngineError::Configuration(
                "breaker success_threshold must be greater than zero".to_string(),
            ));
        }

        if self.open_duration.is_zero() {
            return Err(HotEngineError::Configuration(
                "breaker open_duration must be greater than zero".to_string(),
            ));
        }

        Ok(())
    }
}

impl Default for BreakerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            failure_threshold: 5,
            success_threshold: 2,
            open_duration: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakerSnapshot {
    pub plugin_id: String,
    pub state: BreakerState,
    pub consecutive_failures: u32,
    pub consecutive_successes: u32,
    pub trips: u64,
    pub rejects: u64,
    pub opened_at: Option<Instant>,
}

struct BreakerInner {
    state: BreakerState,
    consecutive_failures: u32,
    consecutive_successes: u32,
    opened_at: Option<Instant>,
    trips: u64,
    rejects: u64,
}

pub struct CircuitBreaker {
    config: BreakerConfig,
    inner: Mutex<BreakerInner>,
}

impl CircuitBreaker {
    pub fn new(config: BreakerConfig) -> Self {
        Self {
            config,
            inner: Mutex::new(BreakerInner {
                state: BreakerState::Closed,
                consecutive_failures: 0,
                consecutive_successes: 0,
                opened_at: None,
                trips: 0,
                rejects: 0,
            }),
        }
    }

    pub fn config(&self) -> &BreakerConfig {
        &self.config
    }

    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    pub fn state(&self) -> BreakerState {
        let mut inner = self.lock();

        self.refresh(&mut inner);

        inner.state
    }

    pub fn allow(&self, plugin_id: &PluginId) -> Result<()> {
        if !self.config.enabled {
            return Ok(());
        }

        let mut inner = self.lock();
        self.refresh(&mut inner);

        if inner.state.is_open() {
            inner.rejects = inner.rejects.saturating_add(1);

            return Err(HotEngineError::Internal(format!(
                "circuit breaker open for plugin '{}'",
                plugin_id
            )));
        }

        Ok(())
    }

    pub fn record_success(&self) {
        if !self.config.enabled {
            return;
        }

        let mut inner = self.lock();
        self.refresh(&mut inner);

        inner.consecutive_failures = 0;

        match inner.state {
            BreakerState::HalfOpen => {
                inner.consecutive_successes = inner.consecutive_successes.saturating_add(1);

                if inner.consecutive_successes >= self.config.success_threshold {
                    inner.state = BreakerState::Closed;
                    inner.consecutive_successes = 0;
                    inner.opened_at = None;
                }
            }
            _ => {
                inner.consecutive_successes = 0;
            }
        }
    }

    pub fn record_failure(&self) {
        if !self.config.enabled {
            return;
        }

        let mut inner = self.lock();

        if inner.state == BreakerState::HalfOpen {
            inner.state = BreakerState::Open;
            inner.opened_at = Some(Instant::now());
            inner.trips = inner.trips.saturating_add(1);
            inner.consecutive_successes = 0;
            inner.consecutive_failures = 0;

            return;
        }

        inner.consecutive_failures = inner.consecutive_failures.saturating_add(1);
        inner.consecutive_successes = 0;

        if inner.consecutive_failures >= self.config.failure_threshold {
            inner.state = BreakerState::Open;
            inner.opened_at = Some(Instant::now());
            inner.trips = inner.trips.saturating_add(1);
            inner.consecutive_failures = 0;
        }
    }

    pub fn reset(&self) {
        let mut inner = self.lock();

        inner.state = BreakerState::Closed;
        inner.consecutive_failures = 0;
        inner.consecutive_successes = 0;
        inner.opened_at = None;
    }

    pub fn trips(&self) -> u64 {
        self.lock().trips
    }

    pub fn rejects(&self) -> u64 {
        self.lock().rejects
    }

    pub fn snapshot(&self, plugin_id: &PluginId) -> BreakerSnapshot {
        let mut inner = self.lock();
        self.refresh(&mut inner);

        BreakerSnapshot {
            plugin_id: plugin_id.as_str().to_string(),
            state: inner.state,
            consecutive_failures: inner.consecutive_failures,
            consecutive_successes: inner.consecutive_successes,
            trips: inner.trips,
            rejects: inner.rejects,
            opened_at: inner.opened_at,
        }
    }

    fn refresh(&self, inner: &mut BreakerInner) {
        if inner.state != BreakerState::Open {
            return;
        }

        if let Some(opened_at) = inner.opened_at {
            if opened_at.elapsed() >= self.config.open_duration {
                inner.state = BreakerState::HalfOpen;
                inner.consecutive_successes = 0;
                inner.consecutive_failures = 0;
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BreakerInner> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

pub struct PluginBreakers {
    config: RwLock<BreakerConfig>,
    breakers: RwLock<HashMap<PluginId, Arc<CircuitBreaker>>>,
}

impl PluginBreakers {
    pub fn new(config: BreakerConfig) -> Self {
        Self {
            config: RwLock::new(config),
            breakers: RwLock::new(HashMap::new()),
        }
    }

    pub fn config(&self) -> BreakerConfig {
        self.config
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_else(|poisoned| poisoned.into_inner().clone())
    }

    pub fn configure(&self, config: BreakerConfig) -> Result<()> {
        config.validate()?;

        if let Ok(mut guard) = self.config.write() {
            *guard = config.clone();
        }

        if let Ok(guard) = self.breakers.read() {
            for breaker in guard.values() {
                breaker.reset();
            }
        }

        Ok(())
    }

    pub fn is_enabled(&self) -> bool {
        self.config().enabled
    }

    pub fn breaker(&self, plugin_id: &PluginId) -> Arc<CircuitBreaker> {
        if let Some(existing) = self
            .breakers
            .read()
            .ok()
            .and_then(|guard| guard.get(plugin_id).cloned())
        {
            return existing;
        }

        let config = self.config();
        let mut guard = match self.breakers.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        Arc::clone(
            guard
                .entry(plugin_id.clone())
                .or_insert_with(|| Arc::new(CircuitBreaker::new(config))),
        )
    }

    pub fn allow(&self, plugin_id: &PluginId) -> Result<()> {
        self.breaker(plugin_id).allow(plugin_id)
    }

    pub fn record_success(&self, plugin_id: &PluginId) {
        self.breaker(plugin_id).record_success();
    }

    pub fn record_failure(&self, plugin_id: &PluginId) {
        self.breaker(plugin_id).record_failure();
    }

    pub fn reset(&self, plugin_id: &PluginId) {
        self.breaker(plugin_id).reset();
    }

    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        match self.breakers.write() {
            Ok(mut guard) => guard.remove(plugin_id).is_some(),
            Err(poisoned) => poisoned.into_inner().remove(plugin_id).is_some(),
        }
    }

    pub fn snapshots(&self) -> Vec<BreakerSnapshot> {
        let entries: Vec<(PluginId, Arc<CircuitBreaker>)> = match self.breakers.read() {
            Ok(guard) => guard
                .iter()
                .map(|(plugin_id, breaker)| (plugin_id.clone(), Arc::clone(breaker)))
                .collect(),
            Err(_) => Vec::new(),
        };

        let mut snapshots: Vec<BreakerSnapshot> = entries
            .into_iter()
            .map(|(plugin_id, breaker)| breaker.snapshot(&plugin_id))
            .collect();

        snapshots.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));
        snapshots
    }

    pub fn open_count(&self) -> usize {
        self.snapshots()
            .into_iter()
            .filter(|snapshot| snapshot.state.is_open())
            .count()
    }
}

impl Default for PluginBreakers {
    fn default() -> Self {
        Self::new(BreakerConfig::disabled())
    }
}
