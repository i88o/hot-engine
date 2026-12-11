use std::path::PathBuf;

use hot_engine_api::{PluginMode, PluginSpec};

/// 已注册插件的版本记录。
///
/// 记录用于判断清单变化后应该升级、补丁热更还是跳过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRecord {
    /// 插件 ID。
    pub id: String,

    /// 当前生效的 Wasm 路径。
    pub wasm_path: PathBuf,

    /// 当前业务版本。
    pub version: String,

    /// 当前补丁版本。
    pub patch: String,

    /// 当前业务标识。
    pub business: Option<String>,

    /// 注册时的更新模式。
    pub mode: PluginMode,
}

impl PluginRecord {
    /// 根据清单声明创建记录。
    pub fn from_spec(spec: &PluginSpec, wasm_path: PathBuf, business: Option<String>) -> Self {
        Self {
            id: spec.id.clone(),
            wasm_path,
            version: spec.version.trim().to_string(),
            patch: spec.effective_patch().trim().to_string(),
            business,
            mode: spec.mode,
        }
    }

    /// 未声明版本的记录。
    ///
    /// 通过 `load_plugin` 直接加载的插件没有清单版本信息，
    /// 首次出现在清单中时会执行一次热更新以补齐记录。
    pub fn unversioned(
        id: impl Into<String>,
        wasm_path: PathBuf,
        business: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            wasm_path,
            version: String::new(),
            patch: String::new(),
            business,
            mode: PluginMode::Auto,
        }
    }

    /// 是否已经声明过版本。
    pub fn is_versioned(&self) -> bool {
        !self.version.trim().is_empty()
    }
}
