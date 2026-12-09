
use std::sync::Arc;

use crate::{
    Generation,
    GenerationManager,
    PluginConfig,
    PluginRuntime,
    RuntimeError,
    SharedGeneration,
    WorkerHandle,
};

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
    ) -> Result<SharedGeneration, RuntimeError> {
        let worker = WorkerHandle::spawn(
            self.runtime.clone(),
            config.clone(),
        )
        .await?;

        let generation = Arc::new(
            Generation::new(config.name, worker),
        );

        Ok(generation)
    }

    /// 首次加载插件。
    pub async fn load_plugin(
        &self,
        config: PluginConfig,
    ) -> Result<SharedGeneration, RuntimeError> {
        let generation = self.create_generation(config).await?;

        self.generations
            .activate(generation.clone())
            .await
            .map_err(|state| {
                RuntimeError::new(format!(
                    "failed to activate generation: {:?}",
                    state
                ))
            })?;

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
    ) -> Result<SharedGeneration, RuntimeError> {
        let plugin_name = config.name.clone();

        // 创建候选 Generation，不影响当前版本。
        let candidate = self.create_generation(config).await?;

        // 在候选版本上执行健康检查。
        candidate
            .worker()
            .call(
                health_check_function,
                health_check_input,
            )
            .await
            .map_err(|error| {
                RuntimeError::new(format!(
                    "plugin '{}' health check failed: {}",
                    plugin_name,
                    error
                ))
            })?;

        // 健康检查成功后才正式切换。
        self.generations
            .activate(candidate.clone())
            .await
            .map_err(|state| {
                RuntimeError::new(format!(
                    "plugin '{}' activation failed: {:?}",
                    plugin_name,
                    state
                ))
            })?;

        Ok(candidate)
    }

    /// 卸载当前插件。
    ///
    /// 当前 Generation 会被标记为 Retired 并从 Manager 中移除。
    /// 已经持有该 Generation 的在途请求可以继续执行。
    /// 最后一个引用释放后，Worker 会自动退出。
    pub async fn unload_plugin(
        &self,
    ) -> Result<(), RuntimeError> {
        self.generations
            .clear()
            .await
            .ok_or_else(|| {
                RuntimeError::new(
                    "plugin is not loaded or failed to unload",
                )
            })?;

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
    ) -> Result<Vec<u8>, RuntimeError> {
        let generation = self
            .generations
            .current()
            .await
            .ok_or_else(|| {
                RuntimeError::new("plugin is not loaded")
            })?;

        generation
            .worker()
            .call(function, input)
            .await
    }
}
