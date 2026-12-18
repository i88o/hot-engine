//! Delay queue that schedules retries with exponential backoff and reports due
//! entries.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_QUEUE_MAX_ATTEMPTS: u32 = 3;
pub const DEFAULT_QUEUE_BASE_DELAY_MS: u64 = 100;
pub const DEFAULT_QUEUE_MAX_DELAY_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryQueueConfig {
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
    pub multiplier: u32,
}

impl RetryQueueConfig {
    pub fn new(
        max_attempts: u32,
        base_delay: Duration,
        max_delay: Duration,
        multiplier: u32,
    ) -> Result<Self> {
        if max_attempts == 0 {
            return Err(HotEngineError::Configuration(
                "retry queue max_attempts must be greater than zero".to_string(),
            ));
        }

        if base_delay.is_zero() {
            return Err(HotEngineError::Configuration(
                "retry queue base_delay must be greater than zero".to_string(),
            ));
        }

        if max_delay < base_delay {
            return Err(HotEngineError::Configuration(
                "retry queue max_delay must not be smaller than base_delay".to_string(),
            ));
        }

        if multiplier == 0 {
            return Err(HotEngineError::Configuration(
                "retry queue multiplier must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            max_attempts,
            base_delay,
            max_delay,
            multiplier,
        })
    }

    pub fn delay_for(&self, attempt: u32) -> Duration {
        if attempt == 0 {
            return self.base_delay;
        }

        let mut delay = self.base_delay;
        let mut remaining = attempt;

        while remaining > 0 {
            delay = delay.saturating_mul(self.multiplier);

            if delay >= self.max_delay {
                return self.max_delay;
            }

            remaining -= 1;
        }

        delay.min(self.max_delay)
    }
}

impl Default for RetryQueueConfig {
    fn default() -> Self {
        Self {
            max_attempts: DEFAULT_QUEUE_MAX_ATTEMPTS,
            base_delay: Duration::from_millis(DEFAULT_QUEUE_BASE_DELAY_MS),
            max_delay: Duration::from_millis(DEFAULT_QUEUE_MAX_DELAY_MS),
            multiplier: 2,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RetryEntry {
    pub key: String,
    pub attempts: u32,
    pub next_attempt_at: Instant,
    pub last_error: Option<String>,
}

impl RetryEntry {
    pub fn is_due(&self) -> bool {
        Instant::now() >= self.next_attempt_at
    }

    pub fn remaining(&self) -> Duration {
        self.next_attempt_at.saturating_duration_since(Instant::now())
    }

    pub fn to_text(&self) -> String {
        format!(
            "{} attempts={} remaining_ms={} last_error={}",
            self.key,
            self.attempts,
            self.remaining().as_millis(),
            self.last_error.clone().unwrap_or_else(|| "-".to_string())
        )
    }
}

#[derive(Debug)]
pub struct RetryQueue {
    config: RetryQueueConfig,
    entries: Mutex<Vec<RetryEntry>>,
}

impl RetryQueue {
    pub fn new(config: RetryQueueConfig) -> Result<Self> {
        RetryQueueConfig::new(
            config.max_attempts,
            config.base_delay,
            config.max_delay,
            config.multiplier,
        )?;

        Ok(Self {
            config,
            entries: Mutex::new(Vec::new()),
        })
    }

    pub fn with_defaults() -> Self {
        Self {
            config: RetryQueueConfig::default(),
            entries: Mutex::new(Vec::new()),
        }
    }

    pub fn config(&self) -> RetryQueueConfig {
        self.config
    }

    fn validate_key(key: &str) -> Result<()> {
        if key.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "retry queue key must not be empty".to_string(),
            ));
        }

        if key.len() > 256 {
            return Err(HotEngineError::Configuration(
                "retry queue key must not exceed 256 bytes".to_string(),
            ));
        }

        if key.chars().any(|character| character.is_control()) {
            return Err(HotEngineError::Configuration(
                "retry queue key must not contain control characters".to_string(),
            ));
        }

        Ok(())
    }

    pub fn schedule(
        &self,
        key: impl Into<String>,
        error: Option<String>,
    ) -> Result<Option<Duration>> {
        let key = key.into();

        Self::validate_key(&key)?;

        let mut entries = self
            .entries
            .lock()
            .map_err(|_| HotEngineError::Internal("retry queue poisoned".to_string()))?;

        let position = entries.iter().position(|entry| entry.key == key);

        let attempts = match position {
            Some(index) => entries[index].attempts + 1,
            None => 1,
        };

        if attempts >= self.config.max_attempts {
            if let Some(index) = position {
                entries.remove(index);
            }

            return Ok(None);
        }

        let delay = self.config.delay_for(attempts);
        let next_attempt_at = Instant::now() + delay;

        let entry = RetryEntry {
            key,
            attempts,
            next_attempt_at,
            last_error: error,
        };

        match position {
            Some(index) => {
                entries[index] = entry;
            }
            None => {
                entries.push(entry);
            }
        }

        Ok(Some(delay))
    }

    pub fn due(&self) -> Vec<RetryEntry> {
        let mut due: Vec<RetryEntry> = match self.entries.lock() {
            Ok(entries) => entries
                .iter()
                .filter(|entry| entry.is_due())
                .cloned()
                .collect(),
            Err(_) => Vec::new(),
        };

        due.sort_by(|left, right| left.next_attempt_at.cmp(&right.next_attempt_at));

        due
    }

    pub fn entry(&self, key: &str) -> Option<RetryEntry> {
        match self.entries.lock() {
            Ok(entries) => entries
                .iter()
                .find(|entry| entry.key == key)
                .cloned(),
            Err(_) => None,
        }
    }

    pub fn complete(&self, key: &str) -> bool {
        match self.entries.lock() {
            Ok(mut entries) => {
                let before = entries.len();

                entries.retain(|entry| entry.key != key);

                entries.len() != before
            }
            Err(_) => false,
        }
    }

    pub fn pending(&self) -> usize {
        match self.entries.lock() {
            Ok(entries) => entries.len(),
            Err(_) => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pending() == 0
    }

    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = match self.entries.lock() {
            Ok(entries) => entries.iter().map(|entry| entry.key.clone()).collect(),
            Err(_) => Vec::new(),
        };

        keys.sort();

        keys
    }

    pub fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }

    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = vec![format!(
            "retry queue pending={} max_attempts={}",
            self.pending(),
            self.config.max_attempts
        )];

        if let Ok(entries) = self.entries.lock() {
            let mut sorted: Vec<&RetryEntry> = entries.iter().collect();

            sorted.sort_by(|left, right| left.key.cmp(&right.key));

            for entry in sorted {
                lines.push(format!("  {}", entry.to_text()));
            }
        }

        lines.join("\n")
    }
}
