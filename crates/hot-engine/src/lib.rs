#![doc = "Hot Engine: a Rust library for managing multiple WebAssembly plugins with hot reload support."]

use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use hot_engine_core::{PluginManagerError, PluginRegistry, PluginRegistryError};
use hot_engine_runtime::ExtismPluginRuntime;

// --------------------------------------------------
// Public API
// --------------------------------------------------

pub use hot_engine_api::{
    HealthCheckSpec, HotEngineError, PluginConfig, PluginId, PluginManifest, PluginMode,
    PluginSpec, Result,
};

pub use hot_engine_core::{
    ManifestApplyReport, PluginApplyReport, PluginOutcome, PluginRecord, PluginUpdatePlan,
    UpdateReason,
};

mod protobuf;
mod protocol;

pub use protobuf::{
    decode_grpc_frame, decode_request, decode_response, encode_grpc_frame, encode_request,
    encode_response,
};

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

    // --------------------------------------------------
    // Manifest / Policy
    // --------------------------------------------------

    /// 应用插件清单。
    ///
    /// - `auto` 插件：版本或补丁变化时自动热更新；
    /// - `one_time` 插件：业务版本变化不会自动升级；
    /// - `one_time` + `allow_patch_hotfix`：同版本的修复补丁仍会自动热更新。
    ///
    /// 单个插件失败不会中断整个清单，失败信息记录在报告中。
    pub async fn apply_manifest(&self, manifest: &PluginManifest) -> Result<ManifestApplyReport> {
        self.registry
            .apply_manifest(manifest)
            .await
            .map_err(map_registry_error)
    }

    /// 解析并应用 JSON 清单，返回 JSON 报告。
    pub async fn apply_manifest_json(&self, manifest_json: &str) -> Result<String> {
        let manifest = PluginManifest::from_json(manifest_json)?;

        let report = self.apply_manifest(&manifest).await?;

        Ok(report_to_json(&report).to_string())
    }

    /// 从文件读取清单并应用。
    ///
    /// 清单中的相对 Wasm 路径以清单文件所在目录为基准。
    pub async fn apply_manifest_file(&self, path: impl AsRef<Path>) -> Result<String> {
        let path = path.as_ref();

        let json = std::fs::read_to_string(path).map_err(|error| {
            HotEngineError::Manifest(format!(
                "failed to read manifest '{}': {error}",
                path.display()
            ))
        })?;

        let mut manifest = PluginManifest::from_json(&json)?;

        if let Some(base) = path.parent() {
            for spec in &mut manifest.plugins {
                if !spec.wasm.is_absolute() {
                    spec.wasm = base.join(&spec.wasm);
                }
            }
        }

        let report = self.apply_manifest(&manifest).await?;

        Ok(report_to_json(&report).to_string())
    }

    /// 首次声明并加载一个插件。
    ///
    /// 一次性导入（`one_time`）的插件同样通过该入口加载，
    /// 之后的业务版本升级必须显式调用 [`Self::upgrade_plugin`]。
    pub async fn declare_plugin(&self, spec: &PluginSpec) -> Result<()> {
        self.registry
            .declare_plugin(spec)
            .await
            .map_err(map_registry_error)
    }

    /// 显式声明一次性导入插件的升级。
    pub async fn upgrade_plugin(&self, spec: &PluginSpec) -> Result<PluginOutcome> {
        self.registry
            .upgrade_plugin(spec)
            .await
            .map_err(map_registry_error)
    }

    // --------------------------------------------------
    // Business Routing
    // --------------------------------------------------

    /// 获取插件业务标识。
    pub async fn business_of(&self, plugin_id: &PluginId) -> Option<String> {
        self.registry.business_of(plugin_id).await
    }

    /// 按业务标识查找插件 ID。
    pub async fn plugin_for_business(&self, business: &str) -> Option<PluginId> {
        self.registry.plugin_for_business(business).await
    }

    /// 按业务标识调用插件。
    pub async fn call_by_business(
        &self,
        business: &str,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>> {
        self.registry
            .call_by_business(business, function, input)
            .await
            .map_err(map_registry_error)
    }

    /// 插件列表快照（按插件 ID 排序）。
    pub async fn plugins(&self) -> Vec<(PluginId, PluginRecord)> {
        self.registry.snapshot().await
    }

    /// 获取指定插件的版本记录。
    pub async fn record_of(&self, plugin_id: &PluginId) -> Option<PluginRecord> {
        self.registry.record_of(plugin_id).await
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

        PluginRegistryError::Configuration(message) => HotEngineError::Configuration(message),

        PluginRegistryError::BusinessNotFound(business) => {
            HotEngineError::BusinessNotFound(business)
        }

        PluginRegistryError::BusinessConflict(message) => HotEngineError::BusinessConflict(message),

        PluginRegistryError::BusinessMismatch(message) => HotEngineError::BusinessMismatch(message),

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

// --------------------------------------------------
// Report Rendering
// --------------------------------------------------

/// 将清单报告渲染为 JSON。
pub(crate) fn report_to_json(report: &ManifestApplyReport) -> Value {
    let plugins: Vec<Value> = report.entries.iter().map(outcome_to_json).collect();

    json!({
        "ok": report.is_success(),
        "success": report.is_success(),
        "loaded": report.loaded,
        "hot_updated": report.hot_updated,
        "patch_hotfixed": report.patch_hotfixed,
        "up_to_date": report.up_to_date,
        "skipped": report.skipped,
        "failed": report.failed,
        "plugins": plugins,
    })
}

/// 将单个插件结果渲染为 JSON。
pub(crate) fn outcome_to_json(entry: &PluginApplyReport) -> Value {
    let mut object = Map::new();

    object.insert("plugin".to_string(), json!(entry.plugin_id));
    object.insert("outcome".to_string(), json!(entry.outcome.code()));

    match &entry.outcome {
        PluginOutcome::HotUpdated {
            from_version,
            to_version,
        }
        | PluginOutcome::ManuallyUpgraded {
            from_version,
            to_version,
        } => {
            object.insert("from_version".to_string(), json!(from_version));
            object.insert("to_version".to_string(), json!(to_version));
        }

        PluginOutcome::PatchHotfixed {
            from_patch,
            to_patch,
        } => {
            object.insert("from_patch".to_string(), json!(from_patch));
            object.insert("to_patch".to_string(), json!(to_patch));
        }

        PluginOutcome::SkippedManualUpgrade {
            current_version,
            target_version,
        } => {
            object.insert("current_version".to_string(), json!(current_version));
            object.insert("target_version".to_string(), json!(target_version));
        }

        PluginOutcome::SkippedPatchHotfixDisabled {
            current_patch,
            target_patch,
        } => {
            object.insert("current_patch".to_string(), json!(current_patch));
            object.insert("target_patch".to_string(), json!(target_patch));
        }

        PluginOutcome::Failed { error } => {
            object.insert("error".to_string(), json!(error));
        }

        PluginOutcome::Loaded | PluginOutcome::UpToDate => {}
    }

    Value::Object(object)
}
