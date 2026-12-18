use std::time::Duration;

use hot_engine::{
    RolloutConfig, RolloutRegistry, RolloutStage, DEFAULT_ROLLBACK_FAILURE_RATE,
    DEFAULT_ROLLOUT_PERCENT,
};
use hot_engine_api::PluginId;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

// --------------------------------------------------
// 配置
// --------------------------------------------------

#[test]
fn test_default_config() {
    let config = RolloutConfig::default();

    assert_eq!(config.percent(), DEFAULT_ROLLOUT_PERCENT);
    assert_eq!(config.rollback_failure_rate(), DEFAULT_ROLLBACK_FAILURE_RATE);
    assert!(config.window() > Duration::ZERO);
}

#[test]
fn test_percent_over_100_is_rejected() {
    assert!(RolloutConfig::new(101).is_err());
    assert!(RolloutConfig::new(100).is_ok());
    assert!(RolloutConfig::new(0).is_ok());
}

#[test]
fn test_zero_window_is_rejected() {
    assert!(RolloutConfig::new(5).unwrap().with_window(Duration::ZERO).is_err());
}

#[test]
fn test_invalid_failure_rate_is_rejected() {
    let config = RolloutConfig::new(5).unwrap();

    assert!(config.with_rollback_failure_rate(-0.1).is_err());
    assert!(config.with_rollback_failure_rate(1.1).is_err());
    assert!(config.with_rollback_failure_rate(f64::NAN).is_err());
    assert!(config.with_rollback_failure_rate(0.5).is_ok());
}

// --------------------------------------------------
// 会话生命周期
// --------------------------------------------------

#[test]
fn test_start_creates_rolling_session() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    let session = registry.start(&id, RolloutConfig::new(10).unwrap()).unwrap();

    assert_eq!(session.stage, RolloutStage::Rolling);
    assert_eq!(session.candidate_calls, 0);
    assert_eq!(session.candidate_failures, 0);
    assert!(session.stage.is_active());
}

#[test]
fn test_duplicate_active_rollout_is_rejected() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(10).unwrap()).unwrap();

    assert!(registry.start(&id, RolloutConfig::new(20).unwrap()).is_err());
}

#[test]
fn test_restart_after_promote_is_allowed() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(10).unwrap()).unwrap();
    registry.promote(&id).unwrap();

    assert!(registry.start(&id, RolloutConfig::new(20).unwrap()).is_ok());
}

#[test]
fn test_promote_and_rollback_transition_stage() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(10).unwrap()).unwrap();

    assert_eq!(registry.promote(&id).unwrap().stage, RolloutStage::Promoted);
    assert_eq!(registry.rollback(&id).unwrap().stage, RolloutStage::RolledBack);
}

#[test]
fn test_transition_on_unknown_plugin_fails() {
    let registry = RolloutRegistry::new();

    assert!(registry.promote(&plugin("missing")).is_err());
    assert!(registry.rollback(&plugin("missing")).is_err());
}

// --------------------------------------------------
// 流量分流
// --------------------------------------------------

#[test]
fn test_no_session_means_no_candidate_traffic() {
    let registry = RolloutRegistry::new();

    assert!(!registry.should_use_candidate(&plugin("a")));
}

#[test]
fn test_zero_percent_sends_no_traffic_to_candidate() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(0).unwrap()).unwrap();

    assert!(!registry.should_use_candidate(&id));
}

#[test]
fn test_full_percent_sends_all_traffic_to_candidate() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(100).unwrap()).unwrap();

    assert!(registry.should_use_candidate(&id));
}

#[test]
fn test_promoted_session_stops_splitting() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(100).unwrap()).unwrap();
    registry.promote(&id).unwrap();

    assert!(
        !registry.should_use_candidate(&id),
        "a promoted rollout must not keep splitting traffic"
    );
}

#[test]
fn test_rolled_back_session_stops_splitting() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(100).unwrap()).unwrap();
    registry.rollback(&id).unwrap();

    assert!(!registry.should_use_candidate(&id));
}

// --------------------------------------------------
// 指标与自动决策
// --------------------------------------------------

#[test]
fn test_candidate_failure_rate_is_tracked() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(10).unwrap()).unwrap();

    registry.record_candidate(&id, true);
    registry.record_candidate(&id, true);
    registry.record_candidate(&id, false);

    let session = registry.session(&id).unwrap();

    assert_eq!(session.candidate_calls, 3);
    assert_eq!(session.candidate_failures, 1);
    assert!((session.candidate_failure_rate() - 1.0 / 3.0).abs() < 1e-9);
}

#[test]
fn test_high_failure_rate_triggers_rollback() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    let config = RolloutConfig::new(10)
        .unwrap()
        .with_rollback_failure_rate(0.2)
        .unwrap()
        .with_min_samples(4);

    registry.start(&id, config).unwrap();

    for _ in 0..3 {
        registry.record_candidate(&id, false);
    }
    registry.record_candidate(&id, true);

    let session = registry.evaluate(&id).unwrap().unwrap();

    assert_eq!(session.stage, RolloutStage::RolledBack);
}

#[test]
fn test_insufficient_samples_keeps_rolling() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    let config = RolloutConfig::new(10)
        .unwrap()
        .with_rollback_failure_rate(0.2)
        .unwrap()
        .with_min_samples(10);

    registry.start(&id, config).unwrap();

    registry.record_candidate(&id, false);

    assert!(
        registry.evaluate(&id).unwrap().is_none(),
        "evaluation must wait for enough samples"
    );
}

#[test]
fn test_healthy_candidate_promotes_after_window() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    let config = RolloutConfig::new(10)
        .unwrap()
        .with_window(Duration::from_millis(1))
        .unwrap()
        .with_min_samples(2);

    registry.start(&id, config).unwrap();

    registry.record_candidate(&id, true);
    registry.record_candidate(&id, true);

    std::thread::sleep(Duration::from_millis(5));

    let session = registry.evaluate(&id).unwrap().unwrap();

    assert_eq!(session.stage, RolloutStage::Promoted);
}

#[test]
fn test_evaluate_on_unknown_plugin_fails() {
    let registry = RolloutRegistry::new();

    assert!(registry.evaluate(&plugin("missing")).is_err());
}

// --------------------------------------------------
// 观测
// --------------------------------------------------

#[test]
fn test_remove_and_tracked_count() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(10).unwrap()).unwrap();

    assert_eq!(registry.tracked_plugins(), 1);
    assert!(registry.remove(&id));
    assert!(!registry.remove(&id));
    assert_eq!(registry.tracked_plugins(), 0);
}

#[test]
fn test_to_text_reports_stage() {
    let registry = RolloutRegistry::new();
    let id = plugin("a");

    registry.start(&id, RolloutConfig::new(10).unwrap()).unwrap();

    let text = registry.to_text();

    assert!(text.contains("'a'"));
    assert!(text.contains("rolling"));
}

#[test]
fn test_empty_registry_text() {
    assert_eq!(RolloutRegistry::new().to_text(), "rollout: no sessions");
}
