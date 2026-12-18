//! Compare two statistics snapshots to detect regressions or improvements in
//! failure rate and latency.

use crate::stats::CallStatsSnapshot;

#[derive(Debug, Clone)]
pub struct MetricDelta {
    pub plugin_id: String,
    pub calls_before: u64,
    pub calls_after: u64,
    pub failures_before: u64,
    pub failures_after: u64,
    pub failure_rate_before: f64,
    pub failure_rate_after: f64,
    pub average_duration_before_ms: Option<u64>,
    pub average_duration_after_ms: Option<u64>,
}

impl MetricDelta {
    pub fn calls_delta(&self) -> i64 {
        self.calls_after as i64 - self.calls_before as i64
    }

    pub fn failures_delta(&self) -> i64 {
        self.failures_after as i64 - self.failures_before as i64
    }

    pub fn failure_rate_delta(&self) -> f64 {
        self.failure_rate_after - self.failure_rate_before
    }

    pub fn duration_delta_ms(&self) -> Option<i64> {
        match (self.average_duration_before_ms, self.average_duration_after_ms) {
            (Some(before), Some(after)) => Some(after as i64 - before as i64),
            _ => None,
        }
    }

    pub fn is_regression(&self, failure_rate_threshold: f64) -> bool {
        self.failure_rate_delta() > failure_rate_threshold
    }

    pub fn is_improvement(&self, failure_rate_threshold: f64) -> bool {
        -self.failure_rate_delta() > failure_rate_threshold
    }

    pub fn to_text(&self) -> String {
        let duration = match self.duration_delta_ms() {
            Some(delta) => format!("{}ms", delta),
            None => "-".to_string(),
        };

        format!(
            "{} calls {}->{} failures {}->{} rate {:.3}->{:.3} ({:+.3}) avg_duration_delta={}",
            self.plugin_id,
            self.calls_before,
            self.calls_after,
            self.failures_before,
            self.failures_after,
            self.failure_rate_before,
            self.failure_rate_after,
            self.failure_rate_delta(),
            duration
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct MetricsComparison {
    pub entries: Vec<MetricDelta>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

impl MetricsComparison {
    pub fn compare(before: &[CallStatsSnapshot], after: &[CallStatsSnapshot]) -> Self {
        let mut entries: Vec<MetricDelta> = Vec::new();
        let mut added: Vec<String> = Vec::new();
        let mut removed: Vec<String> = Vec::new();

        for current in after {
            match before
                .iter()
                .find(|previous| previous.plugin_id == current.plugin_id)
            {
                Some(previous) => entries.push(MetricDelta {
                    plugin_id: current.plugin_id.clone(),
                    calls_before: previous.total_calls,
                    calls_after: current.total_calls,
                    failures_before: previous.failed_calls,
                    failures_after: current.failed_calls,
                    failure_rate_before: previous.failure_rate(),
                    failure_rate_after: current.failure_rate(),
                    average_duration_before_ms: previous
                        .average_duration()
                        .map(|duration| duration.as_millis() as u64),
                    average_duration_after_ms: current
                        .average_duration()
                        .map(|duration| duration.as_millis() as u64),
                }),
                None => added.push(current.plugin_id.clone()),
            }
        }

        for previous in before {
            if !after
                .iter()
                .any(|current| current.plugin_id == previous.plugin_id)
            {
                removed.push(previous.plugin_id.clone());
            }
        }

        entries.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));
        added.sort();
        removed.sort();

        Self {
            entries,
            added,
            removed,
        }
    }

    pub fn regressions(&self, failure_rate_threshold: f64) -> Vec<&MetricDelta> {
        self.entries
            .iter()
            .filter(|entry| entry.is_regression(failure_rate_threshold))
            .collect()
    }

    pub fn improvements(&self, failure_rate_threshold: f64) -> Vec<&MetricDelta> {
        self.entries
            .iter()
            .filter(|entry| entry.is_improvement(failure_rate_threshold))
            .collect()
    }

    pub fn has_regressions(&self, failure_rate_threshold: f64) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.is_regression(failure_rate_threshold))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }

    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = vec![format!(
            "metrics comparison compared={} added={} removed={}",
            self.entries.len(),
            self.added.len(),
            self.removed.len()
        )];

        for entry in &self.entries {
            lines.push(format!("  {}", entry.to_text()));
        }

        for plugin_id in &self.added {
            lines.push(format!("  + {}", plugin_id));
        }

        for plugin_id in &self.removed {
            lines.push(format!("  - {}", plugin_id));
        }

        lines.join("\n")
    }
}
