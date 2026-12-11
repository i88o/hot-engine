use std::collections::HashMap;
use std::sync::Arc;

use hot_engine_api::{HealthCheckSpec, PluginConfig, PluginId, PluginManifest, PluginSpec};
use tokio::sync::{Mutex, RwLock};

use crate::{PluginManager, PluginManagerError, PluginRuntime};

use super::{
    BusinessProbe, HealthCheckRequest, ManifestApplyReport, PluginApplyReport, PluginOutcome,
    PluginRecord, PluginUpdatePlan, UpdateReason, plan_update,
};

/// 已注册插件条目。
struct PluginEntry {
    manager: Arc<PluginManager>,
    record: RwLock<PluginRecord>,
}

/// 多插件注册表。
///
/// 一个 PluginRegistry 管理多个独立的 PluginManager，
/// 并额外维护：
///
/// - 每个插件的版本记录（业务版本 / 补丁版本 / 更新模式）；
/// - 业务标识到插件 ID 的索引，用于按业务路由调用。
pub struct PluginRegistry {
    runtime: Arc<dyn PluginRuntime>,

    entries: RwLock<HashMap<PluginId, Arc<PluginEntry>>>,

    /// 业务标识 -> 插件 ID。
    businesses: RwLock<HashMap<String, PluginId>>,

    /// 每个 PluginId 对应一个稳定的操作锁。
    ///
    /// 插件卸载后不删除锁，避免并发操作持有过期锁。
    operation_locks: Mutex<HashMap<PluginId, Arc<Mutex<()>>>>,

    /// 串行化插件注册操作。
    mutation_lock: Mutex<()>,
}

/// 插件注册表错误。
#[derive(Debug, thiserror::Error)]
pub enum PluginRegistryError {
    #[error("plugin already exists: {0}")]
    AlreadyExists(String),

    #[error("plugin not found: {0}")]
    NotFound(String),

    #[error("plugin configuration error: {0}")]
    Configuration(String),

    #[error("business not found: {0}")]
    BusinessNotFound(String),

    #[error("business conflict: {0}")]
    BusinessConflict(String),

    #[error("business mismatch: {0}")]
    BusinessMismatch(String),

    #[error("plugin manager error: {0}")]
    PluginManager(#[from] PluginManagerError),
}

impl PluginRegistry {
    pub fn new(runtime: Arc<dyn PluginRuntime>) -> Self {
        Self {
            runtime,
            entries: RwLock::new(HashMap::new()),
            businesses: RwLock::new(HashMap::new()),
            operation_locks: Mutex::new(HashMap::new()),
            mutation_lock: Mutex::new(()),
        }
    }

    /// 注册并加载一个插件。
    ///
    /// 该入口不带清单版本信息，记录中的版本为空，
    /// 插件首次出现在清单中时会执行一次热更新以补齐记录。
    pub async fn load_plugin(
        &self,
        plugin_id: PluginId,
        config: PluginConfig,
    ) -> Result<(), PluginRegistryError> {
        let _mutation_guard = self.mutation_lock.lock().await;

        let operation_lock = self.get_or_create_operation_lock(&plugin_id).await;

        let _operation_guard = operation_lock.lock().await;

        if self.entries.read().await.contains_key(&plugin_id) {
            return Err(PluginRegistryError::AlreadyExists(plugin_id.to_string()));
        }

        let manager = Arc::new(PluginManager::new(self.runtime.clone()));

        manager.load_plugin(config.clone()).await?;

        let record = PluginRecord::unversioned(plugin_id.to_string(), config.wasm_path, None);

        self.insert_entry(plugin_id, manager, record, None, false)
            .await;

        Ok(())
    }

