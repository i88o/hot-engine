//! 灰度切换：把热更新从"健康检查通过即全量"改为"先导部分流量再全量"。
//!
//! 健康检查只能证明新版本能跑通一次调用，证明不了真实流量下的稳定性。
//! 本模块维护每个插件的灰度阶段，按稳定哈希把调用分流到候选版本或当前版本，
//! 观察窗口内失败率超阈值即自动回退。

use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};

use hot_engine_api::{HotEngineError, PluginId, Result};

use crate::canary::CanaryPolicy;

/// 默认灰度流量比例。
pub const DEFAULT_ROLLOUT_PERCENT: u8 = 5;

/// 默认观察窗口。
pub const DEFAULT_OBSERVATION_WINDOW: Duration = Duration::from_secs(60);

/// 默认回退失败率阈值。
pub const DEFAULT_ROLLBACK_FAILURE_RATE: f64 = 0.2;

/// 灰度阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RolloutStage {
    /// 未启用灰度，全部流量走当前版本。
    Idle,
    /// 灰度中，按比例分流到候选版本。
    Rolling,
    /// 已全量切换到候选版本。
    Promoted,
    /// 已回退到原版本。
    RolledBack,
}

impl RolloutStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Rolling => "rolling",
            Self::Promoted => "promoted",
            Self::RolledBack => "rolled_back",
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self, Self::Rolling)
    }
}

/// 灰度配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RolloutConfig {
    percent: u8,
    window: Duration,
    rollback_failure_rate: f64,
    min_samples: u64,
}

impl RolloutConfig {
    pub fn new(percent: u8) -> Result<Self> {
        if percent > 100 {
            return Err(HotEngineError::Configuration(
                "rollout percent must be within 0..=100".to_string(),
            ));
        }

        Ok(Self {
            percent,
            window: DEFAULT_OBSERVATION_WINDOW,
            rollback_failure_rate: DEFAULT_ROLLBACK_FAILURE_RATE,
            min_samples: 10,
        })
    }

    pub fn with_window(mut self, window: Duration) -> Result<Self> {
        if window.is_zero() {
            return Err(HotEngineError::Configuration(
                "rollout observation window must be greater than zero".to_string(),
            ));
        }

        self.window = window;
        Ok(self)
    }

    pub fn with_rollback_failure_rate(mut self, rate: f64) -> Result<Self> {
        if !rate.is_finite() || !(0.0..=1.0).contains(&rate) {
            return Err(HotEngineError::Configuration(
                "rollout rollback failure rate must be within 0.0..=1.0".to_string(),
            ));
        }

        self.rollback_failure_rate = rate;
        Ok(self)
    }

    pub fn with_min_samples(mut self, samples: u64) -> Self {
        self.min_samples = samples;
        self
    }

    pub fn percent(&self) -> u8 {
        self.percent
    }

    pub fn window(&self) -> Duration {
        self.window
    }

    pub fn rollback_failure_rate(&self) -> f64 {
        self.rollback_failure_rate
    }

    pub fn min_samples(&self) -> u64 {
        self.min_samples
    }
}

impl Default for RolloutConfig {
    fn default() -> Self {
        Self {
            percent: DEFAULT_ROLLOUT_PERCENT,
            window: DEFAULT_OBSERVATION_WINDOW,
            rollback_failure_rate: DEFAULT_ROLLBACK_FAILURE_RATE,
            min_samples: 10,
        }
    }
}

/// 一次灰度会话。
#[derive(Debug, Clone)]
pub struct RolloutSession {
    pub plugin_id: String,
    pub stage: RolloutStage,
    pub config: RolloutConfig,
    pub started_at: Instant,
    pub candidate_calls: u64,
    pub candidate_failures: u64,
}

impl RolloutSession {
    /// 候选版本当前失败率。
    pub fn candidate_failure_rate(&self) -> f64 {
        if self.candidate_calls == 0 {
            0.0
        } else {
            self.candidate_failures as f64 / self.candidate_calls as f64
        }
    }

    /// 观察窗口是否已结束。
    pub fn window_elapsed(&self) -> bool {
        self.started_at.elapsed() >= self.config.window()
    }

    /// 是否应自动回退：样本足够且失败率超阈值。
    pub fn should_rollback(&self) -> bool {
        self.candidate_calls >= self.config.min_samples()
            && self.candidate_failure_rate() > self.config.rollback_failure_rate()
    }

    /// 是否可晋升全量：窗口结束、样本足够且失败率未超阈值。
    pub fn can_promote(&self) -> bool {
        self.window_elapsed()
            && self.candidate_calls >= self.config.min_samples()
            && self.candidate_failure_rate() <= self.config.rollback_failure_rate()
    }

