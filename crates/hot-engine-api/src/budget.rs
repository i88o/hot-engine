//! Per-call execution budget: instruction (fuel) limit and wall-clock deadline.

use std::time::Duration;

use crate::{HotEngineError, Result};

/// 默认单次调用时长预算（毫秒），仅在显式启用预算时使用。
pub const DEFAULT_MAX_CALL_DURATION_MS: u64 = 30_000;

/// 单次调用的执行预算。
///
/// 两个维度互相独立：
/// - `max_fuel`：wasmi 指令计量上限，耗尽时解释器直接 trap，能中断死循环；
/// - `max_duration`：墙钟截止时间，超时后调用方立即返回错误。
///
/// 默认不限制（`unlimited`），保持既有行为不变。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallBudget {
    max_fuel: Option<u64>,
    max_duration: Option<Duration>,
}

impl CallBudget {
    /// 不限制执行量。
    pub fn new() -> Self {
        Self::default()
    }

    /// 不限制执行量（`new` 的语义化别名）。
    pub fn unlimited() -> Self {
        Self::default()
    }

    /// 设置 fuel 上限。
    pub fn with_fuel(mut self, fuel: u64) -> Result<Self> {
        if fuel == 0 {
            return Err(HotEngineError::Configuration(
                "call budget fuel must be greater than zero".to_string(),
            ));
        }

        self.max_fuel = Some(fuel);
        Ok(self)
    }

    /// 设置时长上限。
    pub fn with_duration(mut self, duration: Duration) -> Result<Self> {
        if duration.is_zero() {
            return Err(HotEngineError::Configuration(
                "call budget duration must be greater than zero".to_string(),
            ));
        }

        self.max_duration = Some(duration);
        Ok(self)
    }

    /// 便捷构造：毫秒级时长上限。
    pub fn with_duration_ms(self, millis: u64) -> Result<Self> {
        if millis == 0 {
            return Err(HotEngineError::Configuration(
                "call budget duration must be greater than zero".to_string(),
            ));
        }

        self.with_duration(Duration::from_millis(millis))
    }

    pub fn max_fuel(&self) -> Option<u64> {
        self.max_fuel
    }

    pub fn max_duration(&self) -> Option<Duration> {
        self.max_duration
    }

    pub fn has_fuel_limit(&self) -> bool {
        self.max_fuel.is_some()
    }

    pub fn has_duration_limit(&self) -> bool {
        self.max_duration.is_some()
    }

    pub fn is_unlimited(&self) -> bool {
        self.max_fuel.is_none() && self.max_duration.is_none()
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(fuel) = self.max_fuel {
            if fuel == 0 {
                return Err(HotEngineError::Configuration(
                    "call budget fuel must be greater than zero".to_string(),
                ));
            }
        }

        if let Some(duration) = self.max_duration {
            if duration.is_zero() {
                return Err(HotEngineError::Configuration(
                    "call budget duration must be greater than zero".to_string(),
                ));
            }
        }

        Ok(())
    }

    pub fn to_text(&self) -> String {
        let fuel = match self.max_fuel {
            Some(value) => format!("{value} instructions"),
            None => "unlimited".to_string(),
        };

        let duration = match self.max_duration {
            Some(value) => format!("{} ms", value.as_millis()),
            None => "unlimited".to_string(),
        };

        format!("call budget: fuel = {fuel}, duration = {duration}")
    }
}
