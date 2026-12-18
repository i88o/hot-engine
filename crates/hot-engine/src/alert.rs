//! Threshold based alert rules evaluated against call statistics and breaker
//! snapshots. Ships a default rule set for failure rate, latency and open breakers.

use std::time::Duration;

use hot_engine_api::{HotEngineError, Result};

use crate::breaker::BreakerSnapshot;
use crate::stats::CallStatsSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

impl AlertSeverity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub rule: String,
    pub plugin_id: String,
    pub severity: AlertSeverity,
    pub message: String,
}

impl Alert {
    pub fn describe(&self) -> String {
        format!(
            "[{}] {} {}: {}",
            self.severity.as_str(),
            self.rule,
            self.plugin_id,
            self.message
        )
    }
}

#[derive(Debug, Clone)]
pub struct AlertRule {
    name: String,
    severity: AlertSeverity,
    min_calls: u64,
    failure_rate_threshold: Option<f64>,
    average_duration_threshold: Option<Duration>,
    breaker_open_only: bool,
}

impl AlertRule {
    pub fn new(name: impl Into<String>) -> Result<Self> {
        let name = name.into();

        if name.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "alert rule name must not be empty".to_string(),
            ));
        }

        Ok(Self {
            name,
            severity: AlertSeverity::Warning,
            min_calls: 10,
            failure_rate_threshold: None,
            average_duration_threshold: None,
            breaker_open_only: false,
        })
    }

    pub fn with_severity(mut self, severity: AlertSeverity) -> Self {
        self.severity = severity;
        self
    }

    pub fn with_min_calls(mut self, min_calls: u64) -> Self {
        self.min_calls = min_calls;
        self
    }

    pub fn with_failure_rate(mut self, threshold: f64) -> Result<Self> {
        if !(0.0..=1.0).contains(&threshold) {
            return Err(HotEngineError::Configuration(
                "alert failure_rate threshold must be within 0.0..=1.0".to_string(),
            ));
        }

        self.failure_rate_threshold = Some(threshold);
        Ok(self)
    }

    pub fn with_average_duration(mut self, threshold: Duration) -> Result<Self> {
        if threshold.is_zero() {
            return Err(HotEngineError::Configuration(
                "alert average_duration threshold must be greater than zero".to_string(),
            ));
        }

        self.average_duration_threshold = Some(threshold);
        Ok(self)
    }

    pub fn with_breaker_open_only(mut self) -> Self {
        self.breaker_open_only = true;
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn severity(&self) -> AlertSeverity {
        self.severity
    }

    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "alert rule name must not be empty".to_string(),
            ));
        }

        if self.failure_rate_threshold.is_none()
            && self.average_duration_threshold.is_none()
            && !self.breaker_open_only
        {
            return Err(HotEngineError::Configuration(format!(
                "alert rule '{}' has no condition",
                self.name
            )));
        }

        Ok(())
    }

    pub fn evaluate(
        &self,
        stats: &CallStatsSnapshot,
        breaker: Option<&BreakerSnapshot>,
    ) -> Option<Alert> {
        let breaker_open = breaker
            .map(|snapshot| snapshot.state.is_open())
            .unwrap_or(false);

        if self.breaker_open_only {
            if !breaker_open {
                return None;
            }

            return Some(Alert {
                rule: self.name.clone(),
                plugin_id: stats.plugin_id.clone(),
                severity: self.severity,
                message: "circuit breaker is open".to_string(),
            });
        }

        if stats.total_calls < self.min_calls {
            return None;
        }

        if let Some(threshold) = self.failure_rate_threshold {
            let observed = stats.failure_rate();

            if observed >= threshold {
                return Some(Alert {
                    rule: self.name.clone(),
                    plugin_id: stats.plugin_id.clone(),
                    severity: self.severity,
                    message: format!(
                        "failure rate {:.3} >= {:.3} ({} of {} calls)",
                        observed, threshold, stats.failed_calls, stats.total_calls
                    ),
                });
            }
        }

        if let Some(threshold) = self.average_duration_threshold {
            if let Some(average) = stats.average_duration() {
                if average >= threshold {
                    return Some(Alert {
                        rule: self.name.clone(),
                        plugin_id: stats.plugin_id.clone(),
                        severity: self.severity,
                        message: format!(
                            "average duration {}ms >= {}ms",
                            average.as_millis(),
                            threshold.as_millis()
                        ),
                    });
                }
            }
        }

        None
    }
}

#[derive(Debug, Clone, Default)]
pub struct AlertEngine {
    rules: Vec<AlertRule>,
}

impl AlertEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn default_rules() -> Result<Self> {
        let mut engine = Self::new();

        engine.add_rule(
            AlertRule::new("high_failure_rate")?
                .with_severity(AlertSeverity::Critical)
                .with_min_calls(10)
                .with_failure_rate(0.5)?,
        )?;

        engine.add_rule(
            AlertRule::new("degraded_failure_rate")?
                .with_severity(AlertSeverity::Warning)
                .with_min_calls(10)
                .with_failure_rate(0.1)?,
        )?;

        engine.add_rule(
            AlertRule::new("slow_calls")?
                .with_severity(AlertSeverity::Warning)
                .with_min_calls(5)
                .with_average_duration(Duration::from_millis(500))?,
        )?;

        engine.add_rule(
            AlertRule::new("breaker_open")?
                .with_severity(AlertSeverity::Critical)
                .with_breaker_open_only(),
        )?;

        Ok(engine)
    }

    pub fn add_rule(&mut self, rule: AlertRule) -> Result<()> {
        rule.validate()?;

        if self.rules.iter().any(|existing| existing.name() == rule.name()) {
            return Err(HotEngineError::Configuration(format!(
                "alert rule already exists: {}",
                rule.name()
            )));
        }

        self.rules.push(rule);

        Ok(())
    }

    pub fn remove_rule(&mut self, name: &str) -> bool {
        let before = self.rules.len();

        self.rules.retain(|rule| rule.name() != name);

        self.rules.len() != before
    }

    pub fn rules(&self) -> &[AlertRule] {
        &self.rules
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    pub fn evaluate(
        &self,
        snapshots: &[CallStatsSnapshot],
        breakers: &[BreakerSnapshot],
    ) -> Vec<Alert> {
        let mut alerts: Vec<Alert> = Vec::new();

        for stats in snapshots {
            let breaker = breakers
                .iter()
                .find(|snapshot| snapshot.plugin_id == stats.plugin_id);

            for rule in &self.rules {
                if let Some(alert) = rule.evaluate(stats, breaker) {
                    alerts.push(alert);
                }
            }
        }

        alerts.sort_by(|left, right| {
            right
                .severity
                .cmp(&left.severity)
                .then_with(|| left.plugin_id.cmp(&right.plugin_id))
                .then_with(|| left.rule.cmp(&right.rule))
        });

        alerts
    }

    pub fn has_critical(&self, alerts: &[Alert]) -> bool {
        alerts
            .iter()
            .any(|alert| alert.severity == AlertSeverity::Critical)
    }
}
