//! Filtering helpers for audit events: match by kind, plugin, start time and
//! failure-only, with an optional result limit.

use std::time::SystemTime;

use crate::audit::{EngineEvent, EngineEventKind};
use crate::HotEngine;

#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    kinds: Option<Vec<EngineEventKind>>,
    plugin_id: Option<String>,
    since: Option<SystemTime>,
    limit: Option<usize>,
    failures_only: bool,
}

impl AuditQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn kind(mut self, kind: EngineEventKind) -> Self {
        let kinds = self.kinds.get_or_insert_with(Vec::new);

        if !kinds.contains(&kind) {
            kinds.push(kind);
        }

        self
    }

    pub fn kinds(mut self, kinds: impl IntoIterator<Item = EngineEventKind>) -> Self {
        let slot = self.kinds.get_or_insert_with(Vec::new);

        for kind in kinds {
            if !slot.contains(&kind) {
                slot.push(kind);
            }
        }

        self
    }

    pub fn plugin(mut self, plugin_id: impl Into<String>) -> Self {
        self.plugin_id = Some(plugin_id.into());
        self
    }

    pub fn since(mut self, at: SystemTime) -> Self {
        self.since = Some(at);
        self
    }

    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn failures_only(mut self) -> Self {
        self.failures_only = true;
        self
    }

    pub fn matches(&self, event: &EngineEvent) -> bool {
        if self.failures_only && !event.kind.is_failure() {
            return false;
        }

        if let Some(kinds) = &self.kinds {
            if !kinds.contains(&event.kind) {
                return false;
            }
        }

        if let Some(plugin_id) = &self.plugin_id {
            if event.plugin_id != *plugin_id {
                return false;
            }
        }

        if let Some(since) = self.since {
            if event.at < since {
                return false;
            }
        }

        true
    }

    pub fn apply(&self, events: Vec<EngineEvent>) -> Vec<EngineEvent> {
        let filtered: Vec<EngineEvent> = events
            .into_iter()
            .filter(|event| self.matches(event))
            .collect();

        match self.limit {
            Some(limit) => {
                let skip = filtered.len().saturating_sub(limit);
                filtered.into_iter().skip(skip).collect()
            }
            None => filtered,
        }
    }
}

impl HotEngine {
    pub fn query_audit(&self, query: &AuditQuery) -> Vec<EngineEvent> {
        let events = self.audit().recent(usize::MAX);

        query.apply(events)
    }
}
