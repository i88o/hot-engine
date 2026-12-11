//! 清单驱动的端到端测试。
//!
//! 覆盖：
//!
//! - 业务判定（`BusinessDescription`）与业务路由；
//! - 自动热更新（`auto`）；
//! - 一次性导入（`one_time`）必须手动声明升级；
//! - 同业务版本的补丁热更新；
//! - 健康检查失败回滚；
//! - 业务冲突 / 业务不匹配；
//! - 清单文件的相对 Wasm 路径。

use std::path::PathBuf;

use hot_engine::{
    HealthCheckSpec, HotEngine, HotEngineError, PluginId, PluginManifest, PluginMode,
    PluginOutcome, PluginSpec,
};

// --------------------------------------------------
// Test Helpers
// --------------------------------------------------

/// `examples/wasm-plugin/artifacts` 下的 Wasm 路径。
fn wasm(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/wasm-plugin/artifacts")
        .join(name)
}

/// `examples/business-plugin/artifacts` 下的业务插件 Wasm 路径。
fn business_wasm(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/business-plugin/artifacts")
        .join(name)
}

/// 调用插件函数并返回 UTF-8 文本。
async fn call_str(engine: &HotEngine, plugin: &str, function: &str) -> String {
    let output = engine
        .call(&PluginId::new(plugin), function, vec![])
        .await
        .unwrap();

    String::from_utf8(output).unwrap()
}

// --------------------------------------------------
// Business Routing
// --------------------------------------------------

/// 业务插件通过 `BusinessDescription` 被识别，并按业务路由调用。
#[tokio::test]
async fn test_business_plugin_is_detected_and_routed() {
    let engine = HotEngine::new();

    let spec = PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0").with_business("Coupon");

    let manifest = PluginManifest::new().with_plugin(spec);

    let report = engine.apply_manifest(&manifest).await.unwrap();

    assert_eq!(report.loaded, 1);
    assert!(report.is_success());

    assert_eq!(
        engine
            .business_of(&PluginId::new("coupon"))
            .await
            .as_deref(),
        Some("Coupon")
    );

    assert_eq!(
        engine
            .plugin_for_business("Coupon")
            .await
            .unwrap()
            .to_string(),
        "coupon"
    );

    // 按业务路由调用。
    let output = engine
        .call_by_business("Coupon", "version", vec![])
        .await
        .unwrap();

    assert_eq!(output, b"1".to_vec());

    // 业务插件同时导出 build 标识。
    assert_eq!(call_str(&engine, "coupon", "build").await, "v1");
}

/// 业务标识大小写不敏感匹配。
#[tokio::test]
async fn test_business_matching_is_case_insensitive() {
    let engine = HotEngine::new();

    let spec = PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0").with_business("coupon");

    engine
        .apply_manifest(&PluginManifest::new().with_plugin(spec))
        .await
        .unwrap();

    assert_eq!(
        engine
            .business_of(&PluginId::new("coupon"))
            .await
            .as_deref(),
        Some("Coupon")
    );
}

// --------------------------------------------------
// Auto Update
// --------------------------------------------------

