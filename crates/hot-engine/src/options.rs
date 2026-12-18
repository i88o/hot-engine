//! Aggregated engine options (breaker, retry, rate limit, call limits, health,
//! wasm size) with validation and text rendering.

use std::fmt::Write as _;
use std::time::Duration;

use hot_engine_api::{HotEngineError, Result};

use crate::breaker::BreakerConfig;
use crate::call_request::CallLimits;
use crate::guard::DEFAULT_MAX_WASM_BYTES;
use crate::health::HealthThresholds;
use crate::limiter::RateLimit;
use crate::retry::RetryPolicy;

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub breaker: BreakerConfig,
    pub retry: RetryPolicy,
    pub rate_limit: RateLimit,
    pub call_limits: CallLimits,
    pub health: HealthThresholds,
    pub max_wasm_bytes: u64,
}

impl EngineOptions {
    pub fn strict() -> Result<Self> {
        Ok(Self {
            breaker: BreakerConfig {
                enabled: true,
                failure_threshold: 3,
                success_threshold: 2,
                open_duration: Duration::from_secs(15),
            },
            retry: RetryPolicy::new(
                4,
                Duration::from_millis(50),
                Duration::from_secs(2),
            )?,
            rate_limit: RateLimit::new(200, 100)?,
            call_limits: CallLimits::new(128, 2 * 1024 * 1024)?,
            health: HealthThresholds {
                degraded_failure_rate: 0.05,
                failing_failure_rate: 0.2,
                min_samples: 20,
            },
            max_wasm_bytes: DEFAULT_MAX_WASM_BYTES,
        })
    }

    pub fn validate(&self) -> Result<()> {
        self.breaker.validate()?;
        self.call_limits.validate()?;
        self.health.validate()?;

        if self.max_wasm_bytes == 0 {
            return Err(HotEngineError::Configuration(
                "max_wasm_bytes must be greater than zero".to_string(),
            ));
        }

        if self.retry.max_attempts() == 0 {
            return Err(HotEngineError::Configuration(
                "retry max_attempts must be greater than zero".to_string(),
            ));
        }

        if self.rate_limit.refill_per_second() > self.rate_limit.capacity() {
            return Err(HotEngineError::Configuration(
                "rate limit refill_per_second must not exceed capacity".to_string(),
            ));
        }

        Ok(())
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();

        let _ = writeln!(out, "engine options");
        let _ = writeln!(
            out,
            "breaker: enabled={} failure_threshold={} success_threshold={} open_duration_ms={}",
            self.breaker.enabled,
            self.breaker.failure_threshold,
            self.breaker.success_threshold,
            self.breaker.open_duration.as_millis(),
        );
        let _ = writeln!(
            out,
            "retry: max_attempts={} base_delay_ms={} max_delay_ms={} multiplier={}",
            self.retry.max_attempts(),
            self.retry.base_delay().as_millis(),
            self.retry.max_delay().as_millis(),
            self.retry.multiplier(),
        );
        let _ = writeln!(
            out,
            "rate_limit: capacity={} refill_per_second={}",
            self.rate_limit.capacity(),
            self.rate_limit.refill_per_second(),
        );
        let _ = writeln!(
            out,
            "call_limits: max_function_name_len={} max_input_bytes={}",
            self.call_limits.max_function_name_len(),
            self.call_limits.max_input_bytes(),
        );
        let _ = writeln!(
            out,
            "health: degraded_failure_rate={:.3} failing_failure_rate={:.3} min_samples={}",
            self.health.degraded_failure_rate,
            self.health.failing_failure_rate,
            self.health.min_samples,
        );
        let _ = writeln!(out, "max_wasm_bytes: {}", self.max_wasm_bytes);

        out
    }
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            breaker: BreakerConfig::default(),
            retry: RetryPolicy::default(),
            rate_limit: RateLimit::default(),
            call_limits: CallLimits::default(),
            health: HealthThresholds::default(),
            max_wasm_bytes: DEFAULT_MAX_WASM_BYTES,
        }
    }
}
