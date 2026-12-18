//! 基于清单（inventory）的恢复计划与引擎级恢复入口。

use std::path::{Path, PathBuf};

use hot_engine_api::{PluginConfig, PluginId, Result};

use crate::{InventoryEntry, PluginInventory};

/// 恢复计划中被跳过的条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoverySkip {
    pub plugin_id: String,
    pub reason: String,
}

impl RecoverySkip {
    pub fn new(plugin_id: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            reason: reason.into(),
        }
    }

    pub fn to_text(&self) -> String {
        format!("{}: {}", self.plugin_id, self.reason)
    }
}

/// 恢复计划中的一条待装载插件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEntry {
    pub plugin_id: PluginId,
    pub name: String,
    pub wasm_path: PathBuf,
    pub version: Option<String>,
}

impl RecoveryEntry {
    pub fn new(plugin_id: PluginId, name: impl Into<String>, wasm_path: impl Into<PathBuf>) -> Self {
        Self {
            plugin_id,
            name: name.into(),
            wasm_path: wasm_path.into(),
            version: None,
        }
    }

    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        let version = version.into();

        if version.trim().is_empty() {
            self.version = None;
        } else {
            self.version = Some(version);
        }

        self
    }

    pub fn to_config(&self) -> PluginConfig {
        PluginConfig::new(self.name.clone(), self.wasm_path.clone())
    }

    pub fn to_text(&self) -> String {
        let version = self.version.clone().unwrap_or_else(|| "-".to_string());

        format!(
            "{} v{} ({})",
            self.plugin_id,
            version,
            self.wasm_path.to_string_lossy()
        )
    }
}

/// 恢复计划。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryPlan {
    entries: Vec<RecoveryEntry>,
    skipped: Vec<RecoverySkip>,
}

impl RecoveryPlan {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, entry: RecoveryEntry) {
        self.entries.push(entry);
    }

    pub fn skip(&mut self, skip: RecoverySkip) {
        self.skipped.push(skip);
    }

    pub fn entries(&self) -> &[RecoveryEntry] {
        &self.entries
    }

    pub fn skipped(&self) -> &[RecoverySkip] {
        &self.skipped
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn to_text(&self) -> String {
        let mut lines = vec![format!(
            "recovery plan: {} entries, {} skipped",
            self.entries.len(),
            self.skipped.len()
        )];

        for entry in &self.entries {
            lines.push(format!("  load {}", entry.to_text()));
        }

        for skip in &self.skipped {
            lines.push(format!("  skip {}", skip.to_text()));
        }

        lines.join("\n")
    }
}

/// 从插件清单生成恢复计划。
pub struct RecoveryPlanner;

impl RecoveryPlanner {
    /// 生成计划：只保留启用、路径存在且标识合法的条目。
    pub fn plan(inventory: &PluginInventory) -> Result<RecoveryPlan> {
        let mut plan = RecoveryPlan::new();
        let mut entries: Vec<&InventoryEntry> = inventory.iter().collect();

        entries.sort_by(|left, right| left.plugin_id.cmp(&right.plugin_id));

        for entry in entries {
            if !entry.enabled {
                plan.skip(RecoverySkip::new(entry.plugin_id.clone(), "disabled"));

                continue;
            }

            if let Err(error) = entry.validate() {
                plan.skip(RecoverySkip::new(
                    entry.plugin_id.clone(),
                    format!("invalid entry: {error}"),
                ));

                continue;
            }

            let wasm_path = PathBuf::from(entry.wasm_path.trim());

            if !wasm_path.is_file() {
                plan.skip(RecoverySkip::new(
                    entry.plugin_id.clone(),
                    format!("wasm file not found: {}", wasm_path.to_string_lossy()),
                ));

                continue;
            }

            let name = wasm_path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
                .unwrap_or_else(|| entry.plugin_id.clone());

            let mut recovery_entry =
                RecoveryEntry::new(PluginId::from(entry.plugin_id.as_str()), name, wasm_path);

            if let Some(version) = &entry.version {
                recovery_entry = recovery_entry.with_version(version.clone());
            }

            plan.push(recovery_entry);
        }

        Ok(plan)
    }

    /// 从清单文件生成计划。
    pub fn plan_from_file(path: impl AsRef<Path>) -> Result<RecoveryPlan> {
        let inventory = PluginInventory::load(path)?;

        Self::plan(&inventory)
    }
}
