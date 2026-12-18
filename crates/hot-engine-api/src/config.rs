use std::path::PathBuf;

use crate::error::HotEngineError;
use crate::Result;

pub const MAX_PLUGIN_NAME_LEN: usize = 128;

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

    pub fn validate(&self) -> Result<()> {
        let name = self.name.trim();

        if name.is_empty() {
            return Err(HotEngineError::Configuration(
                "plugin name must not be empty".to_string(),
            ));
        }

        if name.chars().count() > MAX_PLUGIN_NAME_LEN {
            return Err(HotEngineError::Configuration(format!(
                "plugin name exceeds {MAX_PLUGIN_NAME_LEN} characters"
            )));
        }

        if name.chars().any(char::is_control) {
            return Err(HotEngineError::Configuration(
                "plugin name must not contain control characters".to_string(),
            ));
        }

        let path_text = self.wasm_path.to_string_lossy();

        if path_text.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "wasm path must not be empty".to_string(),
            ));
        }

        if self.wasm_path.file_name().is_none() {
            return Err(HotEngineError::Configuration(format!(
                "wasm path must point to a file: {path_text}"
            )));
        }

        match self.wasm_path.extension().and_then(|ext| ext.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("wasm") => Ok(()),
            Some(ext) => Err(HotEngineError::Configuration(format!(
                "wasm path must end with .wasm, found .{ext}: {path_text}"
            ))),
            None => Err(HotEngineError::Configuration(format!(
                "wasm path must end with .wasm: {path_text}"
            ))),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    pub fn normalized_name(&self) -> &str {
        self.name.trim()
    }
}