/// auto 插件业务版本变化时自动热更新。
#[tokio::test]
async fn test_auto_manifest_hot_updates_version() {
    let engine = HotEngine::new();

    let mut manifest = PluginManifest::new();
    manifest
        .plugins
        .push(PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0"));

    let report = engine.apply_manifest(&manifest).await.unwrap();
    assert_eq!(report.loaded, 1);
    assert_eq!(call_str(&engine, "coupon", "version").await, "1");

    // 相同版本与补丁 -> UpToDate。
    let report = engine.apply_manifest(&manifest).await.unwrap();
    assert_eq!(report.up_to_date, 1);

    // 业务版本变化 -> 自动热更新。
    manifest.plugins[0] = PluginSpec::new("coupon", wasm("v2.wasm"), "1.1.0").with_patch("1.1.0");

    let report = engine.apply_manifest(&manifest).await.unwrap();
    assert_eq!(report.hot_updated, 1);
    assert_eq!(call_str(&engine, "coupon", "version").await, "2");

    // 业务索引随热更更新。
    assert_eq!(
        engine
            .business_of(&PluginId::new("coupon"))
            .await
            .as_deref(),
        Some("Coupon")
    );
}

/// auto 插件同业务版本的补丁变化时自动热更新。
#[tokio::test]
async fn test_auto_manifest_patch_hotfix() {
    let engine = HotEngine::new();

    let spec = PluginSpec::new("coupon", business_wasm("business_v1.wasm"), "2.1.0")
        .with_business("Coupon");

    engine
        .apply_manifest(&PluginManifest::new().with_plugin(spec))
        .await
        .unwrap();

    assert_eq!(call_str(&engine, "coupon", "build").await, "v1");

    let patched = PluginSpec::new("coupon", business_wasm("business_v2.wasm"), "2.1.0")
        .with_patch("2.1.1")
        .with_business("Coupon");

    let report = engine
        .apply_manifest(&PluginManifest::new().with_plugin(patched))
        .await
        .unwrap();

    assert_eq!(report.patch_hotfixed, 1);
    assert_eq!(call_str(&engine, "coupon", "build").await, "v2");
}

// --------------------------------------------------
// One-Time Import
// --------------------------------------------------

/// one_time 插件业务版本变化时必须显式声明升级。
#[tokio::test]
async fn test_one_time_requires_manual_upgrade() {
    let engine = HotEngine::new();

    let v1 = PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0")
        .with_mode(PluginMode::OneTime)
        .with_business("Coupon");

    engine
        .apply_manifest(&PluginManifest::new().with_plugin(v1))
        .await
        .unwrap();

    assert_eq!(call_str(&engine, "coupon", "version").await, "1");

    let v2 = PluginSpec::new("coupon", wasm("v2.wasm"), "1.1.0")
        .with_mode(PluginMode::OneTime)
        .with_business("Coupon")
        .with_patch("1.1.0");

    let report = engine
        .apply_manifest(&PluginManifest::new().with_plugin(v2.clone()))
        .await
        .unwrap();

    // 不自动升级。
    assert_eq!(report.skipped, 1);
    assert_eq!(report.entries[0].outcome.code(), "skipped_manual_upgrade");
    assert_eq!(call_str(&engine, "coupon", "version").await, "1");

    // 显式声明升级。
    let outcome = engine.upgrade_plugin(&v2).await.unwrap();

    assert!(matches!(outcome, PluginOutcome::ManuallyUpgraded { .. }));
    assert_eq!(call_str(&engine, "coupon", "version").await, "2");
}

/// one_time 插件声明 `allow_patch_hotfix` 后，补丁变化自动热更新。
#[tokio::test]
async fn test_one_time_patch_hotfix_applies() {
    let engine = HotEngine::new();

    let v1 = PluginSpec::new("coupon", business_wasm("business_v1.wasm"), "2.1.0")
        .with_mode(PluginMode::OneTime)
        .with_patch_hotfix()
        .with_business("Coupon");

    engine
        .apply_manifest(&PluginManifest::new().with_plugin(v1))
        .await
        .unwrap();

    assert_eq!(call_str(&engine, "coupon", "build").await, "v1");

    let patched = PluginSpec::new("coupon", business_wasm("business_v2.wasm"), "2.1.0")
        .with_mode(PluginMode::OneTime)
        .with_patch_hotfix()
        .with_patch("2.1.1")
        .with_business("Coupon");

    let report = engine
        .apply_manifest(&PluginManifest::new().with_plugin(patched))
        .await
        .unwrap();

    assert_eq!(report.patch_hotfixed, 1);
    assert_eq!(call_str(&engine, "coupon", "build").await, "v2");
}

/// one_time 插件未声明补丁热更新时，补丁变化被跳过。
#[tokio::test]
async fn test_one_time_patch_hotfix_disabled_is_skipped() {
    let engine = HotEngine::new();

    let v1 = PluginSpec::new("coupon", business_wasm("business_v1.wasm"), "2.1.0")
        .with_mode(PluginMode::OneTime);

    engine
        .apply_manifest(&PluginManifest::new().with_plugin(v1))
        .await
        .unwrap();

    let patched = PluginSpec::new("coupon", business_wasm("business_v2.wasm"), "2.1.0")
        .with_mode(PluginMode::OneTime)
        .with_patch("2.1.1");

    let report = engine
        .apply_manifest(&PluginManifest::new().with_plugin(patched))
        .await
        .unwrap();

    assert_eq!(report.skipped, 1);
    assert_eq!(
        report.entries[0].outcome.code(),
        "skipped_patch_hotfix_disabled"
    );
    assert_eq!(call_str(&engine, "coupon", "build").await, "v1");
}

// --------------------------------------------------
// Rollback
// --------------------------------------------------

/// 补丁版本损坏时自动回滚，且记录保持旧补丁。
#[tokio::test]
async fn test_failed_update_preserves_running_version() {
    let engine = HotEngine::new();

    let v1 = PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0");

    engine
        .apply_manifest(&PluginManifest::new().with_plugin(v1))
        .await
        .unwrap();

    let broken = PluginSpec::new("coupon", wasm("broken.wasm"), "1.0.0").with_patch("1.0.1");

    let report = engine
        .apply_manifest(&PluginManifest::new().with_plugin(broken))
        .await
        .unwrap();

    assert_eq!(report.failed, 1);
    assert_eq!(report.entries[0].outcome.code(), "failed");
    assert!(
        report
            .failures()
            .next()
            .unwrap()
            .outcome
            .description()
            .contains("health")
    );

    // 旧版本继续可用。
    assert_eq!(call_str(&engine, "coupon", "version").await, "1");

    let record = engine.record_of(&PluginId::new("coupon")).await.unwrap();
    assert_eq!(record.version, "1.0.0");
    assert_eq!(record.patch, "1.0.0");
}

/// 健康检查期望值不匹配时同样回滚。
#[tokio::test]
async fn test_health_expected_mismatch_preserves_running_version() {
    let engine = HotEngine::new();

    let v1 = PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0");

    let mut manifest = PluginManifest::new().with_plugin(v1);
    manifest.health_check = HealthCheckSpec::new("health_check").with_expected("ok");

    engine.apply_manifest(&manifest).await.unwrap();

    manifest.plugins[0] = PluginSpec::new("coupon", wasm("v2.wasm"), "1.1.0").with_patch("1.1.0");
    manifest.health_check = HealthCheckSpec::new("health_check").with_expected("healthy");

    let report = engine.apply_manifest(&manifest).await.unwrap();

    assert_eq!(report.failed, 1);
    assert_eq!(call_str(&engine, "coupon", "version").await, "1");
}

// --------------------------------------------------
// Business Conflict / Mismatch
// --------------------------------------------------

/// 两个插件声明同一业务时，后声明者被拒绝。
#[tokio::test]
async fn test_business_conflict_is_rejected() {
    let engine = HotEngine::new();

    let first = PluginSpec::new("coupon", business_wasm("business_v1.wasm"), "2.1.0")
        .with_business("Coupon");

    engine.declare_plugin(&first).await.unwrap();

    let other = PluginSpec::new("coupon-other", business_wasm("business_v1.wasm"), "2.1.0")
        .with_business("Coupon");

    let error = engine.declare_plugin(&other).await.unwrap_err();

    assert!(matches!(error, HotEngineError::BusinessConflict(_)));
    assert!(!engine.contains(&PluginId::new("coupon-other")).await);
}

/// 插件实际业务与声明不一致时被拒绝。
#[tokio::test]
async fn test_business_mismatch_is_rejected() {
    let engine = HotEngine::new();

    let spec = PluginSpec::new("coupon", business_wasm("business_v1.wasm"), "2.1.0")
        .with_business("Order");

    let error = engine.declare_plugin(&spec).await.unwrap_err();

    assert!(matches!(error, HotEngineError::BusinessMismatch(_)));
    assert!(!engine.contains(&PluginId::new("coupon")).await);
}

/// 卸载插件后业务路由被移除。
#[tokio::test]
async fn test_unload_removes_business_route() {
    let engine = HotEngine::new();

    let spec = PluginSpec::new("coupon", business_wasm("business_v1.wasm"), "2.1.0")
        .with_business("Coupon");

    engine.declare_plugin(&spec).await.unwrap();

    engine
        .unload_plugin(&PluginId::new("coupon"))
        .await
        .unwrap();

    assert!(engine.plugin_for_business("Coupon").await.is_none());

    let error = engine
        .call_by_business("Coupon", "version", vec![])
        .await
        .unwrap_err();

    assert!(matches!(error, HotEngineError::BusinessNotFound(_)));
}

// --------------------------------------------------
// Manifest File
// --------------------------------------------------

/// 清单文件中的相对 Wasm 路径以清单目录为基准。
#[tokio::test]
async fn test_manifest_file_resolves_relative_wasm_paths() {
    let engine = HotEngine::new();

    let dir = std::env::temp_dir().join("hot-engine-manifest-flow");

    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(wasm("v1.wasm"), dir.join("v1.wasm")).unwrap();

    let manifest_json = serde_json::json!({
        "schema_version": 1,
        "plugins": [
            {
                "id": "coupon",
                "wasm": "v1.wasm",
                "version": "1.0.0",
                "mode": "auto",
                "business": "Coupon",
            }
        ],
    })
    .to_string();

    std::fs::write(dir.join("hot-engine.json"), manifest_json).unwrap();

    let report = engine
        .apply_manifest_file(dir.join("hot-engine.json"))
        .await
        .unwrap();

    let value: serde_json::Value = serde_json::from_str(&report).unwrap();

    assert_eq!(value["ok"], true);
    assert_eq!(value["loaded"], 1);
    assert_eq!(call_str(&engine, "coupon", "version").await, "1");

    let _ = std::fs::remove_dir_all(&dir);
}

// --------------------------------------------------
// Manifest Validation
// --------------------------------------------------

/// 不支持的清单结构版本被拒绝。
#[tokio::test]
async fn test_manifest_schema_version_mismatch_is_rejected() {
    let engine = HotEngine::new();

    let error = engine
        .apply_manifest_json(r#"{"schema_version": 99, "plugins": []}"#)
        .await
        .unwrap_err();

    assert!(matches!(error, HotEngineError::Manifest(_)));
}

/// 重复插件 ID 被拒绝。
#[tokio::test]
async fn test_duplicate_plugin_id_is_rejected() {
    let engine = HotEngine::new();

    let json = format!(
        r#"{{"schema_version": 1, "plugins": [
            {{"id": "coupon", "wasm": "{}", "version": "1.0.0"}},
            {{"id": "coupon", "wasm": "{}", "version": "1.0.0"}}]}}"#,
        wasm("v1.wasm").to_string_lossy(),
        wasm("v1.wasm").to_string_lossy()
    );

    let error = engine.apply_manifest_json(&json).await.unwrap_err();

    assert!(matches!(error, HotEngineError::Manifest(_)));
}

