//! 引擎重启后的状态恢复：把插件清单、预算配置、并发上限与灰度阶段
//! 序列化为可持久化文本，重启后按原样还原。
//!
//! 只记录"配置态"，不记录运行期统计——统计属于观测数据，
//! 重启后从零开始才有意义。

use std::collections::BTreeMap;
use std::path::Path;

use hot_engine_api::{CallBudget, HotEngineError, PluginId, Result};

use crate::concurrency::ConcurrencyRegistry;
use crate::inventory::{InventoryEntry, PluginInventory};
use crate::rollout::{RolloutConfig, RolloutRegistry, RolloutStage};

/// 状态文件头。
pub const ENGINE_STATE_HEADER: &str = "# hot-engine state v1";

/// 单个插件的可恢复配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginState {
    pub plugin_id: String,
    pub wasm_path: String,
    pub version: Option<String>,
    pub enabled: bool,
    pub fuel: Option<u64>,
    pub duration_ms: Option<u64>,
    pub concurrency_limit: Option<usize>,
    pub rollout_percent: Option<u8>,
    pub rollout_stage: Option<String>,
}

impl PluginState {
    pub fn new(plugin_id: impl Into<String>, wasm_path: impl Into<String>) -> Result<Self> {
        let state = Self {
            plugin_id: plugin_id.into(),
            wasm_path: wasm_path.into(),
            version: None,
            enabled: true,
            fuel: None,
            duration_ms: None,
            concurrency_limit: None,
            rollout_percent: None,
            rollout_stage: None,
        };

        state.validate()?;

        Ok(state)
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    pub fn with_budget(mut self, budget: &CallBudget) -> Self {
        self.fuel = budget.max_fuel();
        self.duration_ms = budget.max_duration().map(|value| value.as_millis() as u64);
        self
    }

    pub fn with_concurrency_limit(mut self, limit: usize) -> Self {
        self.concurrency_limit = Some(limit);
        self
    }

    pub fn with_rollout(mut self, percent: u8, stage: RolloutStage) -> Self {
        self.rollout_percent = Some(percent);
        self.rollout_stage = Some(stage.as_str().to_string());
        self
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    /// 还原为调用预算；两个维度都为空时返回 `None`。
    pub fn to_budget(&self) -> Result<Option<CallBudget>> {
        if self.fuel.is_none() && self.duration_ms.is_none() {
            return Ok(None);
        }

        let mut budget = CallBudget::new();

        if let Some(fuel) = self.fuel {
            budget = budget.with_fuel(fuel)?;
        }

        if let Some(millis) = self.duration_ms {
            budget = budget.with_duration_ms(millis)?;
        }

        Ok(Some(budget))
    }

    /// 还原为灰度配置；未记录比例时返回 `None`。
    pub fn to_rollout_config(&self) -> Result<Option<RolloutConfig>> {
        match self.rollout_percent {
            Some(percent) => RolloutConfig::new(percent).map(Some),
            None => Ok(None),
        }
    }

    /// 还原为清单条目。
    pub fn to_inventory_entry(&self) -> Result<InventoryEntry> {
        let mut entry = InventoryEntry::new(self.plugin_id.clone(), self.wasm_path.clone())?;

        if let Some(version) = &self.version {
            entry = entry.with_version(version.clone());
        }

        if !self.enabled {
            entry = entry.disabled();
        }

        Ok(entry)
    }

    pub fn validate(&self) -> Result<()> {
        crate::inventory::validate_plugin_id(&self.plugin_id)?;

        if self.wasm_path.trim().is_empty() {
            return Err(HotEngineError::Configuration(format!(
                "plugin state '{}' requires a wasm path",
                self.plugin_id
            )));
        }

        if self.wasm_path.contains('\n') || self.wasm_path.contains('\r') {
            return Err(HotEngineError::Configuration(format!(
                "plugin state '{}' wasm path must be single line",
                self.plugin_id
            )));
        }

        if let Some(limit) = self.concurrency_limit {
            if limit == 0 {
                return Err(HotEngineError::Configuration(format!(
                    "plugin state '{}' concurrency limit must be greater than zero",
                    self.plugin_id
                )));
            }
        }

        if let Some(percent) = self.rollout_percent {
            if percent > 100 {
                return Err(HotEngineError::Configuration(format!(
                    "plugin state '{}' rollout percent must be within 0..=100",
                    self.plugin_id
                )));
            }
        }

        Ok(())
    }
}

/// 整个引擎的可恢复状态。
#[derive(Debug, Clone, Default)]
pub struct EngineState {
    plugins: BTreeMap<String, PluginState>,
}

impl EngineState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    pub fn get(&self, plugin_id: &str) -> Option<&PluginState> {
        self.plugins.get(plugin_id)
    }

    pub fn upsert(&mut self, state: PluginState) -> Result<()> {
        state.validate()?;
        self.plugins.insert(state.plugin_id.clone(), state);

        Ok(())
    }

    pub fn remove(&mut self, plugin_id: &str) -> Option<PluginState> {
        self.plugins.remove(plugin_id)
    }

    pub fn plugin_ids(&self) -> Vec<String> {
        self.plugins.keys().cloned().collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &PluginState> {
        self.plugins.values()
    }

    /// 从插件清单构造状态（只含路径与版本，不含预算与灰度）。
    pub fn from_inventory(inventory: &PluginInventory) -> Result<Self> {
        let mut state = Self::new();

        for entry in inventory.iter() {
            let mut plugin = PluginState::new(entry.plugin_id.clone(), entry.wasm_path.clone())?;

            if let Some(version) = &entry.version {
                plugin = plugin.with_version(version.clone());
            }

            if !entry.enabled {
                plugin = plugin.disabled();
            }

            state.upsert(plugin)?;
        }

        Ok(state)
    }

    /// 导出为插件清单。
    pub fn to_inventory(&self) -> Result<PluginInventory> {
        let mut inventory = PluginInventory::new();

        for state in self.plugins.values() {
            inventory.upsert(state.to_inventory_entry()?)?;
        }

        Ok(inventory)
    }

    /// 把状态中的预算与并发上限写回对应注册表。
    pub fn apply_limits(
        &self,
        concurrency: &ConcurrencyRegistry,
    ) -> Result<Vec<(PluginId, CallBudget)>> {
        let mut budgets = Vec::new();

        for state in self.plugins.values() {
            let plugin_id = PluginId::from(state.plugin_id.as_str());

            if let Some(limit) = state.concurrency_limit {
                concurrency.set_limit(&plugin_id, limit)?;
            }

            if let Some(budget) = state.to_budget()? {
                budgets.push((plugin_id, budget));
            }
        }

        Ok(budgets)
    }

    /// 把状态中的灰度阶段写回灰度注册表。
    pub fn apply_rollouts(&self, rollouts: &RolloutRegistry) -> Result<usize> {
        let mut applied = 0;

        for state in self.plugins.values() {
            let config = match state.to_rollout_config()? {
                Some(config) => config,
                None => continue,
            };

            let plugin_id = PluginId::from(state.plugin_id.as_str());

            let session = rollouts.start(&plugin_id, config)?;

            match state.rollout_stage.as_deref() {
                Some("promoted") => {
                    rollouts.promote(&plugin_id)?;
                }
                Some("rolled_back") => {
                    rollouts.rollback(&plugin_id)?;
                }
                _ => {
                    let _ = session;
                }
            }

            applied += 1;
        }

        Ok(applied)
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();

        out.push_str(ENGINE_STATE_HEADER);
        out.push('\n');

        for state in self.plugins.values() {
            out.push('\n');
            out.push_str(&format!("[plugin.{}]\n", state.plugin_id));
            out.push_str(&format!("path = {}\n", state.wasm_path));

            if let Some(version) = &state.version {
                out.push_str(&format!("version = {version}\n"));
            }

            out.push_str(&format!("enabled = {}\n", state.enabled));

            if let Some(fuel) = state.fuel {
                out.push_str(&format!("fuel = {fuel}\n"));
            }

            if let Some(millis) = state.duration_ms {
                out.push_str(&format!("duration_ms = {millis}\n"));
            }

            if let Some(limit) = state.concurrency_limit {
                out.push_str(&format!("concurrency_limit = {limit}\n"));
            }

            if let Some(percent) = state.rollout_percent {
                out.push_str(&format!("rollout_percent = {percent}\n"));
            }

            if let Some(stage) = &state.rollout_stage {
                out.push_str(&format!("rollout_stage = {stage}\n"));
            }
        }

        out
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut state = Self::new();
        let mut current: Option<PluginState> = None;

        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            if line.starts_with('[') && line.ends_with(']') {
                if let Some(plugin) = current.take() {
                    state.upsert(plugin)?;
                }

                let name = &line[1..line.len() - 1];
                let plugin_id = name.strip_prefix("plugin.").ok_or_else(|| {
                    HotEngineError::Configuration(format!(
                        "invalid state section on line {}: {name}",
                        index + 1
                    ))
                })?;

                crate::inventory::validate_plugin_id(plugin_id)?;

                current = Some(PluginState {
                    plugin_id: plugin_id.to_string(),
                    wasm_path: String::new(),
                    version: None,
                    enabled: true,
                    fuel: None,
                    duration_ms: None,
                    concurrency_limit: None,
                    rollout_percent: None,
                    rollout_stage: None,
                });

                continue;
            }

            let (key, value) = line.split_once('=').ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "invalid state line {}: {line}",
                    index + 1
                ))
            })?;

            let plugin = current.as_mut().ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "state property outside section on line {}",
                    index + 1
                ))
            })?;

            let key = key.trim();
            let value = value.trim();

            match key {
                "path" => plugin.wasm_path = value.to_string(),
                "version" => plugin.version = Some(value.to_string()),
                "enabled" => {
                    plugin.enabled = match value {
                        "true" | "1" | "yes" => true,
                        "false" | "0" | "no" => false,
                        other => {
                            return Err(HotEngineError::Configuration(format!(
                                "invalid enabled flag on line {}: {other}",
                                index + 1
                            )));
                        }
                    };
                }
                "fuel" => {
                    plugin.fuel = Some(value.parse().map_err(|_| {
                        HotEngineError::Configuration(format!(
                            "invalid fuel on line {}: {value}",
                            index + 1
                        ))
                    })?);
                }
                "duration_ms" => {
                    plugin.duration_ms = Some(value.parse().map_err(|_| {
                        HotEngineError::Configuration(format!(
                            "invalid duration_ms on line {}: {value}",
                            index + 1
                        ))
                    })?);
                }
                "concurrency_limit" => {
                    plugin.concurrency_limit = Some(value.parse().map_err(|_| {
                        HotEngineError::Configuration(format!(
                            "invalid concurrency_limit on line {}: {value}",
                            index + 1
                        ))
                    })?);
                }
                "rollout_percent" => {
                    plugin.rollout_percent = Some(value.parse().map_err(|_| {
                        HotEngineError::Configuration(format!(
                            "invalid rollout_percent on line {}: {value}",
                            index + 1
                        ))
                    })?);
                }
                "rollout_stage" => plugin.rollout_stage = Some(value.to_string()),
                other => {
                    return Err(HotEngineError::Configuration(format!(
                        "unknown state key on line {}: {other}",
                        index + 1
                    )));
                }
            }
        }

        if let Some(plugin) = current.take() {
            state.upsert(plugin)?;
        }

        Ok(state)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        std::fs::write(path.as_ref(), self.to_text()).map_err(|error| {
            HotEngineError::Configuration(format!(
                "engine state is not writable: {}: {error}",
                path.as_ref().display()
            ))
        })
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let text = std::fs::read_to_string(path.as_ref()).map_err(|error| {
            HotEngineError::Configuration(format!(
                "engine state is not readable: {}: {error}",
                path.as_ref().display()
            ))
        })?;

        Self::parse(&text)
    }
}
