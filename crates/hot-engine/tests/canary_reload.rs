use std::sync::Arc;

use hot_engine::{
    CanaryReloader, RolloutConfig, RolloutRegistry, RolloutStage, DEFAULT_ROLLOUT_PERCENT,
};
use hot_engine_api::PluginId;
use hot_engine_core::PluginManager;
use hot_engine_runtime::ExtismPluginRuntime;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

fn reloader() -> CanaryReloader {
    let runtime = Arc::new(ExtismPluginRuntime::new());
    let manager = Arc::new(PluginManager::new(runtime));

    CanaryReloader::new(manager, Arc::new(RolloutRegistry::new()))
}

// --------------------------------------------------
// 构造
// --------------------------------------------------

#[test]
fn test_new_reloader_has_no_sessions() {
    let reloader = reloader();

    assert_eq!(reloader.rollouts().tracked_plugins(), 0);
    assert_eq!(reloader.to_text(), "rollout: no sessions");
}

#[test]
fn test_manager_is_exposed() {
    let reloader = reloader();

    assert!(Arc::strong_count(reloader.manager()) >= 1);
}

// --------------------------------------------------
// 分流判定
// --------------------------------------------------

#[test]
fn test_no_session_means_no_candidate_traffic() {
    let reloader = reloader();

    assert!(!reloader.should_use_candidate(&plugin("a")));
    assert!(!reloader.is_rolling(&plugin("a")));
}

#[test]
fn test_session_started_directly_is_visible() {
    let reloader = reloader();
    let id = plugin("a");

    reloader
        .rollouts()
        .start(&id, RolloutConfig::new(100).unwrap())
        .unwrap();

    assert!(reloader.should_use_candidate(&id));
    assert!(reloader.is_rolling(&id));
}

#[test]
fn test_zero_percent_rollout_sends_no_candidate_traffic() {
    let reloader = reloader();
    let id = plugin("a");

    reloader
        .rollouts()
        .start(&id, RolloutConfig::new(0).unwrap())
        .unwrap();

    assert!(!reloader.should_use_candidate(&id));
    assert!(reloader.is_rolling(&id));
}

// --------------------------------------------------
// 指标与决策
// --------------------------------------------------

#[test]
fn test_record_candidate_accumulates() {
    let reloader = reloader();
    let id = plugin("a");

    reloader
        .rollouts()
        .start(&id, RolloutConfig::new(10).unwrap())
        .unwrap();

    reloader.record_candidate(&id, true);
    reloader.record_candidate(&id, false);

    let session = reloader.session(&id).unwrap();

    assert_eq!(session.candidate_calls, 2);
    assert_eq!(session.candidate_failures, 1);
}

#[test]
fn test_record_candidate_on_unknown_plugin_is_ignored() {
    let reloader = reloader();

    reloader.record_candidate(&plugin("missing"), true);

    assert_eq!(reloader.rollouts().tracked_plugins(), 0);
}

#[test]
fn test_promote_transitions_stage() {
    let reloader = reloader();
    let id = plugin("a");

    reloader
        .rollouts()
        .start(&id, RolloutConfig::new(10).unwrap())
        .unwrap();

    assert_eq!(reloader.promote(&id).unwrap().stage, RolloutStage::Promoted);
    assert!(!reloader.is_rolling(&id));
}

#[test]
fn test_rollback_transitions_stage() {
    let reloader = reloader();
    let id = plugin("a");

    reloader
        .rollouts()
        .start(&id, RolloutConfig::new(10).unwrap())
        .unwrap();

    assert_eq!(
        reloader.rollback(&id).unwrap().stage,
        RolloutStage::RolledBack
    );
    assert!(!reloader.is_rolling(&id));
}

#[test]
fn test_evaluate_rolls_back_on_high_failure_rate() {
    let reloader = reloader();
    let id = plugin("a");

    let config = RolloutConfig::new(10)
        .unwrap()
        .with_rollback_failure_rate(0.2)
        .unwrap()
        .with_min_samples(4);

    reloader.rollouts().start(&id, config).unwrap();

    for _ in 0..3 {
        reloader.record_candidate(&id, false);
    }
    reloader.record_candidate(&id, true);

    let session = reloader.evaluate(&id).unwrap().unwrap();

    assert_eq!(session.stage, RolloutStage::RolledBack);
}

#[test]
fn test_evaluate_waits_for_samples() {
    let reloader = reloader();
    let id = plugin("a");

    let config = RolloutConfig::new(10)
        .unwrap()
        .with_min_samples(10);

    reloader.rollouts().start(&id, config).unwrap();

    reloader.record_candidate(&id, false);

    assert!(reloader.evaluate(&id).unwrap().is_none());
}

#[test]
fn test_evaluate_on_unknown_plugin_fails() {
    let reloader = reloader();

    assert!(reloader.evaluate(&plugin("missing")).is_err());
}

// --------------------------------------------------
// 结束与清理
// --------------------------------------------------

#[test]
fn test_finish_removes_session() {
    let reloader = reloader();
    let id = plugin("a");

    reloader
        .rollouts()
        .start(&id, RolloutConfig::new(10).unwrap())
        .unwrap();

    assert!(reloader.finish(&id));
    assert!(!reloader.finish(&id));
    assert_eq!(reloader.rollouts().tracked_plugins(), 0);
}

#[test]
fn test_to_text_reports_rolling_stage() {
    let reloader = reloader();
    let id = plugin("a");

    reloader
        .rollouts()
        .start(&id, RolloutConfig::new(DEFAULT_ROLLOUT_PERCENT).unwrap())
        .unwrap();

    let text = reloader.to_text();

    assert!(text.contains("'a'"));
    assert!(text.contains("rolling"));
}

// --------------------------------------------------
// 校验
// --------------------------------------------------

#[test]
fn test_empty_plugin_id_is_rejected() {
    assert!(hot_engine::validate_canary_plugin_id(&plugin("")).is_err());
    assert!(hot_engine::validate_canary_plugin_id(&plugin("   ")).is_err());
}

#[test]
fn test_normal_plugin_id_is_accepted() {
    assert!(hot_engine::validate_canary_plugin_id(&plugin("coupon")).is_ok());
}

#[test]
fn test_overlong_plugin_id_is_rejected() {
    let long = "a".repeat(200);

    assert!(hot_engine::validate_canary_plugin_id(&plugin(&long)).is_err());
}