    /// 首次声明并加载一个清单插件。
    ///
    /// 加载过程会：
    ///
    /// 1. 在候选 Generation 上执行健康检查；
    /// 2. 探测 `BusinessDescription` 等业务描述函数；
    /// 3. 校验业务标识是否与声明一致、是否已被其他插件占用；
    /// 4. 全部通过后才激活版本。
    pub async fn declare_plugin(&self, spec: &PluginSpec) -> Result<(), PluginRegistryError> {
        spec.validate()
            .map_err(|error| PluginRegistryError::Configuration(error.to_string()))?;

        let default_health = HealthCheckSpec::default();

        self.declare_with_health(spec, &default_health).await
    }

    /// 按清单声明的健康检查配置首次加载插件。
    async fn declare_with_health(
        &self,
        spec: &PluginSpec,
        default_health: &HealthCheckSpec,
    ) -> Result<(), PluginRegistryError> {
        let plugin_id = PluginId::new(spec.id.clone());

        let _mutation_guard = self.mutation_lock.lock().await;

        let operation_lock = self.get_or_create_operation_lock(&plugin_id).await;

        let _operation_guard = operation_lock.lock().await;

        if self.entries.read().await.contains_key(&plugin_id) {
            return Err(PluginRegistryError::AlreadyExists(plugin_id.to_string()));
        }

        let config = config_for(spec);

        let health = HealthCheckRequest::from_spec(spec, default_health);

        let manager = Arc::new(PluginManager::new(self.runtime.clone()));

        let prepared = manager
            .prepare(
                config.clone(),
                Some(&health),
                &BusinessProbe::for_spec(spec),
            )
            .await?;

        let business = prepared.business().map(str::to_string);

        verify_declared_business(plugin_id.as_str(), spec, business.as_deref())?;

        // 仅在声明了业务标识时才参与业务槽位竞争。
        let claim_business = spec.business.is_some();

        self.ensure_business_available(&plugin_id, business.as_deref(), claim_business)
            .await?;

        manager.commit(prepared).await?;

        let record = PluginRecord::from_spec(spec, config.wasm_path, business.clone());

        self.insert_entry(plugin_id, manager, record, business, claim_business)
            .await;

        Ok(())
    }

    /// 热更新指定插件。
    ///
    /// 该入口不带清单版本信息，只更新 Wasm 路径。
    pub async fn reload_plugin(
        &self,
        plugin_id: &PluginId,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
    ) -> Result<(), PluginRegistryError> {
        let operation_lock = self.get_operation_lock(plugin_id).await?;

        let _operation_guard = operation_lock.lock().await;

        let entry = self.get_entry(plugin_id).await?;

        entry
            .manager
            .reload_plugin(config.clone(), health_check_function, health_check_input)
            .await?;

        {
            let mut record = entry.record.write().await;
            record.wasm_path = config.wasm_path;
        }

        Ok(())
    }

    /// 按清单声明热更新插件。
    ///
    /// 更新流程与 [`Self::declare_with_health`] 一致，
    /// 任何一步失败都不会影响当前版本。
    async fn reload_with_health(
        &self,
        spec: &PluginSpec,
        default_health: &HealthCheckSpec,
    ) -> Result<(), PluginRegistryError> {
        spec.validate()
            .map_err(|error| PluginRegistryError::Configuration(error.to_string()))?;

        let plugin_id = PluginId::new(spec.id.clone());

        let operation_lock = self.get_operation_lock(&plugin_id).await?;

        let _operation_guard = operation_lock.lock().await;

        let entry = self.get_entry(&plugin_id).await?;

        let config = config_for(spec);

        let health = HealthCheckRequest::from_spec(spec, default_health);

        let prepared = entry
            .manager
            .prepare(
                config.clone(),
                Some(&health),
                &BusinessProbe::for_spec(spec),
            )
            .await?;

        let business = prepared.business().map(str::to_string);

        verify_declared_business(plugin_id.as_str(), spec, business.as_deref())?;

        // 仅在声明了业务标识时才参与业务槽位竞争。
        let claim_business = spec.business.is_some();

        self.ensure_business_available(&plugin_id, business.as_deref(), claim_business)
            .await?;

        entry.manager.commit(prepared).await?;

        {
            let mut record = entry.record.write().await;
            *record = PluginRecord::from_spec(spec, config.wasm_path, business.clone());
        }

        self.reindex_business(&plugin_id, business, claim_business)
            .await;

        Ok(())
    }

