//! 清单更新策略的纯逻辑测试。
//!
//! 这些用例不加载 Wasm，只验证「清单 + 当前记录 -> 更新计划」的决策表，
//! 用来固化自动更新 / 一次性导入 / 补丁热更新的语义。

use std::path::PathBuf;

use hot_engine_api::{PluginMode, PluginSpec};
use hot_engine_core::{PluginRecord, PluginUpdatePlan, UpdateReason, plan_update};

// --------------------------------------------------
// Test Helpers
// --------------------------------------------------

fn record(version: &str, patch: &str, mode: PluginMode) -> PluginRecord {
    PluginRecord {
        id: "coupon".to_string(),
        wasm_path: PathBuf::from("v1.wasm"),
        version: version.to_string(),
        patch: patch.to_string(),
        business: None,
        mode,
    }
}

fn spec(version: &str, patch: &str, mode: PluginMode) -> PluginSpec {
    PluginSpec::new("coupon", "v2.wasm", version)
        .with_patch(patch)
        .with_mode(mode)
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

/// 未注册的插件始终执行首次加载。
#[test]
fn test_unknown_plugin_plans_load() {
    let plan = plan_update(None, &spec("1.0.0", "1.0.0", PluginMode::Auto));

    assert_eq!(plan, PluginUpdatePlan::Load);
}

/// 已经通过 load_plugin 直接加载（无版本记录）的插件，
/// 首次出现在清单中时会补齐记录。
#[test]
fn test_unversioned_record_plans_reload() {
    let record = PluginRecord::unversioned("coupon", PathBuf::from("v1.wasm"), None);

    assert!(!record.is_versioned());

    let plan = plan_update(Some(&record), &spec("1.0.0", "1.0.0", PluginMode::Auto));

    assert_eq!(
        plan,
        PluginUpdatePlan::Reload {
            reason: UpdateReason::Version
        }
    );
}

/// auto 插件业务版本变化时自动热更新。
#[test]
fn test_auto_version_change_hot_updates() {
    let record = record("1.0.0", "1.0.0", PluginMode::Auto);

    let plan = plan_update(Some(&record), &spec("1.1.0", "1.1.0", PluginMode::Auto));

    assert_eq!(
        plan,
        PluginUpdatePlan::Reload {
            reason: UpdateReason::Version
        }
    );
}

/// auto 插件同业务版本的补丁变化同样自动热更新。
#[test]
fn test_auto_patch_change_hot_updates() {
    let record = record("1.0.0", "1.0.0", PluginMode::Auto);

    let plan = plan_update(Some(&record), &spec("1.0.0", "1.0.1", PluginMode::Auto));

    assert_eq!(
        plan,
        PluginUpdatePlan::Reload {
            reason: UpdateReason::Patch
        }
    );
}

/// one_time 插件业务版本变化时不会自动升级。
#[test]
fn test_one_time_version_change_requires_manual_upgrade() {
    let record = record("1.0.0", "1.0.0", PluginMode::OneTime);

    let plan = plan_update(Some(&record), &spec("1.1.0", "1.1.0", PluginMode::OneTime));

    assert_eq!(plan, PluginUpdatePlan::ManualUpgradeRequired);
}

/// one_time 插件显式声明 allow_patch_hotfix 后，补丁变化自动热更新。
#[test]
fn test_one_time_patch_hotfix_allowed() {
    let record = record("1.0.0", "1.0.0", PluginMode::OneTime);

    let spec = spec("1.0.0", "1.0.1", PluginMode::OneTime).with_patch_hotfix();

    let plan = plan_update(Some(&record), &spec);

    assert_eq!(
        plan,
        PluginUpdatePlan::Reload {
            reason: UpdateReason::Patch
        }
    );
}

/// one_time 插件未声明 allow_patch_hotfix 时，补丁变化被跳过。
#[test]
fn test_one_time_patch_hotfix_disabled() {
    let record = record("1.0.0", "1.0.0", PluginMode::OneTime);

    let plan = plan_update(Some(&record), &spec("1.0.0", "1.0.1", PluginMode::OneTime));

    assert_eq!(plan, PluginUpdatePlan::PatchHotfixDisabled);
}

/// 版本与补丁都未变化时无需更新。
#[test]
fn test_same_version_and_patch_is_up_to_date() {
    let record = record("1.0.0", "1.0.0", PluginMode::OneTime);

    let plan = plan_update(Some(&record), &spec("1.0.0", "1.0.0", PluginMode::OneTime));

    assert_eq!(plan, PluginUpdatePlan::UpToDate);
}

/// 未显式填写 patch 时，patch 等同于业务版本。
#[test]
fn test_missing_patch_falls_back_to_version() {
    let record = record("1.0.0", "1.0.0", PluginMode::Auto);

    let spec = PluginSpec::new("coupon", "v1.wasm", "1.0.0");

    assert_eq!(spec.effective_patch(), "1.0.0");
    assert_eq!(
        plan_update(Some(&record), &spec),
        PluginUpdatePlan::UpToDate
    );
}
