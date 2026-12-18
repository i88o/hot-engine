//! 恢复执行、结果报告与引擎级回滚入口。

use hot_engine_api::{HotEngineError, PluginConfig, PluginId, Result};

use crate::{HotEngine, PluginInventory, RecoveryPlan, RecoveryPlanner, RecoverySkip};

/// 恢复过程中的失败项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryFailure {
    pub plugin_id: String,
    pub reason: String,
}

impl RecoveryFailure {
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

/// 恢复结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    restored: Vec<String>,
    skipped: Vec<RecoverySkip>,
    failed: Vec<RecoveryFailure>,
}

impl RecoveryReport {
    pub fn restored(&self) -> &[String] {
        &self.restored
    }

    pub fn skipped(&self) -> &[RecoverySkip] {
        &self.skipped
    }

    pub fn failed(&self) -> &[RecoveryFailure] {
        &self.failed
    }

    pub fn restored_count(&self) -> usize {
        self.restored.len()
    }

    pub fn failed_count(&self) -> usize {
        self.failed.len()
    }

    pub fn is_success(&self) -> bool {
        self.failed.is_empty()
    }

    pub fn to_text(&self) -> String {
        let mut lines = vec![format!(
            "recovery report: {} restored, {} skipped, {} failed",
            self.restored.len(),
            self.skipped.len(),
            self.failed.len()
        )];

        for plugin_id in &self.restored {
            lines.push(format!("  restored {plugin_id}"));
        }

        for skip in &self.skipped {
            lines.push(format!("  skip {}", skip.to_text()));
        }

        for failure in &self.failed {
            lines.push(format!("  failed {}", failure.to_text()));
        }

        lines.join("\n")
    }
}

impl HotEngine {
    /// 访问版本回滚栈。
    pub fn history(&self) -> &crate::RollbackStack {
        &self.history
    }

    /// 手工记录一个版本。
    pub fn remember_version(&self, record: crate::VersionRecord) -> bool {
        self.history.push(record)
    }

    /// 查询插件的历史版本。
    pub fn version_history(&self, plugin_id: &PluginId) -> Vec<crate::VersionRecord> {
        self.history.history(plugin_id.as_str())
    }

    /// 按清单把未装载的插件全部拉起。
    pub async fn restore_from_inventory(
        &self,
        inventory: &PluginInventory,
    ) -> Result<RecoveryReport> {
        let plan = RecoveryPlanner::plan(inventory)?;

        Ok(self.restore_plan(&plan).await)
    }

    /// 按已有计划恢复。
    pub async fn restore_plan(&self, plan: &RecoveryPlan) -> RecoveryReport {
        let mut report = RecoveryReport::default();

        for skip in plan.skipped() {
            report.skipped.push(skip.clone());
        }

        for entry in plan.entries() {
            if self.contains(&entry.plugin_id).await {
                report
                    .skipped
                    .push(RecoverySkip::new(entry.plugin_id.to_string(), "already registered"));

                continue;
            }

            match self
                .load_plugin(entry.plugin_id.clone(), entry.to_config())
                .await
            {
                Ok(()) => report.restored.push(entry.plugin_id.to_string()),
                Err(error) => report.failed.push(RecoveryFailure::new(
                    entry.plugin_id.to_string(),
                    error.to_string(),
                )),
            }
        }

        report
    }

    /// 回滚到上一个记录版本。
    pub async fn rollback_to_previous(&self, plugin_id: &PluginId) -> Result<PluginConfig> {
        let previous = self
            .history
            .previous(plugin_id.as_str())
            .ok_or_else(|| {
                HotEngineError::NotFound(format!("no previous version for plugin {plugin_id}"))
            })?;

        let config = previous.to_config();
        config.validate()?;

        if self.contains(plugin_id).await {
            self.unload_plugin(plugin_id).await?;
        }

        self.load_plugin(plugin_id.clone(), config.clone()).await?;

        Ok(config)
    }
}
