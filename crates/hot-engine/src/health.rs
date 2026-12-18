//! Evaluate plugin statistics and breaker state into a health level:
//! `Healthy`, `Degraded`, `Failing` or `Tripped`.

use std::collections::BTreeMap;
use std::time::Duration;

use hot_engine_api::{HotEngineError, Result};

use crate::audit::AuditLog;
use crate::breaker::{BreakerSnapshot, BreakerState, PluginBreakers};
use crate::stats::{CallStatsSnapshot, EngineStats};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PluginHealth {
    Healthy,
    Degraded,
    Failing,
    Tripped,
}

impl PluginHealth {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Failing => "failing",
            Self::Tripped => "tripped",
        }
    }

    pub fn is_available(&self) -> bool {
        matches!(self, Self::Healthy | Self::Degraded)
    }
}

#[derive(Debug, Clone)]
pub struct HealthThresholds {
    pub degraded_failure_rate: f64,
    pub failing_failure_rate: f64,
    pub min_samples: u64,
}

impl HealthThresholds {
    pub fn validate(&self) -> Result<()> {
        if !(0.0..=1.0).contains(&self.degraded_failure_rate) {
            return Err(HotEngineError::Configuration(
                "degraded_failure_rate must be within 0.0..=1.0".to_string(),
            ));
        }

        if !(0.0..=1.0).contains(&self.failing_failure_rate) {
            return Err(HotEngineError::Configuration(
                "failing_failure_rate must be within 0.0..=1.0".to_string(),
            ));
        }

        if self.degraded_failure_rate > self.failing_failure_rate {
            return Err(HotEngineError::Configuration(
                "degraded_failure_rate must not exceed failing_failure_rate".to_string(),
            ));
        }

        Ok(())
    }
}

impl Default for HealthThresholds {
    fn default() -> Self {
        Self {
            degraded_failure_rate: 0.1,
            failing_failure_rate: 0.5,
            min_samples: 10,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PluginHealthReport {
    pub plugin_id: String,
    pub health: PluginHealth,
    pub total_calls: u64,
    pub failed_calls: u64,
    pub failure_rate: f64,
    pub average_duration: Option<Duration>,
    pub breaker_state: BreakerState,
    pub last_error: Option<String>,
    pub last_event_sequence: u64,
}

#[derive(Debug, Clone)]
pub struct EngineHealthReport {
    pub plugins: Vec<PluginHealthReport>,
}

impl EngineHealthReport {
    pub fn is_healthy(&self) -> bool {
        self.plugins
            .iter()
            .all(|report| report.health.is_available())
    }

    pub fn count(&self, health: PluginHealth) -> usize {
        self.plugins
            .iter()
            .filter(|report| report.health == health)
            .count()
    }

    pub fn worst(&self) -> Option<&PluginHealthReport> {
        self.plugins
            .iter()
            .max_by_key(|report| report.health)
    }

    pub fn plugin(&self, plugin_id: &str) -> Option<&PluginHealthReport> {
        self.plugins
            .iter()
            .find(|report| report.plugin_id == plugin_id)
    }
}

pub struct HealthEvaluator {
    thresholds: HealthThresholds,
}

impl HealthEvaluator {
    pub fn new(thresholds: HealthThresholds) -> Result<Self> {
        thresholds.validate()?;

        Ok(Self { thresholds })
    }

    pub fn thresholds(&self) -> &HealthThresholds {
        &self.thresholds
    }

    pub fn evaluate(
        &self,
        stats: Option<&CallStatsSnapshot>,
        breaker: Option<&BreakerSnapshot>,
        plugin_id: &str,
        last_event_sequence: u64,
    ) -> PluginHealthReport {
        let breaker_state = breaker.map(|snapshot| snapshot.state).unwrap_or(BreakerState::Closed);

        let total_calls = stats.map(|snapshot| snapshot.total_calls).unwrap_or(0);
        let failed_calls = stats.map(|snapshot| snapshot.failed_calls).unwrap_or(0);
        let failure_rate = stats.map(|snapshot| snapshot.failure_rate()).unwrap_or(0.0);
        let average_duration = stats.and_then(|snapshot| snapshot.average_duration());
        let last_error = stats.and_then(|snapshot| snapshot.last_error.clone());

        let health = if breaker_state.is_open() {
            PluginHealth::Tripped
        } else if total_calls < self.thresholds.min_samples {
            PluginHealth::Healthy
        } else if failure_rate >= self.thresholds.failing_failure_rate {
            PluginHealth::Failing
        } else if failure_rate >= self.thresholds.degraded_failure_rate {
            PluginHealth::Degraded
        } else {
            PluginHealth::Healthy
        };

        PluginHealthReport {
            plugin_id: plugin_id.to_string(),
            health,
            total_calls,
            failed_calls,
            failure_rate,
            average_duration,
            breaker_state,
            last_error,
            last_event_sequence,
        }
    }

    pub fn evaluate_engine(
        &self,
        stats: &EngineStats,
        breakers: &PluginBreakers,
        audit: &AuditLog,
    ) -> EngineHealthReport {
        let stats_map: BTreeMap<String, CallStatsSnapshot> = stats
            .snapshots()
            .into_iter()
            .map(|snapshot| (snapshot.plugin_id.clone(), snapshot))
            .collect();

        let breaker_map: BTreeMap<String, BreakerSnapshot> = breakers
            .snapshots()
            .into_iter()
            .map(|snapshot| (snapshot.plugin_id.clone(), snapshot))
            .collect();

        let mut plugin_ids: Vec<String> = stats_map
            .keys()
            .chain(breaker_map.keys())
            .cloned()
            .collect();

        plugin_ids.sort();
        plugin_ids.dedup();

        let last_sequence = audit.last_sequence();

        let plugins = plugin_ids
            .into_iter()
            .map(|plugin_id| {
                self.evaluate(
                    stats_map.get(&plugin_id),
                    breaker_map.get(&plugin_id),
                    &plugin_id,
                    last_sequence,
                )
            })
            .collect();

        EngineHealthReport { plugins }
    }
}

impl Default for HealthEvaluator {
    fn default() -> Self {
        Self {
            thresholds: HealthThresholds::default(),
        }
    }
}
