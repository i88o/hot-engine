//! Aggregated diagnostics report combining engine health, breaker snapshots,
//! lifecycle records and recent failures.

use std::fmt::Write as _;
use std::time::SystemTime;

use crate::breaker::BreakerSnapshot;
use crate::health::EngineHealthReport;
use crate::lifecycle::PluginLifecycleRecord;
use crate::audit::EngineEvent;
use crate::HotEngine;

pub const DEFAULT_RECENT_FAILURE_LIMIT: usize = 20;

#[derive(Debug, Clone)]
pub struct DiagnosticsReport {
    pub generated_at: SystemTime,
    pub plugin_count: usize,
    pub health: EngineHealthReport,
    pub breakers: Vec<BreakerSnapshot>,
    pub lifecycle: Vec<PluginLifecycleRecord>,
    pub recent_failures: Vec<EngineEvent>,
}

impl DiagnosticsReport {
    pub fn is_healthy(&self) -> bool {
        self.health.is_healthy()
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();

        let _ = writeln!(out, "hot-engine diagnostics");
        let _ = writeln!(out, "generated_at: {:?}", self.generated_at);
        let _ = writeln!(out, "plugins: {}", self.plugin_count);
        let _ = writeln!(
            out,
            "health: healthy={} degraded={} failing={} tripped={}",
            self.health.count(crate::health::PluginHealth::Healthy),
            self.health.count(crate::health::PluginHealth::Degraded),
            self.health.count(crate::health::PluginHealth::Failing),
            self.health.count(crate::health::PluginHealth::Tripped),
        );

        if !self.lifecycle.is_empty() {
            let _ = writeln!(out, "lifecycle:");

            for record in &self.lifecycle {
                let _ = writeln!(
                    out,
                    "  - {} name={} generation={} reloads={} path={}",
                    record.plugin_id,
                    record.name,
                    record.generation,
                    record.reload_count,
                    record.wasm_path.display(),
                );
            }
        }

        if !self.health.plugins.is_empty() {
            let _ = writeln!(out, "plugins:");

            for report in &self.health.plugins {
                let _ = writeln!(
                    out,
                    "  - {} state={} calls={} failed={} failure_rate={:.3} breaker={}",
                    report.plugin_id,
                    report.health.as_str(),
                    report.total_calls,
                    report.failed_calls,
                    report.failure_rate,
                    report.breaker_state.as_str(),
                );
            }
        }

        if !self.recent_failures.is_empty() {
            let _ = writeln!(out, "recent_failures:");

            for event in &self.recent_failures {
                let _ = writeln!(out, "  - #{} {}", event.sequence, event.summary());
            }
        }

        out
    }
}

impl HotEngine {
    pub fn diagnostics(&self) -> DiagnosticsReport {
        DiagnosticsReport {
            generated_at: SystemTime::now(),
            plugin_count: self.lifecycle.tracked(),
            health: self
                .health
                .evaluate_engine(&self.stats, &self.breakers, &self.audit),
            breakers: self.breakers.snapshots(),
            lifecycle: self.lifecycle.all(),
            recent_failures: self
                .audit
                .failures()
                .into_iter()
                .rev()
                .take(DEFAULT_RECENT_FAILURE_LIMIT)
                .collect(),
        }
    }
}
