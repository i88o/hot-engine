//! CSV export of per-plugin call statistics, suitable for offline analysis.

use std::fmt::Write as _;

use crate::stats::{CallStatsSnapshot, EngineStats};

pub const CSV_HEADER: &str =
    "plugin_id,total_calls,successful_calls,failed_calls,failure_rate,avg_duration_ms,total_duration_ms,last_error";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricsExporter {
    include_header: bool,
}

impl MetricsExporter {
    pub fn new() -> Self {
        Self {
            include_header: true,
        }
    }

    pub fn without_header(mut self) -> Self {
        self.include_header = false;
        self
    }

    pub fn include_header(&self) -> bool {
        self.include_header
    }

    pub fn to_csv(&self, snapshots: &[CallStatsSnapshot]) -> String {
        let mut out = String::new();

        if self.include_header {
            let _ = writeln!(out, "{CSV_HEADER}");
        }

        for snapshot in snapshots {
            let _ = writeln!(
                out,
                "{},{},{},{},{:.6},{},{},{}",
                escape_csv(&snapshot.plugin_id),
                snapshot.total_calls,
                snapshot.successful_calls,
                snapshot.failed_calls,
                snapshot.failure_rate(),
                snapshot
                    .average_duration()
                    .map(|duration| duration.as_millis())
                    .unwrap_or(0),
                snapshot.total_duration.as_millis(),
                escape_csv(snapshot.last_error.as_deref().unwrap_or("")),
            );
        }

        out
    }

    pub fn from_stats(&self, stats: &EngineStats) -> String {
        self.to_csv(&stats.snapshots())
    }

    pub fn to_lines(&self, snapshots: &[CallStatsSnapshot]) -> Vec<String> {
        snapshots
            .iter()
            .map(|snapshot| {
                format!(
                    "{} calls={} failed={} failure_rate={:.3} avg_ms={}",
                    snapshot.plugin_id,
                    snapshot.total_calls,
                    snapshot.failed_calls,
                    snapshot.failure_rate(),
                    snapshot
                        .average_duration()
                        .map(|duration| duration.as_millis())
                        .unwrap_or(0),
                )
            })
            .collect()
    }
}

impl Default for MetricsExporter {
    fn default() -> Self {
        Self::new()
    }
}

pub fn escape_csv(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}
