/// 单个插件的清单应用结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginOutcome {
    /// 首次加载。
    Loaded,

    /// 业务版本热更新。
    HotUpdated {
        from_version: String,
        to_version: String,
    },

    /// 同业务版本的补丁热更新。
    PatchHotfixed {
        from_patch: String,
        to_patch: String,
    },

    /// 一次性导入插件被显式声明升级。
    ManuallyUpgraded {
        from_version: String,
        to_version: String,
    },

    /// 无需更新。
    UpToDate,

    /// 一次性导入插件需要显式声明升级，本次跳过。
    SkippedManualUpgrade {
        current_version: String,
        target_version: String,
    },

    /// 补丁变化但未允许补丁热更新，本次跳过。
    SkippedPatchHotfixDisabled {
        current_patch: String,
        target_patch: String,
    },

    /// 本次操作失败。
    Failed { error: String },
}

impl PluginOutcome {
    /// 机器可读的结果码。
    pub fn code(&self) -> &'static str {
        match self {
            Self::Loaded => "loaded",
            Self::HotUpdated { .. } => "hot_updated",
            Self::PatchHotfixed { .. } => "patch_hotfixed",
            Self::ManuallyUpgraded { .. } => "manually_upgraded",
            Self::UpToDate => "up_to_date",
            Self::SkippedManualUpgrade { .. } => "skipped_manual_upgrade",
            Self::SkippedPatchHotfixDisabled { .. } => "skipped_patch_hotfix_disabled",
            Self::Failed { .. } => "failed",
        }
    }

    /// 是否失败。
    pub fn is_failure(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }

    /// 是否被跳过。
    pub fn is_skipped(&self) -> bool {
        matches!(
            self,
            Self::SkippedManualUpgrade { .. } | Self::SkippedPatchHotfixDisabled { .. }
        )
    }

    /// 可读描述，用于日志与 JSON 报告。
    pub fn description(&self) -> String {
        match self {
            Self::Loaded => "loaded".to_string(),

            Self::HotUpdated {
                from_version,
                to_version,
            } => format!("hot_updated {from_version} -> {to_version}"),

            Self::PatchHotfixed {
                from_patch,
                to_patch,
            } => format!("patch_hotfixed {from_patch} -> {to_patch}"),

            Self::ManuallyUpgraded {
                from_version,
                to_version,
            } => format!("manually_upgraded {from_version} -> {to_version}"),

            Self::UpToDate => "up_to_date".to_string(),

            Self::SkippedManualUpgrade {
                current_version,
                target_version,
            } => {
                format!("skipped_manual_upgrade {current_version} -> {target_version}")
            }

            Self::SkippedPatchHotfixDisabled {
                current_patch,
                target_patch,
            } => {
                format!("skipped_patch_hotfix_disabled {current_patch} -> {target_patch}")
            }

            Self::Failed { error } => format!("failed: {error}"),
        }
    }
}

/// 单个插件的清单应用报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginApplyReport {
    /// 插件 ID。
    pub plugin_id: String,

    /// 应用结果。
    pub outcome: PluginOutcome,
}

/// 整个清单的应用报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManifestApplyReport {
    /// 每个插件的处理结果。
    pub entries: Vec<PluginApplyReport>,

    /// 首次加载数量。
    pub loaded: usize,

    /// 业务版本热更新数量。
    pub hot_updated: usize,

    /// 补丁热更新数量。
    pub patch_hotfixed: usize,

    /// 无需更新数量。
    pub up_to_date: usize,

    /// 跳过数量。
    pub skipped: usize,

    /// 失败数量。
    pub failed: usize,
}

impl ManifestApplyReport {
    /// 根据条目统计生成报告。
    pub fn new(entries: Vec<PluginApplyReport>) -> Self {
        let mut report = Self {
            entries,
            ..Self::default()
        };

        for entry in &report.entries {
            match &entry.outcome {
                PluginOutcome::Loaded => report.loaded += 1,
                PluginOutcome::HotUpdated { .. } | PluginOutcome::ManuallyUpgraded { .. } => {
                    report.hot_updated += 1;
                }
                PluginOutcome::PatchHotfixed { .. } => report.patch_hotfixed += 1,
                PluginOutcome::UpToDate => report.up_to_date += 1,
                PluginOutcome::SkippedManualUpgrade { .. }
                | PluginOutcome::SkippedPatchHotfixDisabled { .. } => report.skipped += 1,
                PluginOutcome::Failed { .. } => report.failed += 1,
            }
        }

        report
    }

    /// 是否全部成功（允许跳过，不允许失败）。
    pub fn is_success(&self) -> bool {
        self.failed == 0
    }

    /// 失败条目。
    pub fn failures(&self) -> impl Iterator<Item = &PluginApplyReport> {
        self.entries
            .iter()
            .filter(|entry| entry.outcome.is_failure())
    }
}