/// 非法 JSON 被拒绝。
#[tokio::test]
async fn test_invalid_manifest_json_is_rejected() {
    let engine = HotEngine::new();

    let error = engine.apply_manifest_json("not a json").await.unwrap_err();

    assert!(matches!(error, HotEngineError::Manifest(_)));
}

/// 重复声明插件被拒绝。
#[tokio::test]
async fn test_duplicate_declaration_is_rejected() {
    let engine = HotEngine::new();

    let spec = PluginSpec::new("coupon", wasm("v1.wasm"), "1.0.0");

    engine.declare_plugin(&spec).await.unwrap();

    let error = engine.declare_plugin(&spec).await.unwrap_err();

    assert!(matches!(error, HotEngineError::AlreadyExists(_)));
}

/// 插件列表快照按 ID 排序。
#[tokio::test]
async fn test_plugin_snapshot_is_sorted() {
    let engine = HotEngine::new();

    // 使用不带业务探测的 load_plugin，避免两个插件声明同一业务。
    engine
        .load_plugin(
            PluginId::new("alpha"),
            hot_engine::PluginConfig::new("alpha", wasm("v1.wasm")),
        )
        .await
        .unwrap();

    engine
        .load_plugin(
            PluginId::new("zeta"),
            hot_engine::PluginConfig::new("zeta", wasm("v2.wasm")),
        )
        .await
        .unwrap();

    let plugins = engine.plugins().await;

    assert_eq!(plugins.len(), 2);
    assert_eq!(plugins[0].0.to_string(), "alpha");
    assert_eq!(plugins[1].0.to_string(), "zeta");

    // load_plugin 不携带清单版本信息。
    assert!(!plugins[0].1.is_versioned());
}
