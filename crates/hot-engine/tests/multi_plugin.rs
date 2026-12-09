use std::path::PathBuf;

use hot_engine::HotEngine;

use hot_engine::{HotEngineError, PluginConfig, PluginId};

// --------------------------------------------------
// Test Helpers
// --------------------------------------------------

fn wasm_path(version: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/wasm-plugin/artifacts")
        .join(format!("{}.wasm", version))
}

fn create_config(name: &str, version: &str) -> PluginConfig {
    PluginConfig::new(name, wasm_path(version))
}

fn create_engine() -> HotEngine {
    HotEngine::new()
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

/// 验证一个 Engine 可以加载并调用多个独立插件。
#[tokio::test]
async fn test_load_and_call_multiple_plugins() {
    let engine = create_engine();

    let plugin_a = PluginId::new("plugin-a");
    let plugin_b = PluginId::new("plugin-b");

    engine
        .load_plugin(plugin_a.clone(), create_config("plugin-a", "v1"))
        .await
        .unwrap();

    engine
        .load_plugin(plugin_b.clone(), create_config("plugin-b", "v2"))
        .await
        .unwrap();

    assert_eq!(engine.len().await, 2);
    assert!(engine.contains(&plugin_a).await);
    assert!(engine.contains(&plugin_b).await);

    let result_a = engine.call(&plugin_a, "version", vec![]).await.unwrap();

    let result_b = engine.call(&plugin_b, "version", vec![]).await.unwrap();

    assert_eq!(result_a, b"v1".to_vec());
    assert_eq!(result_b, b"v2".to_vec());
}

/// 验证一个插件热更新不会影响其他插件。
#[tokio::test]
async fn test_reload_plugin_independently() {
    let engine = create_engine();

    let plugin_a = PluginId::new("plugin-a");
    let plugin_b = PluginId::new("plugin-b");

    engine
        .load_plugin(plugin_a.clone(), create_config("plugin-a", "v1"))
        .await
        .unwrap();

    engine
        .load_plugin(plugin_b.clone(), create_config("plugin-b", "v1"))
        .await
        .unwrap();

    // 只更新 plugin-a。
    engine
        .reload_plugin(
            &plugin_a,
            create_config("plugin-a", "v2"),
            "health_check",
            vec![],
        )
        .await
        .unwrap();

    let result_a = engine.call(&plugin_a, "version", vec![]).await.unwrap();

    let result_b = engine.call(&plugin_b, "version", vec![]).await.unwrap();

    assert_eq!(result_a, b"v2".to_vec());
    assert_eq!(result_b, b"v1".to_vec());
}

/// 验证插件热更新失败时保留原版本。
#[tokio::test]
async fn test_failed_reload_preserves_plugin() {
    let engine = create_engine();

    let plugin_id = PluginId::new("plugin-a");

    engine
        .load_plugin(plugin_id.clone(), create_config("plugin-a", "v1"))
        .await
        .unwrap();

    let reload_result = engine
        .reload_plugin(
            &plugin_id,
            create_config("plugin-a", "broken"),
            "health_check",
            vec![],
        )
        .await;

    assert!(reload_result.is_err());

    let result = engine.call(&plugin_id, "version", vec![]).await.unwrap();

    assert_eq!(result, b"v1".to_vec());
}

/// 验证卸载一个插件不会影响其他插件。
#[tokio::test]
async fn test_unload_plugin_independently() {
    let engine = create_engine();

    let plugin_a = PluginId::new("plugin-a");
    let plugin_b = PluginId::new("plugin-b");

    engine
        .load_plugin(plugin_a.clone(), create_config("plugin-a", "v1"))
        .await
        .unwrap();

    engine
        .load_plugin(plugin_b.clone(), create_config("plugin-b", "v2"))
        .await
        .unwrap();

    engine.unload_plugin(&plugin_a).await.unwrap();

    assert_eq!(engine.len().await, 1);
    assert!(!engine.contains(&plugin_a).await);
    assert!(engine.contains(&plugin_b).await);

    let missing_result = engine.call(&plugin_a, "version", vec![]).await;

    assert!(matches!(missing_result, Err(HotEngineError::NotFound(_))));

    let remaining_result = engine.call(&plugin_b, "version", vec![]).await.unwrap();

    assert_eq!(remaining_result, b"v2".to_vec());
}
