use std::path::PathBuf;
use std::sync::Arc;

use hot_engine_core::{
    GenerationState,
    PluginConfig,
    PluginManager,
};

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
    PluginManager::new(
        Arc::new(ExtismPluginRuntime::new()),
    )
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

#[tokio::test]
async fn test_load_and_call_wasm_plugin() {
    let manager = create_manager();

    let generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    assert_eq!(
        generation.state(),
        GenerationState::Active
    );

    let health = manager
        .call("health_check", vec![])
        .await
        .unwrap();

    assert_eq!(health, b"healthy".to_vec());

    let version = manager
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(version, b"v1".to_vec());
}

#[tokio::test]
async fn test_reload_wasm_plugin() {
    let manager = create_manager();

    // 加载 v1。
    let old_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    let old_id = old_generation.id();

    // 热更新到 v2。
    let new_generation = manager
        .reload_plugin(
            create_config("v2"),
            "health_check",
            vec![],
        )
        .await
        .unwrap();

    // Generation 必须不同。
    assert_ne!(
        old_id,
        new_generation.id()
    );

    // 状态必须正确。
    assert_eq!(
        old_generation.state(),
        GenerationState::Retired
    );

    assert_eq!(
        new_generation.state(),
        GenerationState::Active
    );

    // 新请求应该进入 v2。
    let new_result = manager
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(new_result, b"v2".to_vec());

    // 旧 Generation 仍然可以调用。
    let old_result = old_generation
        .worker()
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(old_result, b"v1".to_vec());
}



#[tokio::test]
async fn test_failed_reload_preserves_old_generation() {
    let manager = create_manager();

    let old_generation = manager
        .load_plugin(create_config("v1"))
        .await
        .unwrap();

    let old_id = old_generation.id();

    assert_eq!(
        old_generation.state(),
        GenerationState::Active
    );

    let initial_version = manager
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(initial_version, b"v1".to_vec());

    let reload_result = manager
        .reload_plugin(
            create_config("broken"),
            "health_check",
            vec![],
        )
        .await;

    assert!(
        reload_result.is_err(),
        "broken plugin should fail health check"
    );

    let current_generation = manager
        .current()
        .await
        .unwrap();

    assert_eq!(
        current_generation.id(),
        old_id
    );

    assert_eq!(
        current_generation.state(),
        GenerationState::Active
    );

    let current_version = manager
        .call("version", vec![])
        .await
        .unwrap();

    assert_eq!(
        current_version,
        b"v1".to_vec()
    );

    assert_eq!(
        old_generation.state(),
        GenerationState::Active
    );
}