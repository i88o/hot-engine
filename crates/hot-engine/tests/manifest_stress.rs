//! 并发压力测试。
//!
//! 验证在多个调用方并发调用插件时反复热更新不会破坏一致性：
//! 任意时刻调用返回的版本必须是 `1` 或 `2`，且热更报告全部成功。

use std::path::PathBuf;
use std::sync::Arc;

use hot_engine::{HotEngine, PluginId, PluginManifest, PluginSpec};

// --------------------------------------------------
// Test Helpers
// --------------------------------------------------

fn wasm(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/wasm-plugin/artifacts")
        .join(name)
}

async fn current_version(engine: &HotEngine) -> String {
    let output = engine
        .call(&PluginId::new("coupon"), "version", vec![])
        .await
        .unwrap();

    String::from_utf8(output).unwrap()
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

/// 8 个调用方并发调用，同时主线程反复切换补丁版本。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_concurrent_calls_during_hot_updates() {
    let engine = Arc::new(HotEngine::new());

    let initial = PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0");

    engine
        .apply_manifest(&PluginManifest::new().with_plugin(initial))
        .await
        .unwrap();

    // 启动并发调用方。
    let mut callers = Vec::new();

    for _ in 0..8 {
        let engine = engine.clone();

        callers.push(tokio::spawn(async move {
            let id = PluginId::new("coupon");

            for _ in 0..30 {
                let output = engine.call(&id, "version", vec![]).await.unwrap();

                let text = String::from_utf8(output).unwrap();

                assert!(
                    text == "1" || text == "2",
                    "unexpected version during hot update: {text}"
                );
            }
        }));
    }

    // 反复切换补丁版本（auto 模式：补丁变化自动热更）。
    for round in 0..12 {
        let spec = if round % 2 == 0 {
            PluginSpec::new("coupon", wasm("v2.wasm"), "1.0.0").with_patch("1.0.1")
        } else {
            PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0").with_patch("1.0.0")
        };

        let report = engine
            .apply_manifest(&PluginManifest::new().with_plugin(spec))
            .await
            .unwrap();

        assert!(
            report.is_success(),
            "hot update round {round} failed: {:?}",
            report
                .failures()
                .map(|entry| entry.outcome.description())
                .collect::<Vec<_>>()
        );
    }

    // 所有并发调用方都必须正常结束。
    for caller in callers {
        caller.await.unwrap();
    }

    // 最终版本必须是合法的已加载版本。
    let version = current_version(&engine).await;

    assert!(
        version == "1" || version == "2",
        "unexpected final version: {version}"
    );
}

/// 多个插件并行声明、调用与热更互不干扰。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_multiple_plugins_under_load() {
    let engine = Arc::new(HotEngine::new());

    // 同时声明多个插件。
    let mut tasks = Vec::new();

    for index in 0..6 {
        let engine = engine.clone();

        tasks.push(tokio::spawn(async move {
            let id = format!("plugin-{index}");
            let name = format!("plugin-{index}");

            let spec = PluginSpec::new(id.clone(), wasm("v1.wasm"), "1.0.0");

            engine
                .apply_manifest(&PluginManifest::new().with_plugin(spec))
                .await
                .unwrap();

            // 每个插件执行自己的调用。
            let plugin_id = PluginId::new(id);

            for _ in 0..20 {
                let output = engine.call(&plugin_id, "version", vec![]).await.unwrap();

                assert_eq!(String::from_utf8(output).unwrap(), "1");
            }

            // 热更到补丁版本。
            let patched = PluginSpec::new(name, wasm("v2.wasm"), "1.0.0").with_patch("1.0.1");

            engine
                .apply_manifest(&PluginManifest::new().with_plugin(patched))
                .await
                .unwrap();
        }));
    }

    for task in tasks {
        task.await.unwrap();
    }

    assert_eq!(engine.len().await, 6);
}
