//! 执行预算（fuel 指令数 + 墙钟时长）在引擎门面上的接入点。

use std::collections::HashMap;
use std::sync::RwLock;
use std::time::Instant;

use hot_engine_api::{CallBudget, HotEngineError, PluginId, Result};
use hot_engine_core::CallOutcome;

use crate::{map_registry_error, EngineEventKind, HotEngine};

/// 每个插件可独立覆盖的调用预算表。
///
/// 解析顺序：插件级覆盖 → 引擎默认预算 → 不限制。
pub struct BudgetStore {
    default: RwLock<CallBudget>,
    overrides: RwLock<HashMap<PluginId, CallBudget>>,
}

impl Default for BudgetStore {
    fn default() -> Self {
        Self::new()
    }
}

impl BudgetStore {
    pub fn new() -> Self {
        Self {
            default: RwLock::new(CallBudget::new()),
            overrides: RwLock::new(HashMap::new()),
        }
    }

    pub fn with_default(budget: CallBudget) -> Result<Self> {
        let store = Self::new();
        store.set_default(budget)?;

        Ok(store)
    }

    /// 设置引擎默认预算。
    pub fn set_default(&self, budget: CallBudget) -> Result<()> {
        budget.validate()?;

        let mut guard = self
            .default
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        *guard = budget;

        Ok(())
    }

    pub fn default_budget(&self) -> CallBudget {
        self.default
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// 设置插件级预算覆盖。
    pub fn set_plugin(&self, plugin_id: &PluginId, budget: CallBudget) -> Result<()> {
        budget.validate()?;

        let mut guard = self
            .overrides
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        guard.insert(plugin_id.clone(), budget);

        Ok(())
    }

    /// 移除插件级覆盖，返回此前是否存在。
    pub fn clear_plugin(&self, plugin_id: &PluginId) -> bool {
        let mut guard = self
            .overrides
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        guard.remove(plugin_id).is_some()
    }

    pub fn plugin_budget(&self, plugin_id: &PluginId) -> Option<CallBudget> {
        self.overrides
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .cloned()
    }

    /// 解析插件实际生效的预算。
    pub fn resolve(&self, plugin_id: &PluginId) -> CallBudget {
        if let Some(budget) = self.plugin_budget(plugin_id) {
            return budget;
        }

        self.default_budget()
    }

    pub fn override_count(&self) -> usize {
        self.overrides
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    pub fn to_text(&self) -> String {
        let default = self.default_budget();
        let overrides = self
            .overrides
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut lines = vec![format!("default: {}", default.to_text())];

        let mut plugin_ids: Vec<&PluginId> = overrides.keys().collect();
        plugin_ids.sort_by(|left, right| left.as_str().cmp(right.as_str()));

        for plugin_id in plugin_ids {
            if let Some(budget) = overrides.get(plugin_id) {
                lines.push(format!("{}: {}", plugin_id, budget.to_text()));
            }
        }

        lines.join("\n")
    }
}

impl HotEngine {
    /// 访问预算表。
    pub fn budget(&self) -> &BudgetStore {
        &self.budget
    }

    /// 设置引擎默认预算。
    pub fn set_default_budget(&self, budget: CallBudget) -> Result<()> {
        self.budget.set_default(budget)
    }

    /// 设置插件级预算。
    pub fn set_plugin_budget(&self, plugin_id: &PluginId, budget: CallBudget) -> Result<()> {
        self.budget.set_plugin(plugin_id, budget)
    }

    /// 移除插件级预算。
    pub fn clear_plugin_budget(&self, plugin_id: &PluginId) -> bool {
        self.budget.clear_plugin(plugin_id)
    }

    /// 查询插件当前生效的预算。
    pub fn effective_budget(&self, plugin_id: &PluginId) -> CallBudget {
        self.budget.resolve(plugin_id)
    }

    /// 以显式预算调用插件，忽略预算表中的配置。
    pub async fn call_with_budget(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<Vec<u8>> {
        budget.validate()?;

        let started = Instant::now();
        let function = function.into();

        if let Err(error) = self.breakers.allow(plugin_id) {
            self.audit.record(
                EngineEventKind::CallFailed,
                plugin_id,
                Some(format!("{function}: {error}")),
            );

            return Err(error);
        }

        let result = self
            .registry
            .call_with_budget(plugin_id, function.clone(), input, budget)
            .await
            .map_err(map_registry_error);

        match &result {
            Ok(_) => {
                self.breakers.record_success(plugin_id);
                self.stats.record_success(plugin_id, started.elapsed());
                self.audit.record(EngineEventKind::Call, plugin_id, Some(function));
            }
            Err(error) => {
                self.breakers.record_failure(plugin_id);
                self.stats
                    .record_failure(plugin_id, started.elapsed(), error.to_string());
                self.audit.record(
                    EngineEventKind::CallFailed,
                    plugin_id,
                    Some(format!("{function}: {error}")),
                );
            }
        }

        result
    }

    /// 以显式预算调用插件，并回传 fuel 消耗。
    pub async fn call_with_budget_measured(
        &self,
        plugin_id: &PluginId,
        function: impl Into<String>,
        input: Vec<u8>,
        budget: &CallBudget,
    ) -> Result<CallOutcome> {
        budget.validate()?;

        let started = Instant::now();
        let function = function.into();

        if let Err(error) = self.breakers.allow(plugin_id) {
            self.audit.record(
                EngineEventKind::CallFailed,
                plugin_id,
                Some(format!("{function}: {error}")),
            );

            return Err(error);
        }

        let result = self
            .registry
            .call_with_budget_measured(plugin_id, function.clone(), input, budget)
            .await
            .map_err(map_registry_error);

        match &result {
            Ok(outcome) => {
                self.breakers.record_success(plugin_id);

                match outcome.fuel_used {
                    Some(fuel) => {
                        self.stats
                            .record_success_measured(plugin_id, started.elapsed(), fuel)
                    }
                    None => self.stats.record_success(plugin_id, started.elapsed()),
                }

                self.audit.record(EngineEventKind::Call, plugin_id, Some(function));
            }
            Err(error) => {
                self.breakers.record_failure(plugin_id);
                self.stats
                    .record_failure(plugin_id, started.elapsed(), error.to_string());
                self.audit.record(
                    EngineEventKind::CallFailed,
                    plugin_id,
                    Some(format!("{function}: {error}")),
                );
            }
        }

        result
    }

    /// 校验预算配置是否可用。
    pub fn validate_budget(budget: &CallBudget) -> Result<()> {
        if budget.is_unlimited() {
            return Err(HotEngineError::Configuration(
                "call budget must limit fuel or duration".to_string(),
            ));
        }

        budget.validate()
    }
}
