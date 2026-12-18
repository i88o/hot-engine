
use std::sync::Arc;

use hot_engine::{
    HotEngine as RustHotEngine,
    PluginConfig,
    PluginId,
};

use crate::error::FfiError;

/// UniFFI-facing HotEngine object.
///
/// 消费端通过该对象完成插件的加载、调用、热更新、卸载与查询。
/// 所有异步操作在内部 Tokio Runtime 上执行，并同步等待结果。
#[derive(uniffi::Object)]
pub struct HotEngine {
    inner: RustHotEngine,
    runtime: tokio::runtime::Runtime,
}

/// 输入校验：插件 ID 不允许为空或包含空白字符。
fn validate_plugin_id(plugin_id: &str) -> Result<(), FfiError> {
    if plugin_id.trim().is_empty() {
        return Err(FfiError::InvalidInput(
            "plugin_id must not be empty".to_string(),
        ));
    }

    if plugin_id.chars().any(char::is_whitespace) {
        return Err(FfiError::InvalidInput(format!(
            "plugin_id must not contain whitespace: '{plugin_id}'"
        )));
    }

    Ok(())
}

/// 输入校验：Wasm 路径不允许为空。
fn validate_wasm_path(wasm_path: &str) -> Result<(), FfiError> {
    if wasm_path.trim().is_empty() {
        return Err(FfiError::InvalidInput(
            "wasm_path must not be empty".to_string(),
        ));
    }

    Ok(())
}

#[uniffi::export]
impl HotEngine {
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, FfiError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|error| {
                FfiError::RuntimeInitialization(error.to_string())
            })?;

        Ok(Arc::new(Self {
            inner: RustHotEngine::new(),
            runtime,
        }))
    }

    /// 注册并加载插件。
    ///
    /// 同一插件 ID 重复加载会返回 `AlreadyExists`。
    pub fn load_plugin(
        &self,
        plugin_id: String,
        wasm_path: String,
    ) -> Result<(), FfiError> {
        validate_plugin_id(&plugin_id)?;
        validate_wasm_path(&wasm_path)?;

        let id = PluginId::new(plugin_id.clone());

        let config = PluginConfig::new(
            plugin_id,
            wasm_path,
        );

        self.runtime
            .block_on(
                self.inner.load_plugin(
                    id,
                    config,
                ),
            )
            .map_err(FfiError::from_engine)
    }

    /// 热更新指定插件。
    ///
    /// 1. 在新 Wasm 上执行健康检查函数；
    /// 2. 健康检查通过后原子切换；
    /// 3. 失败时保留旧版本继续服务。
    ///
    /// 目标插件必须已注册，否则返回 `NotFound`。
    pub fn reload_plugin(
        &self,
        plugin_id: String,
        wasm_path: String,
        health_check_function: String,
        health_check_input: Vec<u8>,
    ) -> Result<(), FfiError> {
        validate_plugin_id(&plugin_id)?;
        validate_wasm_path(&wasm_path)?;

        let id = PluginId::new(plugin_id.clone());

        let config = PluginConfig::new(
            plugin_id,
            wasm_path,
        );

        self.runtime
            .block_on(
                self.inner.reload_plugin(
                    &id,
                    config,
                    health_check_function,
                    health_check_input,
                ),
            )
            .map_err(FfiError::from_engine)
    }

    /// 调用指定插件的导出函数。
    pub fn call(
        &self,
        plugin_id: String,
        function: String,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, FfiError> {
        validate_plugin_id(&plugin_id)?;

        if function.trim().is_empty() {
            return Err(FfiError::InvalidInput(
                "function must not be empty".to_string(),
            ));
        }

        let id = PluginId::new(plugin_id);

        self.runtime
            .block_on(
                self.inner.call(
                    &id,
                    function,
                    input,
                ),
            )
            .map_err(FfiError::from_engine)
    }

    /// 卸载指定插件。
    ///
    /// 在途请求持有的旧 Generation 可以继续执行，引用归零后释放资源。
    pub fn unload_plugin(&self, plugin_id: String) -> Result<(), FfiError> {
        validate_plugin_id(&plugin_id)?;

        let id = PluginId::new(plugin_id);

        self.runtime
            .block_on(self.inner.unload_plugin(&id))
            .map_err(FfiError::from_engine)
    }

    /// 判断插件是否已注册。
    pub fn contains(&self, plugin_id: String) -> bool {
        let id = PluginId::new(plugin_id);
        self.runtime.block_on(self.inner.contains(&id))
    }

    /// 已注册插件数量。
    pub fn plugin_count(&self) -> u32 {
        let count = self.runtime.block_on(self.inner.len());
        u32::try_from(count).unwrap_or(u32::MAX)
    }
}
