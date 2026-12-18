//! Token bucket rate limiting with a per-plugin registry.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use hot_engine_api::{HotEngineError, PluginId, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimit {
    capacity: u32,
    refill_per_second: u32,
}

impl RateLimit {
    pub fn new(capacity: u32, refill_per_second: u32) -> Result<Self> {
        if capacity == 0 {
            return Err(HotEngineError::Configuration(
                "rate limit capacity must be greater than zero".to_string(),
            ));
        }

        if refill_per_second == 0 {
            return Err(HotEngineError::Configuration(
                "rate limit refill_per_second must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            capacity,
            refill_per_second,
        })
    }

    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn refill_per_second(&self) -> u32 {
        self.refill_per_second
    }

    pub fn refill_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(1.0 / f64::from(self.refill_per_second))
    }
}

impl Default for RateLimit {
    fn default() -> Self {
        Self {
            capacity: 100,
            refill_per_second: 50,
        }
    }
}

struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

pub struct TokenBucket {
    limit: RateLimit,
    state: Mutex<BucketState>,
}

impl TokenBucket {
    pub fn new(limit: RateLimit) -> Self {
        Self {
            limit,
            state: Mutex::new(BucketState {
                tokens: f64::from(limit.capacity()),
                last_refill: Instant::now(),
            }),
        }
    }

    pub fn limit(&self) -> RateLimit {
        self.limit
    }

    pub fn try_acquire(&self) -> bool {
        self.try_acquire_n(1)
    }

    pub fn try_acquire_n(&self, count: u32) -> bool {
        if count == 0 {
            return true;
        }

        if count > self.limit.capacity() {
            return false;
        }

        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        self.refill(&mut state);

        let needed = f64::from(count);

        if state.tokens + f64::EPSILON < needed {
            return false;
        }

        state.tokens -= needed;
        true
    }

    pub fn available(&self) -> u32 {
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        self.refill(&mut state);

        state.tokens.max(0.0) as u32
    }

    pub fn reset(&self) {
        let mut state = match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        state.tokens = f64::from(self.limit.capacity());
        state.last_refill = Instant::now();
    }

    fn refill(&self, state: &mut BucketState) {
        let elapsed = state.last_refill.elapsed().as_secs_f64();

        if elapsed <= 0.0 {
            return;
        }

        let capacity = f64::from(self.limit.capacity());
        let rate = f64::from(self.limit.refill_per_second());

        state.tokens = (state.tokens + elapsed * rate).min(capacity);
        state.last_refill = Instant::now();
    }
}

pub struct PluginRateLimiters {
    limit: RwLock<RateLimit>,
    buckets: RwLock<HashMap<PluginId, Arc<TokenBucket>>>,
}

impl PluginRateLimiters {
    pub fn new(limit: RateLimit) -> Self {
        Self {
            limit: RwLock::new(limit),
            buckets: RwLock::new(HashMap::new()),
        }
    }

    pub fn limit(&self) -> RateLimit {
        match self.limit.read() {
            Ok(guard) => *guard,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    pub fn configure(&self, limit: RateLimit) -> Result<()> {
        if let Ok(mut guard) = self.limit.write() {
            *guard = limit;
        }

        if let Ok(guard) = self.buckets.read() {
            for bucket in guard.values() {
                bucket.reset();
            }
        }

        Ok(())
    }

    pub fn bucket(&self, plugin_id: &PluginId) -> Arc<TokenBucket> {
        if let Some(existing) = self
            .buckets
            .read()
            .ok()
            .and_then(|guard| guard.get(plugin_id).cloned())
        {
            return existing;
        }

        let limit = self.limit();
        let mut guard = match self.buckets.write() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };

        Arc::clone(
            guard
                .entry(plugin_id.clone())
                .or_insert_with(|| Arc::new(TokenBucket::new(limit))),
        )
    }

    pub fn try_acquire(&self, plugin_id: &PluginId) -> bool {
        self.bucket(plugin_id).try_acquire()
    }

    pub fn available(&self, plugin_id: &PluginId) -> u32 {
        self.bucket(plugin_id).available()
    }

    pub fn reset(&self, plugin_id: &PluginId) {
        self.bucket(plugin_id).reset();
    }

    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        match self.buckets.write() {
            Ok(mut guard) => guard.remove(plugin_id).is_some(),
            Err(poisoned) => poisoned.into_inner().remove(plugin_id).is_some(),
        }
    }

    pub fn tracked(&self) -> usize {
        self.buckets
            .read()
            .map(|guard| guard.len())
            .unwrap_or_default()
    }
}

impl Default for PluginRateLimiters {
    fn default() -> Self {
        Self::new(RateLimit::default())
    }
}