    pub fn to_text(&self) -> String {
        format!(
            "plugin '{}': stage={} percent={} candidate_calls={} candidate_failures={} failure_rate={:.3}",
            self.plugin_id,
            self.stage.as_str(),
            self.config.percent(),
            self.candidate_calls,
            self.candidate_failures,
            self.candidate_failure_rate()
        )
    }
}

/// 灰度会话表。
pub struct RolloutRegistry {
    sessions: RwLock<HashMap<PluginId, RolloutSession>>,
}

impl RolloutRegistry {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
        }
    }

    /// 开始一次灰度。
    pub fn start(&self, plugin_id: &PluginId, config: RolloutConfig) -> Result<RolloutSession> {
        let mut sessions = self
            .sessions
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(existing) = sessions.get(plugin_id) {
            if existing.stage.is_active() {
                return Err(HotEngineError::Configuration(format!(
                    "plugin '{}' already has an active rollout",
                    plugin_id
                )));
            }
        }

        let session = RolloutSession {
            plugin_id: plugin_id.as_str().to_string(),
            stage: RolloutStage::Rolling,
            config,
            started_at: Instant::now(),
            candidate_calls: 0,
            candidate_failures: 0,
        };

        sessions.insert(plugin_id.clone(), session.clone());

        Ok(session)
    }

    /// 判断本次调用是否应走候选版本。
    ///
    /// 未处于灰度阶段时一律返回 `false`，即全部走当前版本。
    pub fn should_use_candidate(&self, plugin_id: &PluginId) -> bool {
        let sessions = self
            .sessions
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let session = match sessions.get(plugin_id) {
            Some(session) if session.stage.is_active() => session,
            _ => return false,
        };

        let policy = match CanaryPolicy::new(session.config.percent()) {
            Ok(policy) => policy,
            Err(_) => return false,
        };

        policy.admits(plugin_id.as_str())
    }

    /// 记录一次候选版本调用结果。
    pub fn record_candidate(&self, plugin_id: &PluginId, success: bool) {
        let mut sessions = self
            .sessions
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(session) = sessions.get_mut(plugin_id) {
            session.candidate_calls += 1;

            if !success {
                session.candidate_failures += 1;
            }
        }
    }

    /// 晋升全量。
    pub fn promote(&self, plugin_id: &PluginId) -> Result<RolloutSession> {
        self.transition(plugin_id, RolloutStage::Promoted)
    }

    /// 回退到原版本。
    pub fn rollback(&self, plugin_id: &PluginId) -> Result<RolloutSession> {
        self.transition(plugin_id, RolloutStage::RolledBack)
    }

    /// 按当前指标自动决定晋升或回退。
    ///
    /// 返回 `None` 表示观察尚未结束，保持灰度中。
    pub fn evaluate(&self, plugin_id: &PluginId) -> Result<Option<RolloutSession>> {
        let session = self.session(plugin_id)?;

        if !session.stage.is_active() {
            return Ok(Some(session));
        }

        if session.should_rollback() {
            return self.rollback(plugin_id).map(Some);
        }

        if session.can_promote() {
            return self.promote(plugin_id).map(Some);
        }

        Ok(None)
    }

    /// 取灰度会话。
    pub fn session(&self, plugin_id: &PluginId) -> Result<RolloutSession> {
        self.sessions
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .cloned()
            .ok_or_else(|| HotEngineError::NotFound(plugin_id.as_str().to_string()))
    }

    /// 移除灰度会话。
    pub fn remove(&self, plugin_id: &PluginId) -> bool {
        let mut sessions = self
            .sessions
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        sessions.remove(plugin_id).is_some()
    }

    pub fn tracked_plugins(&self) -> usize {
        self.sessions
            .read()
            .map(|sessions| sessions.len())
            .unwrap_or_default()
    }

    pub fn to_text(&self) -> String {
        let sessions = self
            .sessions
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if sessions.is_empty() {
            return "rollout: no sessions".to_string();
        }

        let mut lines: Vec<String> = sessions
            .values()
            .map(RolloutSession::to_text)
            .collect();

        lines.sort();

        lines.join("\n")
    }

    fn transition(
        &self,
        plugin_id: &PluginId,
        stage: RolloutStage,
    ) -> Result<RolloutSession> {
        let mut sessions = self
            .sessions
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let session = sessions
            .get_mut(plugin_id)
            .ok_or_else(|| HotEngineError::NotFound(plugin_id.as_str().to_string()))?;

        session.stage = stage;

        Ok(session.clone())
    }
}

impl Default for RolloutRegistry {
    fn default() -> Self {
        Self::new()
    }
}