    /// 应用客户端 JSON 清单。
    ///
    /// 单个插件失败不会中断整个清单，失败结果会记录在报告中。
    pub async fn apply_manifest(
        &self,
        manifest: &PluginManifest,
    ) -> Result<ManifestApplyReport, PluginRegistryError> {
        manifest
            .validate()
            .map_err(|error| PluginRegistryError::Configuration(error.to_string()))?;

        let mut reports = Vec::with_capacity(manifest.plugins.len());

        for spec in &manifest.plugins {
            reports.push(self.apply_spec(spec, &manifest.health_check).await);
        }

        Ok(ManifestApplyReport::new(reports))
    }

    /// 应用单个插件声明。
    async fn apply_spec(
        &self,
        spec: &PluginSpec,
        default_health: &HealthCheckSpec,
    ) -> PluginApplyReport {
        let plugin_id = PluginId::new(spec.id.clone());

        let record = self.record_of(&plugin_id).await;

        let outcome = match plan_update(record.as_ref(), spec) {
            PluginUpdatePlan::Load => match self.declare_with_health(spec, default_health).await {
                Ok(()) => PluginOutcome::Loaded,
                Err(error) => PluginOutcome::Failed {
                    error: error.to_string(),
                },
            },

            PluginUpdatePlan::Reload { reason } => {
                let from_version = record
                    .as_ref()
                    .map(|record| record.version.clone())
                    .unwrap_or_default();

                let from_patch = record
                    .as_ref()
                    .map(|record| record.patch.clone())
                    .unwrap_or_default();

                match self.reload_with_health(spec, default_health).await {
                    Ok(()) => match reason {
                        UpdateReason::Version => PluginOutcome::HotUpdated {
                            from_version,
                            to_version: spec.version.trim().to_string(),
                        },
                        UpdateReason::Patch => PluginOutcome::PatchHotfixed {
                            from_patch,
                            to_patch: spec.effective_patch().trim().to_string(),
                        },
                    },
                    Err(error) => PluginOutcome::Failed {
                        error: error.to_string(),
                    },
                }
            }

            PluginUpdatePlan::ManualUpgradeRequired => PluginOutcome::SkippedManualUpgrade {
                current_version: record
                    .as_ref()
                    .map(|record| record.version.clone())
                    .unwrap_or_default(),
                target_version: spec.version.trim().to_string(),
            },

            PluginUpdatePlan::PatchHotfixDisabled => PluginOutcome::SkippedPatchHotfixDisabled {
                current_patch: record
                    .as_ref()
                    .map(|record| record.patch.clone())
                    .unwrap_or_default(),
                target_patch: spec.effective_patch().trim().to_string(),
            },

            PluginUpdatePlan::UpToDate => PluginOutcome::UpToDate,
        };

        PluginApplyReport {
            plugin_id: spec.id.clone(),
            outcome,
        }
    }

    /// 显式声明一次性导入插件的升级。
    ///
    /// 与 [`Self::apply_manifest`] 不同，这里忽略 `one_time` 策略，
    /// 直接按传入声明热更新。
    pub async fn upgrade_plugin(
        &self,
        spec: &PluginSpec,
    ) -> Result<PluginOutcome, PluginRegistryError> {
        let default_health = HealthCheckSpec::default();

        self.upgrade_with_health(spec, &default_health).await
    }

