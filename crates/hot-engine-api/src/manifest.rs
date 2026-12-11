use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{HotEngineError, Result};

/// 当前支持的清单结构版本。
pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

/// 默认健康检查函数名。
pub const DEFAULT_HEALTH_CHECK_FUNCTION: &str = "health_check";

/// 默认版本函数名。
pub const DEFAULT_VERSION_FUNCTION: &str = "version";

/// 业务描述函数候选名。
///
/// 按顺序探测，兼容 Wasm 插件常见的命名风格：
///
/// 1. `BusinessDescription`（Extism PDK 导出名，PascalCase）
/// 2. `business_description`
/// 3. `business`
pub const DEFAULT_BUSINESS_FUNCTIONS: [&str; 3] =
    ["BusinessDescription", "business_description", "business"];

/// 插件更新模式。
///
/// 决定清单发生变化后，引擎是否会自动热更新该插件。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginMode {
    /// 已经注册过的插件。
    ///
    /// 清单中的业务版本或补丁版本发生变化时，自动热更新。
    #[default]
    Auto,

    /// 一次性导入的插件。
    ///
    /// 业务版本变化不会自动升级，必须由调用方显式声明升级；
    /// 但如果插件声明了 `allow_patch_hotfix = true`，
    /// 同业务版本的修复补丁仍然会自动热更新。
    OneTime,
}

impl PluginMode {
    /// 清单中的序列化名称。
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::OneTime => "one_time",
        }
    }
}

/// 插件健康检查配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HealthCheckSpec {
    /// 健康检查函数名。
    pub function: String,

    /// 健康检查输入（UTF-8 文本）。
    pub input: String,

    /// 期望输出（UTF-8 精确匹配，忽略首尾空白）。
    ///
    /// 为 `None` 时，只要函数调用成功即视为健康。
    pub expected: Option<String>,
}

impl Default for HealthCheckSpec {
    fn default() -> Self {
        Self {
            function: DEFAULT_HEALTH_CHECK_FUNCTION.to_string(),
            input: String::new(),
            expected: None,
        }
    }
}

impl HealthCheckSpec {
    /// 创建健康检查配置。
    pub fn new(function: impl Into<String>) -> Self {
        Self {
            function: function.into(),
            ..Self::default()
        }
    }

    /// 指定期望输出。
    pub fn with_expected(mut self, expected: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self
    }

    /// 健康检查输入字节。
    pub fn input_bytes(&self) -> Vec<u8> {
        self.input.as_bytes().to_vec()
    }
}

/// 单个插件的声明。
///
/// 对应客户端 JSON 清单 `plugins` 数组中的一项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginSpec {
    /// 插件 ID（清单内唯一）。
    pub id: String,

    /// Wasm 文件路径。
    ///
    /// 相对路径以清单文件所在目录为基准。
    pub wasm: PathBuf,

    /// 业务版本，例如 `1.2.0`。
    pub version: String,

    /// 补丁版本，例如 `1.2.0-hotfix1`。
    ///
    /// 为空时等同于 `version`。
    pub patch: String,

    /// 期望的业务标识。
    ///
    /// 加载后会与插件 `BusinessDescription` 的返回值校验。
    pub business: Option<String>,

    /// 业务描述函数名。
    ///
    /// 为空时按 [`DEFAULT_BUSINESS_FUNCTIONS`] 顺序探测。
    pub business_function: Option<String>,

    /// 更新模式。
    pub mode: PluginMode,

    /// 一次性导入的插件是否允许补丁热更新。
    pub allow_patch_hotfix: bool,

    /// 插件级健康检查配置。
    ///
    /// 为空时使用清单级默认配置。
    pub health_check: Option<HealthCheckSpec>,
}

impl Default for PluginSpec {
    fn default() -> Self {
        Self {
            id: String::new(),
            wasm: PathBuf::new(),
            version: String::new(),
            patch: String::new(),
            business: None,
            business_function: None,
            mode: PluginMode::Auto,
            allow_patch_hotfix: false,
            health_check: None,
        }
    }
}

