use hot_engine_api::{PluginMode, PluginSpec};

use super::PluginRecord;

/// 需要热更新的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateReason {
    /// 业务版本发生变化。
    Version,

    /// 业务版本相同，补丁版本发生变化。
    Patch,
}

/// 清单与当前记录计算出的更新计划。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginUpdatePlan {
    /// 尚未注册，需要加载。
    Load,

    /// 需要热更新。
    Reload { reason: UpdateReason },

    /// 一次性导入的插件业务版本变化，但未声明升级。
    ManualUpgradeRequired,

    /// 补丁发生变化，但未允许补丁热更新。
    PatchHotfixDisabled,

    /// 版本与补丁均未变化。
    UpToDate,
}

/// 计算单个插件的更新计划。
///
/// 规则：
///
/// - `auto`：业务版本或补丁变化都会自动热更新；
/// - `one_time`：业务版本变化必须显式声明升级（[`PluginUpdatePlan::ManualUpgradeRequired`]）；
/// - `one_time` + `allow_patch_hotfix`：同业务版本的补丁变化会自动热更新。
pub fn plan_update(record: Option<&PluginRecord>, spec: &PluginSpec) -> PluginUpdatePlan {
    let Some(record) = record else {
        return PluginUpdatePlan::Load;
    };

    let current_version = record.version.trim();
    let current_patch = record.patch.trim();

    let target_version = spec.version.trim();
    let target_patch = spec.effective_patch().trim();

    if current_version == target_version && current_patch == target_patch {
        return PluginUpdatePlan::UpToDate;
    }

    if current_version != target_version {
        return match spec.mode {
            PluginMode::Auto => PluginUpdatePlan::Reload {
                reason: UpdateReason::Version,
            },
            PluginMode::OneTime => PluginUpdatePlan::ManualUpgradeRequired,
        };
    }

    // 业务版本相同，只有补丁不同：
    //
    // - `auto`：始终允许补丁热更新；
    // - `one_time`：仅当声明 `allow_patch_hotfix` 时允许，否则跳过。
    match spec.mode {
        PluginMode::Auto => PluginUpdatePlan::Reload {
            reason: UpdateReason::Patch,
        },

        PluginMode::OneTime if spec.allow_patch_hotfix => PluginUpdatePlan::Reload {
            reason: UpdateReason::Patch,
        },

        PluginMode::OneTime => PluginUpdatePlan::PatchHotfixDisabled,
    }
}
