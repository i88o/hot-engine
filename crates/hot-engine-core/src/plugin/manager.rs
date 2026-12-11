use std::sync::Arc;

use crate::{
    Generation, GenerationManager, PluginConfig, PluginRuntime, SharedGeneration, WorkerHandle,
};

use super::{BusinessProbe, HealthCheckRequest, PluginManagerError};

/// 已经完成加载与校验、但尚未激活的候选 Generation。
///
/// 清单更新采用两阶段流程：
///
/// 1. [`PluginManager::prepare`]：加载新版本、执行健康检查、探测业务标识；
/// 2. [`PluginManager::commit`]：健康检查与业务校验都通过后才切换版本。
///
/// 失败时 `PreparedGeneration` 被丢弃，Worker 线程随之退出，旧版本不受影响。
pub struct PreparedGeneration {
    plugin_name: String,
    generation: SharedGeneration,
    business: Option<String>,
}

impl PreparedGeneration {
    /// 插件名称。
    pub fn plugin_name(&self) -> &str {
        &self.plugin_name
    }

    /// 候选 Generation。
    pub fn generation(&self) -> &SharedGeneration {
        &self.generation
    }

    /// 探测到的业务标识。
    pub fn business(&self) -> Option<&str> {
        self.business.as_deref()
    }
}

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

    /// 创建候选 Generation，可选执行健康检查与业务探测。
    ///
    /// 候选 Generation 尚未激活，不会影响当前版本。
    pub async fn prepare(
        &self,
        config: PluginConfig,
        health_check: Option<&HealthCheckRequest>,
        business_probe: &BusinessProbe,
    ) -> Result<PreparedGeneration, PluginManagerError> {
        let plugin_name = config.name.clone();

        let worker = WorkerHandle::spawn(self.runtime.clone(), config).await?;

        let generation = Arc::new(Generation::new(plugin_name.clone(), worker));

        // 健康检查在候选版本上执行。
        if let Some(request) = health_check {
            run_health_check(&generation, request).await?;
        }

        // 业务标识同样在候选版本上探测。
        let business = probe_business(&generation, business_probe).await;

        Ok(PreparedGeneration {
            plugin_name,
            generation,
            business,
        })
    }

    /// 激活候选 Generation，并退役旧版本。
    pub async fn commit(
        &self,
        prepared: PreparedGeneration,
    ) -> Result<SharedGeneration, PluginManagerError> {
        let PreparedGeneration {
            plugin_name,
            generation,
            ..
        } = prepared;

        self.generations
            .activate(generation.clone())
            .await
            .map_err(|state| {
                PluginManagerError::Activation(format!("plugin '{}': {:?}", plugin_name, state))
            })?;

        Ok(generation)
    }

    /// 首次加载插件。
    pub async fn load_plugin(
        &self,
        config: PluginConfig,
    ) -> Result<SharedGeneration, PluginManagerError> {
        let prepared = self
            .prepare(config, None, &BusinessProbe::disabled())
            .await?;

        self.commit(prepared).await
    }

    /// 热更新插件。
    ///
    /// 1. 创建候选 Generation。
    /// 2. 在候选版本上执行健康检查。
    /// 3. 健康检查成功后切换当前 Generation。
    ///
    /// 任何失败都不会替换当前 Generation。
    pub async fn reload_plugin(
        &self,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
    ) -> Result<SharedGeneration, PluginManagerError> {
        let request = HealthCheckRequest::new(health_check_function, health_check_input);

        let prepared = self
            .prepare(config, Some(&request), &BusinessProbe::disabled())
            .await?;

        self.commit(prepared).await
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
}

// --------------------------------------------------
// Helpers
// --------------------------------------------------

/// 在候选 Generation 上执行健康检查。
async fn run_health_check(
    generation: &SharedGeneration,
    request: &HealthCheckRequest,
) -> Result<(), PluginManagerError> {
    let output = generation
        .worker()
        .call(request.function.clone(), request.input.clone())
        .await
        .map_err(|error| {
            PluginManagerError::HealthCheck(format!(
                "plugin '{}': function '{}' failed: {}",
                generation.plugin_name(),
                request.function,
                error
            ))
        })?;

    if let Some(expected) = &request.expected {
        let actual = String::from_utf8_lossy(&output);
        let actual = actual.trim();
        let expected = expected.trim();

        if actual != expected {
            return Err(PluginManagerError::HealthCheck(format!(
                "plugin '{}': health check mismatch: expected '{}', got '{}'",
                generation.plugin_name(),
                expected,
                actual
            )));
        }
    }

    Ok(())
}

/// 在候选 Generation 上探测业务标识。
///
/// 探测是尽力而为的：函数不存在或插件报错都会被跳过，
/// 只有声明了业务标识的插件才要求探测成功。
async fn probe_business(generation: &SharedGeneration, probe: &BusinessProbe) -> Option<String> {
    for function in probe.candidates() {
        let Ok(output) = generation.worker().call(function.clone(), Vec::new()).await else {
            continue;
        };

        let Ok(text) = String::from_utf8(output) else {
            continue;
        };

        let text = text.trim();

        if !text.is_empty() {
            return Some(text.to_string());
        }
    }

    None
}
