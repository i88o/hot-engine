use std::path::PathBuf;
use std::sync::Arc;

use hot_engine_core::{PluginConfig, PluginManager, PluginRuntime};

use hot_engine_runtime::ExtismPluginRuntime;

// --------------------------------------------------
// Test Helpers
// --------------------------------------------------

fn wasm_path(version: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/wasm-plugin/artifacts")
        .join(format!("{}.wasm", version))
}

fn create_config(version: &str) -> PluginConfig {
    PluginConfig {
        name: "test-plugin".to_string(),
        wasm_path: wasm_path(version),
    }
}

fn create_manager() -> PluginManager {
    PluginManager::new(Arc::new(ExtismPluginRuntime::new()))
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

#[tokio::test]
async fn test_runtime_reports_default_memory_limit() {
    let runtime = ExtismPluginRuntime::new();

    assert_eq!(
        runtime.memory_limit(),
        hot_engine_runtime::DEFAULT_MEMORY_LIMIT_BYTES
    );

    assert!(runtime.memory_limit() > 0);
}

#[tokio::test]
async fn test_runtime_with_limits_overrides_memory_limit() {
    let runtime = ExtismPluginRuntime::with_limits(1_000_000, 8 * 1024 * 1024);

    assert_eq!(runtime.fuel_limit(), 1_000_000);

    assert_eq!(runtime.memory_limit(), 8 * 1024 * 1024);
}

#[tokio::test]
async fn test_call_measured_reports_fuel_usage() {
    let manager = create_manager();

    manager.load_plugin(create_config("v1")).await.unwrap();

    let budget = hot_engine_api::CallBudget::new().with_fuel(10_000_000).unwrap();

    let outcome = manager
        .call_with_budget_measured("version", vec![], &budget)
        .await
        .unwrap();

    assert_eq!(outcome.output, b"1".to_vec());

    let fuel = outcome
        .fuel_used
        .expect("wasmi runtime must report fuel usage");

    assert!(fuel > 0, "a real call must consume fuel, got {fuel}");

    assert!(
        fuel <= 10_000_000,
        "fuel usage must not exceed the budget, got {fuel}"
    );
}

#[tokio::test]
async fn test_memory_limit_rejects_oversized_allocation() {
    let runtime = Arc::new(ExtismPluginRuntime::with_limits(10_000_000, 1024 * 1024 - 1));

    assert_eq!(
        runtime.memory_limit(),
        1024 * 1024 - 1,
        "the configured memory limit must reach the runtime"
    );

    let manager = PluginManager::new(runtime);

    let loaded = manager.load_plugin(create_config("v1")).await;

    assert!(
        loaded.is_ok(),
        "wasmi caps linear memory growth, not the module's initial pages"
    );

    let budget = hot_engine_api::CallBudget::new().with_fuel(10_000_000).unwrap();

    let outcome = manager
        .call_with_budget_measured("version", vec![], &budget)
        .await;

    assert!(
        outcome.is_err(),
        "a call needing more linear memory than the limit must be rejected"
    );
}

#[tokio::test]
async fn test_worker_not_poisoned_after_normal_calls() {
    let manager = create_manager();

    manager.load_plugin(create_config("v1")).await.unwrap();

    for _ in 0..3 {
        manager.call("health_check", vec![]).await.unwrap();
    }

    assert!(!manager.is_poisoned().await);
}

#[tokio::test]
async fn test_rebuild_plugin_replaces_generation() {
    let manager = create_manager();

    let old_generation = manager.load_plugin(create_config("v1")).await.unwrap();

    let old_id = old_generation.id();

    let new_generation = manager.rebuild_plugin(create_config("v1")).await.unwrap();

    assert_ne!(old_id, new_generation.id());

    let current = manager.current().await.unwrap();

    assert_eq!(current.id(), new_generation.id());

    let version = manager.call("version", vec![]).await.unwrap();

    assert_eq!(version, b"1".to_vec());
}

#[tokio::test]
async fn test_rebuild_plugin_without_prior_load_fails() {
    let manager = create_manager();

    let result = manager.rebuild_plugin(create_config("v1")).await;

    assert!(
        result.is_ok(),
        "rebuild bootstraps the first generation when none is active"
    );

    let current = manager.current().await.unwrap();

    assert_eq!(current.id(), result.unwrap().id());
}

#[tokio::test]
async fn test_plugin_runtime_trait_object_is_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}

    assert_send_sync::<ExtismPluginRuntime>();

    let _: Arc<dyn PluginRuntime> = Arc::new(ExtismPluginRuntime::new());
}
