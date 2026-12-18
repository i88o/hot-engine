use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use hot_engine::{
    CallBudget, HotEngine, HotEngineError, InventoryEntry, PluginConfig, PluginId, PluginInventory,
    RecoveryPlanner, RollbackStack, VersionRecord, DEFAULT_ROLLBACK_DEPTH, MAX_ROLLBACK_DEPTH,
};

fn wasm_path(version: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/wasm-plugin/artifacts")
        .join(format!("{version}.wasm"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("hot-engine-budget-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

// --------------------------------------------------
// CallBudget
// --------------------------------------------------

#[test]
fn budget_is_unlimited_by_default() {
    let budget = CallBudget::new();

    assert!(budget.is_unlimited());
    assert!(!budget.has_fuel_limit());
    assert!(!budget.has_duration_limit());
    assert!(budget.validate().is_ok());
    assert!(budget.to_text().contains("unlimited"));
}

#[test]
fn budget_rejects_zero_limits() {
    assert!(CallBudget::new().with_fuel(0).is_err());
    assert!(CallBudget::new().with_duration(Duration::ZERO).is_err());
    assert!(CallBudget::new().with_duration_ms(0).is_err());
}

#[test]
fn budget_accepts_positive_limits() {
    let budget = CallBudget::new()
        .with_fuel(1_000)
        .unwrap()
        .with_duration_ms(250)
        .unwrap();

    assert_eq!(budget.max_fuel(), Some(1_000));
    assert_eq!(budget.max_duration(), Some(Duration::from_millis(250)));
    assert!(!budget.is_unlimited());

    let text = budget.to_text();

    assert!(text.contains("1000 instructions"));
    assert!(text.contains("250 ms"));
}

// --------------------------------------------------
// 引擎预算表
// --------------------------------------------------

#[test]
fn engine_budget_resolves_override_then_default() {
    let engine = HotEngine::new();
    let plugin = PluginId::new("budgeted");

    assert!(engine.effective_budget(&plugin).is_unlimited());

    engine
        .set_default_budget(CallBudget::new().with_fuel(5_000).unwrap())
        .unwrap();

    assert_eq!(engine.effective_budget(&plugin).max_fuel(), Some(5_000));

    engine
        .set_plugin_budget(&plugin, CallBudget::new().with_duration_ms(100).unwrap())
        .unwrap();

    let effective = engine.effective_budget(&plugin);

    assert_eq!(effective.max_fuel(), None);
    assert_eq!(effective.max_duration(), Some(Duration::from_millis(100)));
    assert_eq!(engine.budget().override_count(), 1);

    assert!(engine.clear_plugin_budget(&plugin));
    assert!(!engine.clear_plugin_budget(&plugin));
    assert_eq!(engine.effective_budget(&plugin).max_fuel(), Some(5_000));
}

#[tokio::test]
async fn engine_rejects_unlimited_budget_validation() {
    let budget = CallBudget::new();

    assert!(HotEngine::validate_budget(&budget).is_err());

    let limited = CallBudget::new().with_fuel(10).unwrap();

    assert!(HotEngine::validate_budget(&limited).is_ok());
}

// --------------------------------------------------
// 预算真实生效
// --------------------------------------------------

#[tokio::test]
async fn call_with_generous_fuel_succeeds() {
    let engine = HotEngine::new();
    let plugin = PluginId::new("fuel-ok");

    engine
        .load_plugin(plugin.clone(), PluginConfig::new("fuel-ok", wasm_path("v1")))
        .await
        .unwrap();

    let budget = CallBudget::new().with_fuel(10_000_000).unwrap();
    let output = engine
        .call_with_budget(&plugin, "version", vec![], &budget)
        .await
        .unwrap();

    assert_eq!(output, b"1".to_vec());
}

#[tokio::test]
async fn call_with_tiny_fuel_fails() {
    let engine = HotEngine::new();
    let plugin = PluginId::new("fuel-tiny");

    engine
        .load_plugin(
            plugin.clone(),
            PluginConfig::new("fuel-tiny", wasm_path("v1")),
        )
        .await
        .unwrap();

    let budget = CallBudget::new().with_fuel(1).unwrap();
    let result = engine
        .call_with_budget(&plugin, "version", vec![], &budget)
        .await;

    assert!(result.is_err());

    let output = engine.call(&plugin, "version", vec![]).await.unwrap();

    assert_eq!(output, b"1".to_vec());
}

#[tokio::test]
async fn plugin_budget_applies_to_plain_call() {
    let engine = HotEngine::new();
    let plugin = PluginId::new("fuel-plugin");

    engine
        .load_plugin(
            plugin.clone(),
            PluginConfig::new("fuel-plugin", wasm_path("v1")),
        )
        .await
        .unwrap();

    engine
        .set_plugin_budget(&plugin, CallBudget::new().with_fuel(1).unwrap())
        .unwrap();

    assert!(engine.call(&plugin, "version", vec![]).await.is_err());

    engine.clear_plugin_budget(&plugin);

    let output = engine.call(&plugin, "version", vec![]).await.unwrap();

    assert_eq!(output, b"1".to_vec());
}

#[tokio::test]
async fn duration_budget_interrupts_call() {
    let engine = HotEngine::new();
    let plugin = PluginId::new("slow");

    engine
        .load_plugin(plugin.clone(), PluginConfig::new("slow", wasm_path("v1")))
        .await
        .unwrap();

    let budget = CallBudget::new().with_duration(Duration::from_micros(1)).unwrap();
    let error = engine
        .call_with_budget(&plugin, "version", vec![], &budget)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("call budget"));
}

// --------------------------------------------------
// 版本记录与回滚栈
// --------------------------------------------------

#[test]
fn version_record_validation() {
    assert!(VersionRecord::new("", "name", "/tmp/a.wasm").is_err());
    assert!(VersionRecord::new("plugin", "", "/tmp/a.wasm").is_err());
    assert!(VersionRecord::new("plugin", "name", "/").is_err());

    let record = VersionRecord::new("plugin", "name", "/tmp/a.wasm").unwrap();

    assert!(record.version.is_none());
    assert!(record.fingerprint.is_none());

    let record = record.with_version("").with_fingerprint(0xabc);

    assert!(record.version.is_none());
    assert_eq!(record.fingerprint, Some(0xabc));
    assert_eq!(record.to_config().name, "name");
    assert!(record.to_text().contains("fingerprint"));
}

#[test]
fn rollback_stack_tracks_history() {
    let stack = RollbackStack::new();

    assert_eq!(stack.capacity(), DEFAULT_ROLLBACK_DEPTH);

    let first = VersionRecord::new("plugin", "plugin", "/tmp/v1.wasm").unwrap();
    let second = VersionRecord::new("plugin", "plugin", "/tmp/v2.wasm").unwrap();

    assert!(stack.push(first.clone()));
    assert!(!stack.push(first.clone()));
    assert!(stack.push(second.clone()));

    assert_eq!(stack.depth_of("plugin"), 2);
    assert_eq!(stack.current("plugin").unwrap(), second);
    assert_eq!(stack.previous("plugin").unwrap(), first);
    assert_eq!(stack.history("plugin").len(), 2);
    assert_eq!(stack.total_records(), 2);
    assert_eq!(stack.plugins(), vec!["plugin".to_string()]);
    assert!(stack.to_text().contains("plugin"));

    assert_eq!(stack.pop("plugin").unwrap(), second);
    assert_eq!(stack.depth_of("plugin"), 1);
    assert!(stack.previous("plugin").is_none());

    assert_eq!(stack.forget("plugin"), 1);
    assert_eq!(stack.depth_of("plugin"), 0);

    stack.push(first);

    assert_eq!(stack.total_records(), 1);

    stack.clear();

    assert_eq!(stack.total_records(), 0);
}

#[test]
fn rollback_stack_evicts_oldest_beyond_capacity() {
    let stack = RollbackStack::with_depth(2).unwrap();

    for index in 1..=3 {
        let record =
            VersionRecord::new("plugin", "plugin", format!("/tmp/v{index}.wasm")).unwrap();

        assert!(stack.push(record));
    }

    let history = stack.history("plugin");

    assert_eq!(history.len(), 2);
    assert!(history[0].wasm_path.ends_with("v2.wasm"));
    assert!(history[1].wasm_path.ends_with("v3.wasm"));
}

#[test]
fn rollback_stack_rejects_invalid_depth() {
    assert!(RollbackStack::with_depth(0).is_err());
    assert!(RollbackStack::with_depth(MAX_ROLLBACK_DEPTH + 1).is_err());
    assert!(RollbackStack::with_depth(MAX_ROLLBACK_DEPTH).is_ok());
}

// --------------------------------------------------
// 清单恢复
// --------------------------------------------------

#[test]
fn recovery_planner_skips_disabled_and_missing() {
    let dir = temp_dir("planner");
    let real = wasm_path("v1").to_string_lossy().to_string();

    let mut inventory = PluginInventory::new();

    inventory
        .upsert(InventoryEntry::new("good", real.clone()).unwrap())
        .unwrap();
    inventory
        .upsert(InventoryEntry::new("off", real.clone()).unwrap().disabled())
        .unwrap();
    inventory
        .upsert(
            InventoryEntry::new(
                "missing",
                dir.join("none.wasm").to_string_lossy().to_string(),
            )
            .unwrap(),
        )
        .unwrap();

    let plan = RecoveryPlanner::plan(&inventory).unwrap();

    assert_eq!(plan.len(), 1);
    assert_eq!(plan.entries()[0].plugin_id.as_str(), "good");
    assert_eq!(plan.skipped().len(), 2);
    assert!(plan.to_text().contains("load good"));
    assert!(plan.to_text().contains("skip"));
}

#[tokio::test]
async fn engine_restore_from_inventory_loads_plugins() {
    let mut inventory = PluginInventory::new();

    inventory
        .upsert(
            InventoryEntry::new("restored", wasm_path("v1").to_string_lossy().to_string())
                .unwrap()
                .with_version("1.0.0"),
        )
        .unwrap();

    let engine = HotEngine::new();
    let report = engine.restore_from_inventory(&inventory).await.unwrap();

    assert_eq!(report.restored_count(), 1);
    assert!(report.is_success());
    assert!(report.to_text().contains("restored"));

    let plugin = PluginId::new("restored");

    assert!(engine.contains(&plugin).await);
    assert_eq!(
        engine.call(&plugin, "version", vec![]).await.unwrap(),
        b"1".to_vec()
    );

    let again = engine.restore_from_inventory(&inventory).await.unwrap();

    assert_eq!(again.restored_count(), 0);
    assert_eq!(again.skipped().len(), 1);
}

#[tokio::test]
async fn engine_restore_reports_failures() {
    let mut inventory = PluginInventory::new();

    inventory
        .upsert(
            InventoryEntry::new("broken", wasm_path("broken").to_string_lossy().to_string()).unwrap(),
        )
        .unwrap();

    let engine = HotEngine::new();
    let report = engine.restore_from_inventory(&inventory).await.unwrap();

    assert_eq!(report.restored_count(), 0);
    assert_eq!(report.failed_count(), 1);
    assert!(!report.is_success());
    assert!(report.to_text().contains("failed"));
}

// --------------------------------------------------
// 回滚
// --------------------------------------------------

#[tokio::test]
async fn engine_history_records_loads_and_rollback() {
    let engine = HotEngine::new();
    let plugin = PluginId::new("roll");

    engine
        .load_plugin(plugin.clone(), PluginConfig::new("roll", wasm_path("v1")))
        .await
        .unwrap();

    engine
        .reload_plugin(
            &plugin,
            PluginConfig::new("roll", wasm_path("v2")),
            "version",
            vec![],
        )
        .await
        .unwrap();

    assert_eq!(engine.version_history(&plugin).len(), 2);
    assert_eq!(engine.history().depth_of("roll"), 2);

    let config = engine.rollback_to_previous(&plugin).await.unwrap();

    assert_eq!(config.wasm_path, wasm_path("v1"));
    assert_eq!(
        engine.call(&plugin, "version", vec![]).await.unwrap(),
        b"1".to_vec()
    );
}

#[tokio::test]
async fn engine_rollback_without_history_fails() {
    let engine = HotEngine::new();
    let error = engine
        .rollback_to_previous(&PluginId::new("unknown"))
        .await
        .unwrap_err();

    assert!(matches!(error, HotEngineError::NotFound(_)));
}
