
use std::sync::Arc;

use hot_engine_api::{HotEngineError, PluginConfig};
use hot_engine_core::PluginManager;
use hot_engine_runtime::ExtismPluginRuntime;

/// Hot Engine 对外统一入口。
///
/// 负责组装 Core 和 Extism Runtime，
/// 为 Rust Consumer 提供插件管理能力。
pub struct HotEngine {
    manager: PluginManager,
}

impl HotEngine {
    /// 创建 Hot Engine 实例。
    pub fn new() -> Self {
        let runtime = Arc::new(ExtismPluginRuntime::new());
        let manager = PluginManager::new(runtime);

        Self { manager }
    }

    /// 加载 Wasm 插件。
    pub async fn load_plugin(
        &self,
        config: PluginConfig,
    ) -> Result<(), HotEngineError> {
        let config = to_core_config(config);

        self.manager
            .load_plugin(config)
            .await
            .map(|_| ())
            .map_err(|error| {
                HotEngineError::Runtime(error.to_string())
            })
    }

    /// 热更新 Wasm 插件。
    ///
    /// 新版本通过健康检查后才会替换当前版本。
    /// 健康检查失败时，旧版本继续提供服务。
    pub async fn reload_plugin(
        &self,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
    ) -> Result<(), HotEngineError> {
        let config = to_core_config(config);

        self.manager
            .reload_plugin(
                config,
                health_check_function,
                health_check_input,
            )
            .await
            .map(|_| ())
            .map_err(|error| {
                HotEngineError::Runtime(error.to_string())
            })
    }

    /// 卸载当前插件。
    ///
    /// 已经开始执行的请求可以继续完成。
    /// 此方法不等待 Worker OS 线程实际退出。
    pub async fn unload_plugin(
        &self,
    ) -> Result<(), HotEngineError> {
        self.manager
            .unload_plugin()
            .await
            .map_err(|error| {
                HotEngineError::Runtime(error.to_string())
            })
    }

    /// 调用当前插件中的函数。
    pub async fn call(
        &self,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, HotEngineError> {
        self.manager
            .call(function, input)
            .await
            .map_err(|error| {
                HotEngineError::Runtime(error.to_string())
            })
    }
}

impl Default for HotEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// 将公共 API 配置转换为 Core 内部配置。
fn to_core_config(
    config: PluginConfig,
) -> hot_engine_core::PluginConfig {
    hot_engine_core::PluginConfig {
        name: config.name,
        wasm_path: config.wasm_path,
    }
}

// 对 Consumer 暴露公共类型。
pub use hot_engine_api::{HotEngineError as Error, PluginConfig as Config};
