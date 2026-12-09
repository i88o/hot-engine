
use std::sync::Arc;

use hot_engine::{
    HotEngine as RustHotEngine,
    PluginConfig,
    PluginId,
};

use crate::error::FfiError;

/// UniFFI-facing HotEngine object.
#[derive(uniffi::Object)]
pub struct HotEngine {
    inner: RustHotEngine,
    runtime: tokio::runtime::Runtime,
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

    pub fn load_plugin(
        &self,
        plugin_id: String,
        wasm_path: String,
    ) -> Result<(), FfiError> {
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
            .map_err(|error| FfiError::Engine(error.to_string()))
    }

    pub fn reload_plugin(
        &self,
        plugin_id: String,
        wasm_path: String,
        health_check_function: String,
        health_check_input: Vec<u8>,
    ) -> Result<(), FfiError> {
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
            .map_err(|error| FfiError::Engine(error.to_string()))
    }

    pub fn call(
        &self,
        plugin_id: String,
        function: String,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, FfiError> {
        let id = PluginId::new(plugin_id);

        self.runtime
            .block_on(
                self.inner.call(
                    &id,
                    function,
                    input,
                ),
            )
            .map_err(|error| FfiError::Engine(error.to_string()))
    }
}
