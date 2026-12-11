//! JSON 调试协议测试。
//!
//! 该协议是 C ABI / 命令行 / 临时联调的统一入口，
//! 这里验证协议在真实 Wasm 上的往返行为。

use std::path::PathBuf;

use hot_engine::HotEngine;

// --------------------------------------------------
// Test Helpers
// --------------------------------------------------

fn wasm(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/wasm-plugin/artifacts")
        .join(name)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 发送请求并解析响应。
async fn request(engine: &HotEngine, json: &str) -> serde_json::Value {
    let response = engine.request_json(json).await;

    serde_json::from_str(&response).unwrap()
}

// --------------------------------------------------
// Tests
// --------------------------------------------------

/// 探活。
#[tokio::test]
async fn test_ping() {
    let engine = HotEngine::new();

    let response = request(&engine, r#"{"op": "ping"}"#).await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["engine"], "hot-engine");
}

/// 未知 op 返回错误响应。
#[tokio::test]
async fn test_unknown_op_returns_error() {
    let engine = HotEngine::new();

    let response = request(&engine, r#"{"op": "no_such_op"}"#).await;

    assert_eq!(response["ok"], false);
    assert!(response["error"].as_str().unwrap().contains("unknown op"));
}

/// 缺少必填字段返回错误响应。
#[tokio::test]
async fn test_missing_field_returns_error() {
    let engine = HotEngine::new();

    let response = request(&engine, r#"{"op": "call"}"#).await;

    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("missing field")
    );
}

/// 非法 JSON 返回错误响应。
#[tokio::test]
async fn test_invalid_json_returns_error() {
    let engine = HotEngine::new();

    let response = request(&engine, "not a json").await;

    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("invalid request json")
    );
}

/// 声明 -> 调用 -> 业务路由 -> 列表 -> 卸载 的完整往返。
#[tokio::test]
async fn test_declare_and_call_roundtrip() {
    let engine = HotEngine::new();

    let manifest = format!(
        r#"{{"op": "apply_manifest", "manifest": {{"schema_version": 1, "plugins": [
            {{"id": "coupon", "wasm": "{}", "version": "1.0.0", "mode": "auto", "business": "Coupon"}}
        ]}}}}"#,
        wasm("v1.wasm")
    );

    let response = request(&engine, &manifest).await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["loaded"], 1);

    // 按插件 ID 调用。
    let response = request(
        &engine,
        r#"{"op": "call", "plugin": "coupon", "function": "version", "input_text": ""}"#,
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["output_text"], "1");

    // 按业务路由调用。
    let response = request(
        &engine,
        r#"{"op": "call_business", "business": "Coupon", "function": "build"}"#,
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["output_text"], "v1");

    // 列表。
    let response = request(&engine, r#"{"op": "list"}"#).await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["plugins"][0]["plugin"], "coupon");
    assert_eq!(response["plugins"][0]["business"], "Coupon");

    // 业务查询。
    let response = request(
        &engine,
        r#"{"op": "plugin_of_business", "business": "Coupon"}"#,
    )
    .await;

    assert_eq!(response["plugin"], "coupon");

    // 是否注册。
    let response = request(&engine, r#"{"op": "contains", "plugin": "coupon"}"#).await;

    assert_eq!(response["contains"], true);

    // 卸载。
    let response = request(&engine, r#"{"op": "unload", "plugin": "coupon"}"#).await;

    assert_eq!(response["ok"], true);

    let response = request(&engine, r#"{"op": "contains", "plugin": "coupon"}"#).await;

    assert_eq!(response["contains"], false);
}

/// 输入通过 input 数组（字节）传递。
#[tokio::test]
async fn test_call_with_byte_array_input() {
    let engine = HotEngine::new();

    let manifest = format!(
        r#"{{"op": "apply_manifest", "manifest": {{"schema_version": 1, "plugins": [
            {{"id": "coupon", "wasm": "{}", "version": "1.0.0"}}
        ]}}}}"#,
        wasm("v1.wasm")
    );

    request(&engine, &manifest).await;

    // version 插件忽略输入，但验证输入字节数组的解析路径。
    let response = request(
        &engine,
        r#"{"op": "call", "plugin": "coupon", "function": "version", "input": [49, 50]}"#,
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["output_text"], "1");
}
