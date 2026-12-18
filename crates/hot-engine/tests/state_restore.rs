use std::time::Duration;

use hot_engine::{
    CallBudget, ConcurrencyRegistry, EngineState, PluginState, RolloutRegistry, RolloutStage,
    ENGINE_STATE_HEADER,
};
use hot_engine_api::PluginId;

fn plugin(name: &str) -> PluginId {
    PluginId::from(name)
}

// --------------------------------------------------
// 构造与校验
// --------------------------------------------------

#[test]
fn test_new_state_has_defaults() {
    let state = PluginState::new("a", "plugins/a.wasm").unwrap();

    assert_eq!(state.plugin_id, "a");
    assert_eq!(state.wasm_path, "plugins/a.wasm");
    assert!(state.enabled);
    assert!(state.version.is_none());
    assert!(state.fuel.is_none());
    assert!(state.concurrency_limit.is_none());
}

#[test]
fn test_empty_wasm_path_is_rejected() {
    assert!(PluginState::new("a", "").is_err());
    assert!(PluginState::new("a", "   ").is_err());
}

#[test]
fn test_multiline_wasm_path_is_rejected() {
    assert!(PluginState::new("a", "plugins/a.wasm\nplugins/b.wasm").is_err());
}

#[test]
fn test_empty_plugin_id_is_rejected() {
    assert!(PluginState::new("", "plugins/a.wasm").is_err());
}

#[test]
fn test_zero_concurrency_limit_is_rejected() {
    let state = PluginState::new("a", "plugins/a.wasm")
        .unwrap()
        .with_concurrency_limit(0);

    assert!(state.validate().is_err());
}

#[test]
fn test_rollout_percent_over_100_is_rejected() {
    let state = PluginState::new("a", "plugins/a.wasm")
        .unwrap()
        .with_rollout(101, RolloutStage::Rolling);

    assert!(state.validate().is_err());
}

// --------------------------------------------------
// 预算还原
// --------------------------------------------------

#[test]
fn test_budget_round_trip() {
    let budget = CallBudget::new()
        .with_fuel(1_000_000)
        .unwrap()
        .with_duration(Duration::from_millis(500))
        .unwrap();

    let state = PluginState::new("a", "plugins/a.wasm")
        .unwrap()
        .with_budget(&budget);

    let restored = state.to_budget().unwrap().unwrap();

    assert_eq!(restored.max_fuel(), Some(1_000_000));
    assert_eq!(restored.max_duration(), Some(Duration::from_millis(500)));
}

#[test]
fn test_no_budget_restores_to_none() {
    let state = PluginState::new("a", "plugins/a.wasm").unwrap();

    assert!(state.to_budget().unwrap().is_none());
}

#[test]
fn test_fuel_only_budget_round_trip() {
    let budget = CallBudget::new().with_fuel(42).unwrap();

    let state = PluginState::new("a", "plugins/a.wasm")
        .unwrap()
        .with_budget(&budget);

    let restored = state.to_budget().unwrap().unwrap();

    assert_eq!(restored.max_fuel(), Some(42));
    assert!(restored.max_duration().is_none());
}

// --------------------------------------------------
// 灰度还原
// --------------------------------------------------

#[test]
fn test_rollout_config_round_trip() {
    let state = PluginState::new("a", "plugins/a.wasm")
        .unwrap()
        .with_rollout(25, RolloutStage::Rolling);

    let config = state.to_rollout_config().unwrap().unwrap();

    assert_eq!(config.percent(), 25);
}

#[test]
fn test_no_rollout_restores_to_none() {
    let state = PluginState::new("a", "plugins/a.wasm").unwrap();

    assert!(state.to_rollout_config().unwrap().is_none());
}

// --------------------------------------------------
// 文本序列化
// --------------------------------------------------

#[test]
fn test_text_starts_with_header() {
    let state = EngineState::new();

    assert!(state.to_text().starts_with(ENGINE_STATE_HEADER));
}

#[test]
fn test_full_round_trip_through_text() {
    let mut state = EngineState::new();

    let plugin_state = PluginState::new("coupon", "plugins/coupon.wasm")
        .unwrap()
        .with_version("1.2.3")
        .with_budget(&CallBudget::new().with_fuel(5000).unwrap())
        .with_concurrency_limit(4)
        .with_rollout(10, RolloutStage::Rolling);

    state.upsert(plugin_state).unwrap();

    let parsed = EngineState::parse(&state.to_text()).unwrap();

    let restored = parsed.get("coupon").unwrap();

    assert_eq!(restored.wasm_path, "plugins/coupon.wasm");
    assert_eq!(restored.version.as_deref(), Some("1.2.3"));
    assert_eq!(restored.fuel, Some(5000));
    assert_eq!(restored.concurrency_limit, Some(4));
    assert_eq!(restored.rollout_percent, Some(10));
    assert_eq!(restored.rollout_stage.as_deref(), Some("rolling"));
}

#[test]
fn test_disabled_flag_round_trip() {
    let mut state = EngineState::new();

    state
        .upsert(PluginState::new("a", "plugins/a.wasm").unwrap().disabled())
        .unwrap();

    let parsed = EngineState::parse(&state.to_text()).unwrap();

    assert!(!parsed.get("a").unwrap().enabled);
}

#[test]
fn test_unknown_key_is_rejected() {
    let text = format!("{ENGINE_STATE_HEADER}\n\n[plugin.a]\npath = a.wasm\nbogus = 1\n");

    assert!(EngineState::parse(&text).is_err());
}

