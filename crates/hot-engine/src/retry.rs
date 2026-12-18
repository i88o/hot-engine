//! Exponential backoff retry policy including retryable error classification.

use std::time::Duration;

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_MAX_ATTEMPTS: u32 = 3;
pub const DEFAULT_BASE_DELAY_MS: u64 = 100;
pub const DEFAULT_MAX_DELAY_MS: u64 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryPolicy {
    max_attempts: u32,
    base_delay: Duration,
    max_delay: Duration,
    multiplier: u32,
}

impl RetryPolicy {
    pub fn new(max_attempts: u32, base_delay: Duration, max_delay: Duration) -> Result<Self> {
        if max_attempts == 0 {
            return Err(HotEngineError::Configuration(
                "retry max_attempts must be greater than zero".to_string(),
            ));
        }

        if base_delay.is_zero() {
            return Err(HotEngineError::Configuration(
                "retry base_delay must be greater than zero".to_string(),
            ));
        }

        if max_delay < base_delay {
            return Err(HotEngineError::Configuration(
                "retry max_delay must not be smaller than base_delay".to_string(),
            ));
        }

        Ok(Self {
            max_attempts,
            base_delay,
            max_delay,
            multiplier: 2,
        })
    }

    pub fn with_multiplier(mut self, multiplier: u32) -> Result<Self> {
        if multiplier == 0 {
            return Err(HotEngineError::Configuration(
                "retry multiplier must be greater than zero".to_string(),
            ));
        }

        self.multiplier = multiplier;

        Ok(self)
    }

    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }

    pub fn base_delay(&self) -> Duration {
        self.base_delay
    }

    pub fn max_delay(&self) -> Duration {
        self.max_delay
    }

    pub fn multiplier(&self) -> u32 {
        self.multiplier
    }

    pub fn delay_for(&self, attempt: u32) -> Option<Duration> {
        if attempt == 0 || attempt >= self.max_attempts {
            return None;
        }

        let mut delay = self.base_delay;

        for _ in 1..attempt {
            delay = delay.saturating_mul(self.multiplier);
        }

        Some(delay.min(self.max_delay))
    }

    pub fn attempts_exhausted(&self, attempt: u32) -> bool {
        attempt >= self.max_attempts
    }

    pub fn is_retryable(&self, error: &HotEngineError) -> bool {
        matches!(
            error,
            HotEngineError::Runtime(_)
                | HotEngineError::HealthCheck(_)
                | HotEngineError::NotLoaded(_)
                | HotEngineError::Unload(_)
                | HotEngineError::Internal(_)
        )
    }

    pub fn should_retry(&self, attempt: u32, error: &HotEngineError) -> bool {
        !self.attempts_exhausted(attempt) && self.is_retryable(error)
    }
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            base_delay: Duration::from_millis(DEFAULT_BASE_DELAY_MS),
            max_delay: Duration::from_millis(DEFAULT_MAX_DELAY_MS),
            multiplier: 2,
        }
    }
}
