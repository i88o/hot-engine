//! Trace identifiers, span contexts and a bounded span log for correlating
//! individual plugin calls with logs.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_TRACE_CAPACITY: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TraceId(u64);

impl TraceId {
    pub fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    pub fn as_u64(&self) -> u64 {
        self.0
    }

    pub fn is_zero(&self) -> bool {
        self.0 == 0
    }
}

impl fmt::Display for TraceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "trc-{:016x}", self.0)
    }
}

#[derive(Debug)]
pub struct TraceGenerator {
    counter: AtomicU64,
}

impl TraceGenerator {
    pub fn new() -> Self {
        Self {
            counter: AtomicU64::new(1),
        }
    }

    pub fn with_seed(seed: u64) -> Self {
        Self {
            counter: AtomicU64::new(seed.max(1)),
        }
    }

    pub fn next_id(&self) -> TraceId {
        TraceId(self.counter.fetch_add(1, Ordering::Relaxed))
    }

    pub fn current(&self) -> u64 {
        self.counter.load(Ordering::Relaxed)
    }
}

impl Default for TraceGenerator {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub struct TraceContext {
    trace_id: TraceId,
    plugin_id: String,
    function: String,
    started_at: Instant,
    recorded_at: SystemTime,
}

impl TraceContext {
    pub fn new(
        trace_id: TraceId,
        plugin_id: impl Into<String>,
        function: impl Into<String>,
    ) -> Result<Self> {
        let plugin_id = plugin_id.into();
        let function = function.into();

        if plugin_id.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "trace plugin_id must not be empty".to_string(),
            ));
        }

        if function.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "trace function must not be empty".to_string(),
            ));
        }

        Ok(Self {
            trace_id,
            plugin_id,
            function,
            started_at: Instant::now(),
            recorded_at: SystemTime::now(),
        })
    }

    pub fn trace_id(&self) -> TraceId {
        self.trace_id
    }

    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    pub fn function(&self) -> &str {
        &self.function
    }

    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    pub fn started_at(&self) -> SystemTime {
        self.recorded_at
    }

    pub fn to_text(&self) -> String {
        format!(
            "{} plugin={} function={} elapsed_ms={}",
            self.trace_id,
            self.plugin_id,
            self.function,
            self.elapsed().as_millis()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanOutcome {
    Success,
    Failure,
}

impl SpanOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
        }
    }

    pub fn is_failure(&self) -> bool {
        matches!(self, Self::Failure)
    }
}

#[derive(Debug, Clone)]
pub struct SpanRecord {
    pub trace_id: TraceId,
    pub plugin_id: String,
    pub function: String,
    pub outcome: SpanOutcome,
    pub duration: Duration,
    pub error: Option<String>,
    pub finished_at: SystemTime,
}

impl SpanRecord {
    pub fn to_text(&self) -> String {
        match &self.error {
            Some(error) => format!(
                "{} plugin={} function={} outcome={} duration_ms={} error={}",
                self.trace_id,
                self.plugin_id,
                self.function,
                self.outcome.as_str(),
                self.duration.as_millis(),
                error
            ),
            None => format!(
                "{} plugin={} function={} outcome={} duration_ms={}",
                self.trace_id,
                self.plugin_id,
                self.function,
                self.outcome.as_str(),
                self.duration.as_millis()
            ),
        }
    }
}

#[derive(Debug)]
pub struct TraceLog {
    capacity: usize,
    spans: Mutex<VecDeque<SpanRecord>>,
}

impl TraceLog {
    pub fn new(capacity: usize) -> Result<Self> {
        if capacity == 0 {
            return Err(HotEngineError::Configuration(
                "trace log capacity must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            capacity,
            spans: Mutex::new(VecDeque::new()),
        })
    }

    pub fn with_default_capacity() -> Self {
        Self {
            capacity: DEFAULT_TRACE_CAPACITY,
            spans: Mutex::new(VecDeque::new()),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn record(&self, context: &TraceContext, outcome: SpanOutcome, error: Option<String>) {
        let record = SpanRecord {
            trace_id: context.trace_id,
            plugin_id: context.plugin_id.clone(),
            function: context.function.clone(),
            outcome,
            duration: context.elapsed(),
            error,
            finished_at: SystemTime::now(),
        };

        if let Ok(mut spans) = self.spans.lock() {
            spans.push_back(record);

            while spans.len() > self.capacity {
                spans.pop_front();
            }
        }
    }

    pub fn record_success(&self, context: &TraceContext) {
        self.record(context, SpanOutcome::Success, None);
    }

    pub fn record_failure(&self, context: &TraceContext, error: impl Into<String>) {
        self.record(context, SpanOutcome::Failure, Some(error.into()));
    }

    pub fn recent(&self, limit: usize) -> Vec<SpanRecord> {
        match self.spans.lock() {
            Ok(spans) => {
                if limit == 0 {
                    return Vec::new();
                }

                let skip = spans.len().saturating_sub(limit);

                spans.iter().skip(skip).cloned().collect()
            }
            Err(_) => Vec::new(),
        }
    }

    pub fn failures(&self) -> Vec<SpanRecord> {
        match self.spans.lock() {
            Ok(spans) => spans
                .iter()
                .filter(|span| span.outcome.is_failure())
                .cloned()
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn for_plugin(&self, plugin_id: &str) -> Vec<SpanRecord> {
        match self.spans.lock() {
            Ok(spans) => spans
                .iter()
                .filter(|span| span.plugin_id == plugin_id)
                .cloned()
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        match self.spans.lock() {
            Ok(spans) => spans.len(),
            Err(_) => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        if let Ok(mut spans) = self.spans.lock() {
            spans.clear();
        }
    }
}

pub fn now_epoch_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
