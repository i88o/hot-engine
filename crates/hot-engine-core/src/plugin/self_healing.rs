//! Worker 自动重建：调用时发现 Worker 已被判定为 poisoned，自动重建一次再重试。
//!
//! 没有这层封装时，每个调用方都要自己判断 poisoned、自己触发重建，
//! 漏写一处就会让插件永久不可用。

use std::sync::Arc;

use hot_engine_api::CallBudget;

use crate::{
    CallOutcome, PluginConfig, PluginManager, PluginManagerError, PluginRuntime, SharedGeneration,
};

/// 自动重建策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RebuildPolicy {
    /// 单次调用最多尝试重建的次数。
    max_attempts: u32,
}

impl RebuildPolicy {
    /// 默认策略：最多重建一次。
    pub fn new() -> Self {
        Self { max_attempts: 1 }
    }

    /// 不重建，直接返回错误。
    pub fn disabled() -> Self {
        Self { max_attempts: 0 }
    }

    /// 设置最大重建次数。
    pub fn with_max_attempts(mut self, attempts: u32) -> Self {
        self.max_attempts = attempts;
        self
    }

    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }
}

impl Default for RebuildPolicy {
    fn default() -> Self {
        Self::new()
    }
}

/// 带自动重建能力的插件管理器。
///
/// 包装一个 [`PluginManager`]，在调用失败且 Worker 处于 poisoned 状态时
/// 自动重建 Worker 并重试一次。
pub struct SelfHealingManager {
    inner: Arc<PluginManager>,
    runtime: Arc<dyn PluginRuntime>,
    config: PluginConfig,
    policy: RebuildPolicy,
}

impl SelfHealingManager {
    /// 创建自愈管理器。
    pub fn new(
        runtime: Arc<dyn PluginRuntime>,
        config: PluginConfig,
        policy: RebuildPolicy,
    ) -> Self {
        Self {
            inner: Arc::new(PluginManager::new(runtime.clone())),
            runtime,
            config,
            policy,
        }
    }

    /// 加载插件。
    pub async fn load(&self) -> Result<SharedGeneration, PluginManagerError> {
        self.inner.load_plugin(self.config.clone()).await
    }

    /// 当前 Worker 是否处于 poisoned 状态。
    pub async fn is_poisoned(&self) -> bool {
        self.inner.is_poisoned().await
    }

    /// 当前生效的重建策略。
    pub fn policy(&self) -> RebuildPolicy {
        self.policy
    }

    /// 调用插件；Worker 被判定为 poisoned 时自动重建并重试。
    pub async fn call(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, PluginManagerError> {
        self.call_measured(function, input)
            .await
            .map(CallOutcome::into_output)
    }

    /// 带预算调用插件；Worker 被判定为 poisoned 时自动重建并重试。
    pub async fn call_with_budget(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<Vec<u8>, PluginManagerError> {
        self.call_with_budget_measured(function, input, budget)
            .await
            .map(CallOutcome::into_output)
    }

    /// 调用插件并回传 fuel 消耗，失败时按策略自动重建重试。
    pub async fn call_measured(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<CallOutcome, PluginManagerError> {
        let function = function.into();
        let mut attempt = 0;

        loop {
            let result = self
                .inner
                .call_with_budget_measured(&function, input.clone(), &CallBudget::new())
                .await;

            match result {
                Ok(outcome) => return Ok(outcome),
                Err(error) => {
                    if !self.should_rebuild(attempt).await {
                        return Err(error);
                    }

                    self.rebuild().await?;
                    attempt += 1;
                }
            }
        }
    }

    /// 带预算调用插件并回传 fuel 消耗，失败时按策略自动重建重试。
    pub async fn call_with_budget_measured(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<CallOutcome, PluginManagerError> {
        let function = function.into();
        let mut attempt = 0;

        loop {
            let result = self
                .inner
                .call_with_budget_measured(&function, input.clone(), budget)
                .await;

            match result {
                Ok(outcome) => return Ok(outcome),
                Err(error) => {
                    if !self.should_rebuild(attempt).await {
                        return Err(error);
                    }

                    self.rebuild().await?;
                    attempt += 1;
                }
            }
        }
    }

    /// 判断是否还能再重建一次。
    async fn should_rebuild(&self, attempt: u32) -> bool {
        attempt < self.policy.max_attempts() && self.inner.is_poisoned().await
    }

    /// 用同一份配置重建 Worker。
    async fn rebuild(&self) -> Result<(), PluginManagerError> {
        self.inner.rebuild_plugin(self.config.clone()).await?;

        Ok(())
    }

    /// 底层运行时。
    pub fn runtime(&self) -> &Arc<dyn PluginRuntime> {
        &self.runtime
    }
}
