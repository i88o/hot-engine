#![doc = "Hot Engine: a Rust library for managing multiple WebAssembly plugins with hot reload support."]

use std::sync::Arc;

use hot_engine_core::{PluginManagerError, PluginRegistry, PluginRegistryError};
use hot_engine_runtime::ExtismPluginRuntime;

// --------------------------------------------------
// Public API
// --------------------------------------------------

pub use hot_engine_api::{HotEngineError, PluginConfig, PluginId, Result};

// --------------------------------------------------
// HotEngine
// --------------------------------------------------

/// Hot Engine 对外统一入口。
///
/// 一个 HotEngine 可以管理多个独立插件。
///
/// 每个插件拥有独立的 Generation 生命周期，支持：
///
/// - 插件加载
/// - 插件函数调用
/// - 插件热更新
/// - 插件卸载
///
/// # Example
///
/// ```no_run
/// use hot_engine::{HotEngine, PluginConfig, PluginId};
///
/// # async fn example() -> hot_engine::Result<()> {
/// let engine = HotEngine::new();
///
/// let plugin_id = PluginId::new("plugin-a");
///
/// let config = PluginConfig::new(
///     "plugin-a",
///     "plugin.wasm",
/// );
///
/// engine.load_plugin(plugin_id.clone(), config).await?;
///
/// let output = engine
///     .call(&plugin_id, "health_check", vec![])
///     .await?;
///
/// println!("{:?}", output);
/// # Ok(())
/// # }
/// ```
pub struct HotEngine {
    registry: PluginRegistry,
}

impl HotEngine {
    /// 创建 HotEngine。
    pub fn new() -> Self {
        let runtime = Arc::new(ExtismPluginRuntime::new());
        let registry = PluginRegistry::new(runtime);

        Self { registry }
    }

    /// 注册并加载插件。
    pub async fn load_plugin(&self, plugin_id: PluginId, config: PluginConfig) -> Result<()> {
        self.registry
            .load_plugin(plugin_id, config)
            .await
            .map_err(map_registry_error)
    }

    /// 热更新指定插件。
    pub async fn reload_plugin(
        &self,
        plugin_id: &PluginId,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
    ) -> Result<()> {
        self.registry
            .reload_plugin(plugin_id, config, health_check_function, health_check_input)
            .await
            .map_err(map_registry_error)
    }

    /// 卸载指定插件。
    pub async fn unload_plugin(&self, plugin_id: &PluginId) -> Result<()> {
        self.registry
            .unload_plugin(plugin_id)
            .await
            .map_err(map_registry_error)
    }

    /// 调用指定插件的函数。
    pub async fn call(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>> {
        self.registry
            .call(plugin_id, function, input)
            .await
            .map_err(map_registry_error)
    }

    /// 判断插件是否已注册。
    pub async fn contains(&self, plugin_id: &PluginId) -> bool {
        self.registry.contains(plugin_id).await
    }

    /// 获取已注册插件数量。
    pub async fn len(&self) -> usize {
        self.registry.len().await
    }

    /// 判断是否没有注册插件。
    pub async fn is_empty(&self) -> bool {
        self.registry.is_empty().await
    }
}

impl Default for HotEngine {
    fn default() -> Self {
        Self::new()
    }
}

// --------------------------------------------------
// Error Mapping
// --------------------------------------------------

/// 将 Registry 错误映射为公共 API 错误。
fn map_registry_error(error: PluginRegistryError) -> HotEngineError {
    match error {
        PluginRegistryError::AlreadyExists(plugin_id) => HotEngineError::AlreadyExists(plugin_id),

        PluginRegistryError::NotFound(plugin_id) => HotEngineError::NotFound(plugin_id),

        PluginRegistryError::PluginManager(error) => map_plugin_error(error),
    }
}

/// 将 PluginManager 错误映射为公共 API 错误。
fn map_plugin_error(error: PluginManagerError) -> HotEngineError {
    match error {
        PluginManagerError::Runtime(error) => HotEngineError::Runtime(error.to_string()),

        PluginManagerError::HealthCheck(message) => HotEngineError::HealthCheck(message),

        PluginManagerError::Activation(message) => HotEngineError::Internal(message),

        PluginManagerError::NotLoaded => {
            HotEngineError::NotLoaded("plugin has no active generation".to_string())
        }

        PluginManagerError::Unload(message) => HotEngineError::Unload(message),
    }
}