    /// 按清单声明的健康检查配置显式升级插件。
    pub async fn upgrade_with_health(
        &self,
        spec: &PluginSpec,
        default_health: &HealthCheckSpec,
    ) -> Result<PluginOutcome, PluginRegistryError> {
        let plugin_id = PluginId::new(spec.id.clone());

        let record = self
            .record_of(&plugin_id)
            .await
            .ok_or_else(|| PluginRegistryError::NotFound(plugin_id.to_string()))?;

        if record.version.trim() == spec.version.trim()
            && record.patch.trim() == spec.effective_patch().trim()
        {
            return Ok(PluginOutcome::UpToDate);
        }

        self.reload_with_health(spec, default_health).await?;

        Ok(PluginOutcome::ManuallyUpgraded {
            from_version: record.version,
            to_version: spec.version.trim().to_string(),
        })
    }

    /// 调用指定插件的函数。
    pub async fn call(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, PluginRegistryError> {
        let entry = self.get_entry(plugin_id).await?;

        entry
            .manager
            .call(function, input)
            .await
            .map_err(PluginRegistryError::from)
    }

    /// 卸载指定插件。
    ///
    /// 插件卸载后会同时从业务索引中移除。
    pub async fn unload_plugin(&self, plugin_id: &PluginId) -> Result<(), PluginRegistryError> {
        let operation_lock = self.get_operation_lock(plugin_id).await?;

        let _operation_guard = operation_lock.lock().await;

        let entry = {
            let mut entries = self.entries.write().await;

            entries
                .remove(plugin_id)
                .ok_or_else(|| PluginRegistryError::NotFound(plugin_id.to_string()))?
        };

        self.reindex_business(plugin_id, None, true).await;

        entry.manager.unload_plugin().await?;

        Ok(())
    }

    /// 判断插件是否已注册。
    pub async fn contains(&self, plugin_id: &PluginId) -> bool {
        self.entries.read().await.contains_key(plugin_id)
    }

    /// 获取已注册插件数量。
    pub async fn len(&self) -> usize {
        self.entries.read().await.len()
    }

    /// 判断注册表是否为空。
    pub async fn is_empty(&self) -> bool {
        self.entries.read().await.is_empty()
    }

    /// 获取插件记录快照。
    pub async fn record_of(&self, plugin_id: &PluginId) -> Option<PluginRecord> {
        let entry = self.entries.read().await.get(plugin_id).cloned();

        match entry {
            Some(entry) => Some(entry.record.read().await.clone()),
            None => None,
        }
    }

    /// 获取插件的业务标识。
    pub async fn business_of(&self, plugin_id: &PluginId) -> Option<String> {
        let entry = self.entries.read().await.get(plugin_id).cloned();

        match entry {
            Some(entry) => entry.record.read().await.business.clone(),
            None => None,
        }
    }

    /// 按业务标识查找插件 ID。
    pub async fn plugin_for_business(&self, business: &str) -> Option<PluginId> {
        self.businesses.read().await.get(business.trim()).cloned()
    }

    /// 按业务标识调用插件。
    pub async fn call_by_business(
        &self,
        business: &str,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, PluginRegistryError> {
        let plugin_id = self
            .plugin_for_business(business)
            .await
            .ok_or_else(|| PluginRegistryError::BusinessNotFound(business.to_string()))?;

        self.call(&plugin_id, function, input).await
    }

    /// 获取指定插件条目。
    async fn get_entry(
        &self,
        plugin_id: &PluginId,
    ) -> Result<Arc<PluginEntry>, PluginRegistryError> {
        self.entries
            .read()
            .await
            .get(plugin_id)
            .cloned()
            .ok_or_else(|| PluginRegistryError::NotFound(plugin_id.to_string()))
    }

    /// 插入新插件条目，并登记业务索引。
    ///
    /// `claim` 为真时无条件占用业务槽位；为假时仅在槽位空闲时占用
    /// （未显式声明业务的插件采用先到先得，不互相冲突）。
    async fn insert_entry(
        &self,
        plugin_id: PluginId,
        manager: Arc<PluginManager>,
        record: PluginRecord,
        business: Option<String>,
        claim: bool,
    ) {
        let entry = Arc::new(PluginEntry {
            manager,
            record: RwLock::new(record),
        });

        self.entries.write().await.insert(plugin_id.clone(), entry);

        let mut businesses = self.businesses.write().await;

        if let Some(business) = business {
            if claim || !businesses.contains_key(&business) {
                businesses.insert(business, plugin_id);
            }
        }
    }

    /// 检查业务标识是否已被其他插件占用。
    ///
    /// `claim` 为假时不参与业务槽位竞争。
    async fn ensure_business_available(
        &self,
        plugin_id: &PluginId,
        business: Option<&str>,
        claim: bool,
    ) -> Result<(), PluginRegistryError> {
        if !claim {
            return Ok(());
        }

        let Some(business) = business else {
            return Ok(());
        };

        let businesses = self.businesses.read().await;

        if let Some(existing) = businesses.get(business) {
            if existing != plugin_id {
                return Err(PluginRegistryError::BusinessConflict(format!(
                    "business '{}' is already owned by plugin '{}'",
                    business, existing
                )));
            }
        }

        Ok(())
    }

    /// 重建指定插件的业务索引。
    ///
    /// `claim` 为假时仅在槽位空闲时占用。
    async fn reindex_business(&self, plugin_id: &PluginId, business: Option<String>, claim: bool) {
        let mut businesses = self.businesses.write().await;

        businesses.retain(|_, owner| owner != plugin_id);

        if let Some(business) = business {
            if claim || !businesses.contains_key(&business) {
                businesses.insert(business, plugin_id.clone());
            }
        }
    }

    /// 获取已存在的插件操作锁。
    async fn get_operation_lock(
        &self,
        plugin_id: &PluginId,
    ) -> Result<Arc<Mutex<()>>, PluginRegistryError> {
        self.operation_locks
            .lock()
            .await
            .get(plugin_id)
            .cloned()
            .ok_or_else(|| PluginRegistryError::NotFound(plugin_id.to_string()))
    }

    /// 获取所有插件的记录快照（按插件 ID 排序）。
    pub async fn snapshot(&self) -> Vec<(PluginId, PluginRecord)> {
        let entries: Vec<(PluginId, Arc<PluginEntry>)> = self
            .entries
            .read()
            .await
            .iter()
            .map(|(plugin_id, entry)| (plugin_id.clone(), entry.clone()))
            .collect();

        let mut plugins = Vec::with_capacity(entries.len());

        for (plugin_id, entry) in entries {
            plugins.push((plugin_id, entry.record.read().await.clone()));
        }

        plugins.sort_by(|left, right| left.0.cmp(&right.0));

        plugins
    }

    /// 获取或创建插件操作锁。
    async fn get_or_create_operation_lock(&self, plugin_id: &PluginId) -> Arc<Mutex<()>> {
        let mut locks = self.operation_locks.lock().await;

        locks
            .entry(plugin_id.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }
}

/// 根据清单声明构建 Runtime 配置。
fn config_for(spec: &PluginSpec) -> PluginConfig {
    PluginConfig::new(spec.id.clone(), spec.wasm.clone())
}

/// 校验插件声明的业务标识与插件实际返回值是否一致。
fn verify_declared_business(
    plugin_id: &str,
    spec: &PluginSpec,
    detected: Option<&str>,
) -> Result<(), PluginRegistryError> {
    let Some(declared) = spec
        .business
        .as_deref()
        .map(str::trim)
        .filter(|declared| !declared.is_empty())
    else {
        return Ok(());
    };

    match detected {
        Some(actual) if actual.eq_ignore_ascii_case(declared) => Ok(()),

        Some(actual) => Err(PluginRegistryError::BusinessMismatch(format!(
            "plugin '{}': declared business '{}', but plugin reports '{}'",
            plugin_id, declared, actual
        ))),

        None => Err(PluginRegistryError::BusinessMismatch(format!(
            "plugin '{}': declared business '{}', but no business description function returned a value",
            plugin_id, declared
        ))),
    }
}
