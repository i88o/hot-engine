
use std::path::PathBuf;

/// Wasm 插件配置。
#[derive(Debug, Clone)]
pub struct PluginConfig {
    /// 插件名称。
    pub name: String,

    /// Wasm 文件路径。
    pub wasm_path: PathBuf,
}

impl PluginConfig {
    pub fn new(
        name: impl Into<String>,
        wasm_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            name: name.into(),
            wasm_path: wasm_path.into(),
        }
    }
}

/// Hot Engine 对外错误类型。
#[derive(Debug, thiserror::Error)]
pub enum HotEngineError {
    #[error("plugin error: {0}")]
    Plugin(String),

    #[error("runtime error: {0}")]
    Runtime(String),

    #[error("internal error: {0}")]
    Internal(String),
}
