use extism::{Manifest, Plugin, Wasm};

use hot_engine_core::{
    PluginConfig,
    PluginRuntime,
    PluginWorker,
    RuntimeError,
};

use crate::worker::ExtismPluginWorker;

/// Extism Runtime 工厂。
pub struct ExtismPluginRuntime;

impl ExtismPluginRuntime {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ExtismPluginRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginRuntime for ExtismPluginRuntime {
    fn create_worker(
        &self,
        config: &PluginConfig,
    ) -> Result<Box<dyn PluginWorker>, RuntimeError> {
        // 加载本地 Wasm 文件。
        let wasm = Wasm::file(&config.wasm_path);

        // 创建 Extism Manifest。
        let manifest = Manifest::new([wasm]);

        // 创建 Extism Plugin。
        // 当前 MVP 不启用 WASI。
        let plugin = Plugin::new(
            &manifest,
            [],
            false,
        )
        .map_err(|error| {
            RuntimeError::new(format!(
                "failed to load Extism plugin '{}': {}",
                config.name,
                error
            ))
        })?;

        Ok(Box::new(
            ExtismPluginWorker::new(plugin),
        ))
    }
}