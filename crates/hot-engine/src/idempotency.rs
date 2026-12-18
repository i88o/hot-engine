//! TTL based idempotency key cache used to reject duplicate requests.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_IDEMPOTENCY_CAPACITY: usize = 1024;
pub const DEFAULT_IDEMPOTENCY_TTL_SECONDS: u64 = 300;
pub const MAX_IDEMPOTENCY_KEY_LEN: usize = 256;

#[derive(Debug)]
struct IdempotencyEntry {
    key: String,
    recorded_at: Instant,
}

#[derive(Debug)]
pub struct IdempotencyCache {
    capacity: usize,
    ttl: Duration,
    entries: Mutex<VecDeque<IdempotencyEntry>>,
}

impl IdempotencyCache {
    pub fn new(capacity: usize, ttl: Duration) -> Result<Self> {
        if capacity == 0 {
            return Err(HotEngineError::Configuration(
                "idempotency capacity must be greater than zero".to_string(),
            ));
        }

        if ttl.is_zero() {
            return Err(HotEngineError::Configuration(
                "idempotency ttl must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            capacity,
            ttl,
            entries: Mutex::new(VecDeque::new()),
        })
    }

    pub fn with_defaults() -> Self {
        Self {
            capacity: DEFAULT_IDEMPOTENCY_CAPACITY,
            ttl: Duration::from_secs(DEFAULT_IDEMPOTENCY_TTL_SECONDS),
            entries: Mutex::new(VecDeque::new()),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    fn validate_key(key: &str) -> Result<()> {
        if key.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "idempotency key must not be empty".to_string(),
            ));
        }

        if key.len() > MAX_IDEMPOTENCY_KEY_LEN {
            return Err(HotEngineError::Configuration(format!(
                "idempotency key must not exceed {} bytes",
                MAX_IDEMPOTENCY_KEY_LEN
            )));
        }

        if key.chars().any(|character| character.is_control()) {
            return Err(HotEngineError::Configuration(
                "idempotency key must not contain control characters".to_string(),
            ));
        }

        Ok(())
    }

    fn prune_locked(entries: &mut VecDeque<IdempotencyEntry>, ttl: Duration) {
        let now = Instant::now();

        while let Some(front) = entries.front() {
            if now.duration_since(front.recorded_at) > ttl {
                entries.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn prune(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            Self::prune_locked(&mut entries, self.ttl);
        }
    }

    pub fn try_acquire(&self, key: impl Into<String>) -> Result<bool> {
        let key = key.into();

        Self::validate_key(&key)?;

        let mut entries = self
            .entries
            .lock()
            .map_err(|_| HotEngineError::Internal("idempotency cache poisoned".to_string()))?;

        Self::prune_locked(&mut entries, self.ttl);

        if entries.iter().any(|entry| entry.key == key) {
            return Ok(false);
        }

        entries.push_back(IdempotencyEntry {
            key,
            recorded_at: Instant::now(),
        });

        while entries.len() > self.capacity {
            entries.pop_front();
        }

        Ok(true)
    }

    pub fn ensure_unique(&self, key: impl Into<String>) -> Result<()> {
        let key = key.into();

        if self.try_acquire(key.clone())? {
            return Ok(());
        }

        Err(HotEngineError::Internal(format!(
            "duplicate request rejected for idempotency key '{}'",
            key
        )))
    }

    pub fn contains(&self, key: &str) -> bool {
        match self.entries.lock() {
            Ok(mut entries) => {
                Self::prune_locked(&mut entries, self.ttl);

                entries.iter().any(|entry| entry.key == key)
            }
            Err(_) => false,
        }
    }

    pub fn release(&self, key: &str) -> bool {
        match self.entries.lock() {
            Ok(mut entries) => {
                let before = entries.len();

                entries.retain(|entry| entry.key != key);

                entries.len() != before
            }
            Err(_) => false,
        }
    }

    pub fn len(&self) -> usize {
        self.prune();

        match self.entries.lock() {
            Ok(entries) => entries.len(),
            Err(_) => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }
}

pub fn compose_key(plugin_id: &str, function: &str, input_hash: u64) -> Result<String> {
    if plugin_id.trim().is_empty() {
        return Err(HotEngineError::Configuration(
            "idempotency plugin_id must not be empty".to_string(),
        ));
    }

    if function.trim().is_empty() {
        return Err(HotEngineError::Configuration(
            "idempotency function must not be empty".to_string(),
        ));
    }

    let key = format!("{}:{}:{:016x}", plugin_id, function, input_hash);

    IdempotencyCache::validate_key(&key)?;

    Ok(key)
}