impl PluginSpec {
    /// 创建最小插件声明。
    pub fn new(
        id: impl Into<String>,
        wasm: impl Into<PathBuf>,
        version: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            wasm: wasm.into(),
            version: version.into(),
            ..Self::default()
        }
    }

    /// 设置更新模式。
    pub fn with_mode(mut self, mode: PluginMode) -> Self {
        self.mode = mode;
        self
    }

    /// 允许补丁热更新。
    pub fn with_patch_hotfix(mut self) -> Self {
        self.allow_patch_hotfix = true;
        self
    }

    /// 声明业务标识。
    pub fn with_business(mut self, business: impl Into<String>) -> Self {
        self.business = Some(business.into());
        self
    }

    /// 指定业务描述函数名。
    pub fn with_business_function(mut self, function: impl Into<String>) -> Self {
        self.business_function = Some(function.into());
        self
    }

    /// 指定补丁版本。
    pub fn with_patch(mut self, patch: impl Into<String>) -> Self {
        self.patch = patch.into();
        self
    }

    /// 生效的补丁版本。
    pub fn effective_patch(&self) -> &str {
        let patch = self.patch.trim();

        if patch.is_empty() {
            self.version.trim()
        } else {
            patch
        }
    }

    /// 业务描述函数候选名。
    pub fn business_function_candidates(&self) -> Vec<String> {
        if let Some(function) = self
            .business_function
            .as_ref()
            .map(|function| function.trim())
            .filter(|function| !function.is_empty())
        {
            return vec![function.to_string()];
        }

        DEFAULT_BUSINESS_FUNCTIONS
            .iter()
            .map(|function| (*function).to_string())
            .collect()
    }

    /// 生效的健康检查配置。
    pub fn resolved_health_check(&self, default: &HealthCheckSpec) -> HealthCheckSpec {
        let mut health_check = self.health_check.clone().unwrap_or_else(|| default.clone());

        let function = health_check.function.trim();

        if function.is_empty() {
            health_check.function = DEFAULT_HEALTH_CHECK_FUNCTION.to_string();
        } else {
            health_check.function = function.to_string();
        }

        health_check
    }

    /// 校验插件声明。
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            return Err(HotEngineError::Manifest(
                "plugin id must not be empty".to_string(),
            ));
        }

        if self.wasm.as_os_str().is_empty() {
            return Err(HotEngineError::Manifest(format!(
                "plugin '{}': wasm path must not be empty",
                self.id
            )));
        }

        if self.version.trim().is_empty() {
            return Err(HotEngineError::Manifest(format!(
                "plugin '{}': version must not be empty",
                self.id
            )));
        }

        if let Some(business) = &self.business {
            if business.trim().is_empty() {
                return Err(HotEngineError::Manifest(format!(
                    "plugin '{}': business must not be blank",
                    self.id
                )));
            }
        }

        Ok(())
    }

    /// 以 `base` 为基准解析 Wasm 路径。
    pub fn resolved_wasm_path(&self, base: &Path) -> PathBuf {
        if self.wasm.is_absolute() {
            self.wasm.clone()
        } else {
            base.join(&self.wasm)
        }
    }
}

/// 客户端插件清单。
///
/// 一个清单描述一组插件，以及每个插件的更新模式：
///
/// - `auto`：注册过的插件，版本或补丁变化时自动热更新；
/// - `one_time`：一次性导入，业务版本变化必须显式声明；
///   声明 `allow_patch_hotfix = true` 后，同版本修复补丁仍会自动热更新。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginManifest {
    /// 清单结构版本。
    pub schema_version: u32,

    /// 清单级默认健康检查配置。
    pub health_check: HealthCheckSpec,

    /// 插件声明列表。
    pub plugins: Vec<PluginSpec>,
}

impl Default for PluginManifest {
    fn default() -> Self {
        Self {
            schema_version: MANIFEST_SCHEMA_VERSION,
            health_check: HealthCheckSpec::default(),
            plugins: Vec::new(),
        }
    }
}

impl PluginManifest {
    /// 创建空清单。
    pub fn new() -> Self {
        Self::default()
    }

    /// 追加插件声明。
    pub fn with_plugin(mut self, spec: PluginSpec) -> Self {
        self.plugins.push(spec);
        self
    }

    /// 从 JSON 文本解析清单。
    pub fn from_json(json: &str) -> Result<Self> {
        let manifest: Self = serde_json::from_str(json)
            .map_err(|error| HotEngineError::Manifest(format!("invalid manifest json: {error}")))?;

        manifest.validate()?;

        Ok(manifest)
    }

    /// 序列化为 JSON 文本。
    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|error| {
            HotEngineError::Manifest(format!("failed to encode manifest: {error}"))
        })
    }

    /// 按 ID 查找插件声明。
    pub fn plugin(&self, plugin_id: &str) -> Option<&PluginSpec> {
        self.plugins.iter().find(|spec| spec.id == plugin_id)
    }

    /// 校验清单。
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != MANIFEST_SCHEMA_VERSION {
            return Err(HotEngineError::Manifest(format!(
                "unsupported schema_version {} (expected {})",
                self.schema_version, MANIFEST_SCHEMA_VERSION
            )));
        }

        let mut ids = std::collections::HashSet::new();
        let mut businesses = std::collections::HashMap::new();

        for spec in &self.plugins {
            spec.validate()?;

            if !ids.insert(spec.id.clone()) {
                return Err(HotEngineError::Manifest(format!(
                    "duplicate plugin id: {}",
                    spec.id
                )));
            }

            if let Some(business) = spec
                .business
                .as_ref()
                .map(|business| business.trim())
                .filter(|business| !business.is_empty())
            {
                if let Some(existing) = businesses.insert(business.to_string(), spec.id.clone()) {
                    return Err(HotEngineError::BusinessConflict(format!(
                        "business '{}' is declared by both '{}' and '{}'",
                        business, existing, spec.id
                    )));
                }
            }
        }

        Ok(())
    }
}
