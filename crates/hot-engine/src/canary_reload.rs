//! 灰度切换接入热更新：把 `reload_plugin` 的"健康检查通过即全量"改为
//! "健康检查通过 → 进入灰度 → 观察窗口内按比例分流 → 晋升或回退"。
//!
//! 本模块不修改 `PluginManager::reload_plugin`，而是在其外层编排：
//! 先按灰度策略决定本次是否放行候选版本，再记录候选版本的调用结果，
//! 由 `RolloutRegistry` 的指标驱动晋升或回退。

use std::sync::Arc;

use hot_engine_api::{HotEngineError, PluginId, Result};
use hot_engine_core::{PluginConfig, PluginManager, PluginManagerError};

use crate::rollout::{RolloutConfig, RolloutRegistry, RolloutSession, RolloutStage};

/// 灰度热更新编排器。
pub struct CanaryReloader {
    manager: Arc<PluginManager>,
    rollouts: Arc<RolloutRegistry>,
}

impl CanaryReloader {
    pub fn new(manager: Arc<PluginManager>, rollouts: Arc<RolloutRegistry>) -> Self {
        Self { manager, rollouts }
    }

    pub fn manager(&self) -> &Arc<PluginManager> {
        &self.manager
    }

    pub fn rollouts(&self) -> &Arc<RolloutRegistry> {
        &self.rollouts
    }

    /// 执行一次灰度热更新。
    ///
    /// 1. 校验插件标识与灰度配置。
    /// 2. 若已有进行中的灰度，拒绝重复发起。
    /// 3. 调用 `reload_plugin` 完成候选构建与健康检查。
    /// 4. 健康检查通过后开启灰度会话，候选版本进入分流。
    ///
    /// 健康检查失败时不会开启灰度，当前版本保持不变。
    pub async fn reload(
        &self,
        plugin_id: &PluginId,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
        rollout: RolloutConfig,
    ) -> Result<RolloutSession> {
        validate_plugin_id(plugin_id)?;

        if let Ok(existing) = self.rollouts.session(plugin_id) {
            if existing.stage.is_active() {
                return Err(HotEngineError::Configuration(format!(
                    "plugin '{}' already has an active rollout",
                    plugin_id
                )));
            }
        }

        self.manager
            .reload_plugin(config, health_check_function, health_check_input)
            .await
            .map_err(map_manager_error)?;

        self.rollouts.start(plugin_id, rollout)
    }

    /// 判断本次调用是否应走候选版本。
    pub fn should_use_candidate(&self, plugin_id: &PluginId) -> bool {
        self.rollouts.should_use_candidate(plugin_id)
    }

    /// 记录一次候选版本调用结果。
    pub fn record_candidate(&self, plugin_id: &PluginId, success: bool) {
        self.rollouts.record_candidate(plugin_id, success);
    }

    /// 按当前指标评估灰度：返回 `None` 表示继续观察。
    pub fn evaluate(&self, plugin_id: &PluginId) -> Result<Option<RolloutSession>> {
        self.rollouts.evaluate(plugin_id)
    }

    /// 手动晋升全量。
    pub fn promote(&self, plugin_id: &PluginId) -> Result<RolloutSession> {
        self.rollouts.promote(plugin_id)
    }

    /// 手动回退。
    pub fn rollback(&self, plugin_id: &PluginId) -> Result<RolloutSession> {
        self.rollouts.rollback(plugin_id)
    }

    /// 取灰度会话。
    pub fn session(&self, plugin_id: &PluginId) -> Result<RolloutSession> {
        self.rollouts.session(plugin_id)
    }

    /// 灰度是否仍在进行。
    pub fn is_rolling(&self, plugin_id: &PluginId) -> bool {
        self.rollouts
            .session(plugin_id)
            .map(|session| session.stage == RolloutStage::Rolling)
            .unwrap_or(false)
    }

    /// 结束灰度会话并清理记录。
    pub fn finish(&self, plugin_id: &PluginId) -> bool {
        self.rollouts.remove(plugin_id)
    }

    pub fn to_text(&self) -> String {
        self.rollouts.to_text()
    }
}

/// 校验插件标识可用于灰度。
pub fn validate_plugin_id(plugin_id: &PluginId) -> Result<()> {
    let value = plugin_id.as_str();

    if value.trim().is_empty() {
        return Err(HotEngineError::Configuration(
            "canary reload requires a non-empty plugin id".to_string(),
        ));
    }

    if value.len() > crate::canary::MAX_CANARY_PLUGIN_ID_LEN {
        return Err(HotEngineError::Configuration(format!(
            "canary reload plugin id must not exceed {} bytes",
            crate::canary::MAX_CANARY_PLUGIN_ID_LEN
        )));
    }

    Ok(())
}

fn map_manager_error(error: PluginManagerError) -> HotEngineError {
    HotEngineError::Configuration(format!("canary reload failed: {error}"))
}
