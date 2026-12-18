use std::sync::Arc;

use hot_engine_api::CallBudget;

use crate::{
    CallOutcome, Generation, GenerationManager, PluginConfig, PluginRuntime, SharedGeneration,
    WorkerHandle,
};

use super::PluginManagerError;

pub struct PluginManager {
    runtime: Arc<dyn PluginRuntime>,
    generations: GenerationManager,
}

impl PluginManager {
    pub fn new(runtime: Arc<dyn PluginRuntime>) -> Self {
        Self {
            runtime,
            generations: GenerationManager::new(),
        }
    }

    /// 创建一个尚未激活的候选 Generation。
    async fn create_generation(
        &self,
        config: PluginConfig,
    ) -> Result<SharedGeneration, PluginManagerError> {
        let worker = WorkerHandle::spawn(self.runtime.clone(), config.clone()).await?;

        let generation = Arc::new(Generation::new(config.name, worker));

        Ok(generation)
    }

    /// 首次加载插件。
    pub async fn load_plugin(
        &self,
        config: PluginConfig,
    ) -> Result<SharedGeneration, PluginManagerError> {
        let generation = self.create_generation(config).await?;

        self.generations
            .activate(generation.clone())
            .await
            .map_err(|state| PluginManagerError::Activation(format!("{:?}", state)))?;

        Ok(generation)
    }

    /// 热更新插件。
    ///
    /// 1. 创建候选 Generation。
    /// 2. 执行健康检查。
    /// 3. 健康检查成功后切换当前 Generation。
    ///
    /// 任何失败都不会主动替换当前 Generation。
    pub async fn reload_plugin(
        &self,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
    ) -> Result<SharedGeneration, PluginManagerError> {
        let plugin_name = config.name.clone();

        // 创建候选 Generation，不影响当前版本。
        let candidate = self.create_generation(config).await?;

        // 在候选版本上执行健康检查。
        candidate
            .worker()
            .call(health_check_function, health_check_input)
            .await
            .map_err(|error| {
                PluginManagerError::HealthCheck(format!("plugin '{}': {}", plugin_name, error))
            })?;

        // 健康检查成功后才正式切换。
        self.generations
            .activate(candidate.clone())
            .await
            .map_err(|state| {
                PluginManagerError::Activation(format!("plugin '{}': {:?}", plugin_name, state))
            })?;

        Ok(candidate)
    }

    /// 卸载当前插件。
    ///
    /// 当前 Generation 会被标记为 Retired 并从 Manager 中移除。
    /// 已经持有该 Generation 的在途请求可以继续执行。
    /// 最后一个引用释放后，Worker 会自动退出。
    pub async fn unload_plugin(&self) -> Result<(), PluginManagerError> {
        self.generations
            .clear()
            .await
            .ok_or(PluginManagerError::NotLoaded)?;

        Ok(())
    }

    /// 获取当前 Generation。
    pub async fn current(&self) -> Option<SharedGeneration> {
        self.generations.current().await
    }

    /// 调用当前插件。
    pub async fn call(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, PluginManagerError> {
        let generation = self
            .generations
            .current()
            .await
            .ok_or(PluginManagerError::NotLoaded)?;

        generation
            .worker()
            .call(function, input)
            .await
            .map_err(PluginManagerError::from)
    }

    /// 带执行预算调用当前插件。
    pub async fn call_with_budget(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<Vec<u8>, PluginManagerError> {
        let generation = self
            .generations
            .current()
            .await
            .ok_or(PluginManagerError::NotLoaded)?;

        generation
            .worker()
            .call_with_budget(function, input, budget)
            .await
            .map_err(PluginManagerError::from)
    }

    /// 带执行预算调用当前插件，并回传 fuel 消耗。
    pub async fn call_with_budget_measured(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<CallOutcome, PluginManagerError> {
        let generation = self
            .generations
            .current()
            .await
            .ok_or(PluginManagerError::NotLoaded)?;

        generation
            .worker()
            .call_with_budget_measured(function, input, budget)
            .await
            .map_err(PluginManagerError::from)
    }

    /// 当前 Worker 是否因连续超时被判定为不可继续使用。
    pub async fn is_poisoned(&self) -> bool {
        match self.generations.current().await {
            Some(generation) => generation.worker().is_poisoned(),
            None => false,
        }
    }

    /// 重建当前 Worker：用同一份配置重新加载插件。
    ///
    /// 仅在 Worker 被判定为 poisoned 时使用，重建后旧 Generation 被替换。
    pub async fn rebuild_plugin(
        &self,
        config: PluginConfig,
    ) -> Result<SharedGeneration, PluginManagerError> {
        let generation = self.create_generation(config).await?;

        self.generations
            .activate(generation.clone())
            .await
            .map_err(|state| PluginManagerError::Activation(format!("{:?}", state)))?;

        Ok(generation)
    }
}
