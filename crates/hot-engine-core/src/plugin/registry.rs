use std::collections::HashMap;
use std::sync::Arc;

use hot_engine_api::{CallBudget, PluginConfig, PluginId};
use tokio::sync::{Mutex, RwLock};

use crate::{CallOutcome, PluginManager, PluginManagerError, PluginRuntime};

/// 多插件注册表。
///
/// 一个 PluginRegistry 管理多个独立的 PluginManager。
pub struct PluginRegistry {
    runtime: Arc<dyn PluginRuntime>,

    managers: RwLock<HashMap<PluginId, Arc<PluginManager>>>,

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

    #[error("plugin manager error: {0}")]
    PluginManager(#[from] PluginManagerError),
}

impl PluginRegistry {
    pub fn new(runtime: Arc<dyn PluginRuntime>) -> Self {
        Self {
            runtime,
            managers: RwLock::new(HashMap::new()),
            operation_locks: Mutex::new(HashMap::new()),
            mutation_lock: Mutex::new(()),
        }
    }

    /// 注册并加载一个插件。
    pub async fn load_plugin(
        &self,
        plugin_id: PluginId,
        config: PluginConfig,
    ) -> Result<(), PluginRegistryError> {
        let _mutation_guard = self.mutation_lock.lock().await;

        let operation_lock = self.get_or_create_operation_lock(&plugin_id).await;

        let _operation_guard = operation_lock.lock().await;

        {
            let managers = self.managers.read().await;

            if managers.contains_key(&plugin_id) {
                return Err(PluginRegistryError::AlreadyExists(plugin_id.to_string()));
            }
        }

        let manager = Arc::new(PluginManager::new(self.runtime.clone()));

        manager.load_plugin(config).await?;

        let mut managers = self.managers.write().await;
        managers.insert(plugin_id, manager);

        Ok(())
    }

    /// 热更新指定插件。
    pub async fn reload_plugin(
        &self,
        plugin_id: &PluginId,
        config: PluginConfig,
        health_check_function: impl Into<String>,
        health_check_input: Vec<u8>,
    ) -> Result<(), PluginRegistryError> {
        let operation_lock = self.get_operation_lock(plugin_id).await?;

        let _operation_guard = operation_lock.lock().await;

        let manager = self.get_manager(plugin_id).await?;

        manager
            .reload_plugin(config, health_check_function, health_check_input)
            .await?;

        Ok(())
    }

    /// 调用指定插件的函数。
    pub async fn call(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
    ) -> Result<Vec<u8>, PluginRegistryError> {
        let manager = self.get_manager(plugin_id).await?;

        manager
            .call(function, input)
            .await
            .map_err(PluginRegistryError::from)
    }

    /// 带执行预算调用指定插件的函数。
    pub async fn call_with_budget(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<Vec<u8>, PluginRegistryError> {
        let manager = self.get_manager(plugin_id).await?;

        manager
            .call_with_budget(function, input, budget)
            .await
            .map_err(PluginRegistryError::from)
    }

    /// 带执行预算调用指定插件的函数，并回传 fuel 消耗。
    pub async fn call_with_budget_measured(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<CallOutcome, PluginRegistryError> {
        let manager = self.get_manager(plugin_id).await?;

        manager
            .call_with_budget_measured(function, input, budget)
            .await
            .map_err(PluginRegistryError::from)
    }

    /// 判断指定插件的 Worker 是否已被判定为 poisoned。
    pub async fn is_poisoned(&self, plugin_id: &PluginId) -> Result<bool, PluginRegistryError> {
        let manager = self.get_manager(plugin_id).await?;

        Ok(manager.is_poisoned().await)
    }

    /// 重建指定插件的 Worker。
    pub async fn rebuild_plugin(
        &self,
        plugin_id: &PluginId,
        config: PluginConfig,
    ) -> Result<(), PluginRegistryError> {
        let operation_lock = self.get_operation_lock(plugin_id).await?;

        let _operation_guard = operation_lock.lock().await;

        let manager = self.get_manager(plugin_id).await?;

        manager.rebuild_plugin(config).await?;

        Ok(())
    }

    /// 卸载指定插件。
    pub async fn unload_plugin(&self, plugin_id: &PluginId) -> Result<(), PluginRegistryError> {
        let operation_lock = self.get_operation_lock(plugin_id).await?;

        let _operation_guard = operation_lock.lock().await;

        let manager = {
            let mut managers = self.managers.write().await;

            managers
                .remove(plugin_id)
                .ok_or_else(|| PluginRegistryError::NotFound(plugin_id.to_string()))?
        };

        manager.unload_plugin().await?;

        Ok(())
    }

    /// 判断插件是否已注册。
    pub async fn contains(&self, plugin_id: &PluginId) -> bool {
        self.managers.read().await.contains_key(plugin_id)
    }

    /// 获取已注册插件数量。
    pub async fn len(&self) -> usize {
        self.managers.read().await.len()
    }

    /// 判断注册表是否为空。
    pub async fn is_empty(&self) -> bool {
        self.managers.read().await.is_empty()
    }

    /// 获取指定插件的 Manager。
    async fn get_manager(
        &self,
        plugin_id: &PluginId,
    ) -> Result<Arc<PluginManager>, PluginRegistryError> {
        self.managers
            .read()
            .await
            .get(plugin_id)
            .cloned()
            .ok_or_else(|| PluginRegistryError::NotFound(plugin_id.to_string()))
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

    /// 获取或创建插件操作锁。
    async fn get_or_create_operation_lock(&self, plugin_id: &PluginId) -> Arc<Mutex<()>> {
        let mut locks = self.operation_locks.lock().await;

        locks
            .entry(plugin_id.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }
}
