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
    pub fn new(name: impl Into<String>, wasm_path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            wasm_path: wasm_path.into(),
        }
    }
}