#[test]
fn test_property_outside_section_is_rejected() {
    let text = format!("{ENGINE_STATE_HEADER}\npath = a.wasm\n");

    assert!(EngineState::parse(&text).is_err());
}

#[test]
fn test_invalid_section_name_is_rejected() {
    let text = format!("{ENGINE_STATE_HEADER}\n\n[wrong.a]\npath = a.wasm\n");

    assert!(EngineState::parse(&text).is_err());
}

#[test]
fn test_invalid_number_is_rejected() {
    let text = format!("{ENGINE_STATE_HEADER}\n\n[plugin.a]\npath = a.wasm\nfuel = abc\n");

    assert!(EngineState::parse(&text).is_err());
}

#[test]
fn test_comments_and_blank_lines_are_ignored() {
    let text = format!(
        "{ENGINE_STATE_HEADER}\n\n# a comment\n\n[plugin.a]\npath = a.wasm\n"
    );

    let parsed = EngineState::parse(&text).unwrap();

    assert_eq!(parsed.len(), 1);
}

// --------------------------------------------------
// 与清单互转
// --------------------------------------------------

#[test]
fn test_inventory_round_trip() {
    let mut state = EngineState::new();

    state
        .upsert(
            PluginState::new("a", "plugins/a.wasm")
                .unwrap()
                .with_version("1.0.0"),
        )
        .unwrap();

    let inventory = state.to_inventory().unwrap();

    assert_eq!(inventory.len(), 1);
    assert_eq!(inventory.get("a").unwrap().version.as_deref(), Some("1.0.0"));

    let back = EngineState::from_inventory(&inventory).unwrap();

    assert_eq!(back.get("a").unwrap().wasm_path, "plugins/a.wasm");
}

#[test]
fn test_from_inventory_preserves_disabled_flag() {
    let mut state = EngineState::new();

    state
        .upsert(PluginState::new("a", "plugins/a.wasm").unwrap().disabled())
        .unwrap();

    let inventory = state.to_inventory().unwrap();
    let back = EngineState::from_inventory(&inventory).unwrap();

    assert!(!back.get("a").unwrap().enabled);
}

// --------------------------------------------------
// 应用到注册表
// --------------------------------------------------

#[test]
fn test_apply_limits_writes_concurrency_and_budgets() {
    let mut state = EngineState::new();

    state
        .upsert(
            PluginState::new("a", "plugins/a.wasm")
                .unwrap()
                .with_concurrency_limit(3)
                .with_budget(&CallBudget::new().with_fuel(999).unwrap()),
        )
        .unwrap();

    let concurrency = ConcurrencyRegistry::new();

    let budgets = state.apply_limits(&concurrency).unwrap();

    assert_eq!(concurrency.limit(&plugin("a")), 3);
    assert_eq!(budgets.len(), 1);
    assert_eq!(budgets[0].1.max_fuel(), Some(999));
}

#[test]
fn test_apply_limits_skips_plugins_without_budget() {
    let mut state = EngineState::new();

    state
        .upsert(PluginState::new("a", "plugins/a.wasm").unwrap())
        .unwrap();

    let concurrency = ConcurrencyRegistry::new();

    assert!(state.apply_limits(&concurrency).unwrap().is_empty());
}

#[test]
fn test_apply_rollouts_restores_stage() {
    let mut state = EngineState::new();

    state
        .upsert(
            PluginState::new("a", "plugins/a.wasm")
                .unwrap()
                .with_rollout(10, RolloutStage::Promoted),
        )
        .unwrap();

    let rollouts = RolloutRegistry::new();

    assert_eq!(state.apply_rollouts(&rollouts).unwrap(), 1);

    let session = rollouts.session(&plugin("a")).unwrap();

    assert_eq!(session.stage, RolloutStage::Promoted);
}

#[test]
fn test_apply_rollouts_skips_plugins_without_rollout() {
    let mut state = EngineState::new();

    state
        .upsert(PluginState::new("a", "plugins/a.wasm").unwrap())
        .unwrap();

    let rollouts = RolloutRegistry::new();

    assert_eq!(state.apply_rollouts(&rollouts).unwrap(), 0);
}

// --------------------------------------------------
// 集合操作
// --------------------------------------------------

#[test]
fn test_upsert_replaces_existing_entry() {
    let mut state = EngineState::new();

    state
        .upsert(PluginState::new("a", "plugins/a.wasm").unwrap())
        .unwrap();
    state
        .upsert(PluginState::new("a", "plugins/a-v2.wasm").unwrap())
        .unwrap();

    assert_eq!(state.len(), 1);
    assert_eq!(state.get("a").unwrap().wasm_path, "plugins/a-v2.wasm");
}

#[test]
fn test_remove_and_plugin_ids() {
    let mut state = EngineState::new();

    state
        .upsert(PluginState::new("b", "plugins/b.wasm").unwrap())
        .unwrap();
    state
        .upsert(PluginState::new("a", "plugins/a.wasm").unwrap())
        .unwrap();

    assert_eq!(state.plugin_ids(), vec!["a", "b"]);
    assert!(state.remove("a").is_some());
    assert!(state.remove("a").is_none());
    assert_eq!(state.len(), 1);
}

#[test]
fn test_empty_state() {
    let state = EngineState::new();

    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
}
