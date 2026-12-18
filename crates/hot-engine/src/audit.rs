//! Bounded ring-buffer audit log of engine events: load, reload, unload, call and
//! call failure. Each event carries a monotonically increasing sequence number.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use hot_engine_api::PluginId;

pub const DEFAULT_AUDIT_CAPACITY: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineEventKind {
    Load,
    Reload,
    Unload,
    Call,
    CallFailed,
}

impl EngineEventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Reload => "reload",
            Self::Unload => "unload",
            Self::Call => "call",
            Self::CallFailed => "call_failed",
        }
    }

    pub fn is_failure(&self) -> bool {
        matches!(self, Self::CallFailed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineEvent {
    pub sequence: u64,
    pub kind: EngineEventKind,
    pub plugin_id: String,
    pub detail: Option<String>,
    pub at: SystemTime,
}

impl EngineEvent {
    pub fn summary(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{} {}: {}", self.kind.as_str(), self.plugin_id, detail),
            None => format!("{} {}", self.kind.as_str(), self.plugin_id),
        }
    }
}

pub struct AuditLog {
    capacity: usize,
    sequence: AtomicU64,
    events: Mutex<VecDeque<EngineEvent>>,
}

impl AuditLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            sequence: AtomicU64::new(0),
            events: Mutex::new(VecDeque::with_capacity(capacity.min(1024))),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn record(&self, kind: EngineEventKind, plugin_id: &PluginId, detail: Option<String>) {
        self.record_named(kind, plugin_id.as_str(), detail);
    }

    pub fn record_named(
        &self,
        kind: EngineEventKind,
        plugin_id: impl Into<String>,
        detail: Option<String>,
    ) {
        let event = EngineEvent {
            sequence: self.sequence.fetch_add(1, Ordering::Relaxed) + 1,
            kind,
            plugin_id: plugin_id.into(),
            detail,
            at: SystemTime::now(),
        };

        let mut guard = match self.events.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        while guard.len() >= self.capacity {
            guard.pop_front();
        }

        guard.push_back(event);
    }

    pub fn recent(&self, limit: usize) -> Vec<EngineEvent> {
        let guard = match self.events.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        let skip = guard.len().saturating_sub(limit);
        guard.iter().skip(skip).cloned().collect()
    }

    pub fn for_plugin(&self, plugin_id: &PluginId) -> Vec<EngineEvent> {
        let guard = match self.events.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        guard
            .iter()
            .filter(|event| event.plugin_id == plugin_id.as_str())
            .cloned()
            .collect()
    }

    pub fn failures(&self) -> Vec<EngineEvent> {
        let guard = match self.events.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        guard
            .iter()
            .filter(|event| event.kind.is_failure())
            .cloned()
            .collect()
    }

    pub fn len(&self) -> usize {
        self.events
            .lock()
            .map(|guard| guard.len())
            .unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn last_sequence(&self) -> u64 {
        self.sequence.load(Ordering::Relaxed)
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.events.lock() {
            guard.clear();
        }
    }
}

impl Default for AuditLog {
    fn default() -> Self {
        Self::new(DEFAULT_AUDIT_CAPACITY)
    }
}
