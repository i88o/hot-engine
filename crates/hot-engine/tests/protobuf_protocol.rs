//! Protobuf / gRPC 协议测试。
//!
//! 验证 `hot_engine::encode_request` / `request_proto` / `decode_response`
//! 与 JSON 调试协议在真实 Wasm 插件上的语义一致性，
//! 以及 gRPC 长度前缀帧的正常与异常路径。

use std::path::PathBuf;

use hot_engine::{
    HotEngine, decode_grpc_frame, decode_request, decode_response, encode_grpc_frame,
    encode_request, encode_response,
};
use serde_json::{Value, json};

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

/// 发送 protobuf 请求并把响应解码回 JSON。
async fn proto_request(engine: &HotEngine, request: Value) -> Value {
    let payload = encode_request(&request).expect("request should encode");

    let response = engine.request_proto(&payload).await;

    decode_response(&response).expect("response should decode")
}

/// 发送 JSON 调试协议请求。
async fn json_request(engine: &HotEngine, request: &str) -> Value {
    serde_json::from_str(&engine.request_json(request).await).unwrap()
}

// --------------------------------------------------
// 基础编解码
// --------------------------------------------------

/// 探活请求的 protobuf 往返。
#[tokio::test]
async fn test_ping_roundtrip() {
    let engine = HotEngine::new();

    let response = proto_request(&engine, json!({"op": "ping"})).await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["engine"], "hot-engine");
    assert!(
        response["version"].as_str().is_some_and(|text| !text.is_empty()),
        "ping response should carry engine version"
    );
}

/// 同一语义请求在 Protobuf 与 JSON 协议上必须等价。
#[tokio::test]
async fn test_proto_matches_json_protocol() {
    let engine = HotEngine::new();

    let json_response = json_request(&engine, r#"{"op": "ping"}"#).await;
    let proto_response = proto_request(&engine, json!({"op": "ping"})).await;

    assert_eq!(json_response["ok"], proto_response["ok"]);
    assert_eq!(json_response["engine"], proto_response["engine"]);
    assert_eq!(json_response["version"], proto_response["version"]);
}

/// 未知 op 编码为 `ok = false` 的响应，而不是抛错。
#[tokio::test]
async fn test_unknown_op_returns_error() {
    let engine = HotEngine::new();

    let response = proto_request(&engine, json!({"op": "no_such_op"})).await;

    assert_eq!(response["ok"], false);
    assert!(
        response["error"].as_str().unwrap().contains("unknown op"),
        "error should mention unknown op: {}",
        response["error"]
    );
}

/// 请求缺少必填字段时返回错误响应。
#[tokio::test]
async fn test_missing_field_returns_error() {
    let engine = HotEngine::new();

    let response = proto_request(&engine, json!({"op": "call"})).await;

    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("missing field")
    );
}

/// 截断的 varint 必须被拒绝。
#[tokio::test]
async fn test_truncated_payload_returns_error() {
    let engine = HotEngine::new();

    // 0x08 是字段 1 的 varint tag，后面没有值。
    let response = engine.request_proto(&[0x08]).await;
    let response = decode_response(&response).expect("error response should decode");

    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("truncated protobuf varint")
    );
}

/// 未知字段必须被跳过，保证前后向兼容。
#[tokio::test]
async fn test_unknown_fields_are_ignored() {
    let mut payload = encode_request(&json!({"op": "ping"})).unwrap();

    // 追加字段 99（varint，值 1）：tag = (99 << 3) | 0 = 792。
    payload.extend_from_slice(&[0x98, 0x06, 0x01]);

    let request = decode_request(&payload).expect("unknown field should be skipped");

    assert_eq!(request["op"], "ping");
}

/// 响应编解码往返：`contains` / `len` 字段。
#[test]
fn test_encode_decode_response_roundtrip() {
    let response = json!({
        "ok": true,
        "plugin": "coupon",
        "contains": true,
        "len": 3,
    });

    let encoded = encode_response(&response).unwrap();
    let decoded = decode_response(&encoded).unwrap();

    assert_eq!(decoded["ok"], true);
    assert_eq!(decoded["plugin"], "coupon");
    assert_eq!(decoded["contains"], true);
    assert_eq!(decoded["len"], 3);
}

/// 清单报告（嵌套消息 + 报告 JSON）的编解码往返。
#[test]
fn test_report_response_roundtrip() {
    let response = json!({
        "ok": true,
        "success": true,
        "loaded": 1,
        "hot_updated": 0,
        "failed": 0,
        "plugins": [
            {"plugin": "coupon", "outcome": "loaded"},
        ],
    });

    let encoded = encode_response(&response).unwrap();
    let decoded = decode_response(&encoded).unwrap();

    assert_eq!(decoded["loaded"], 1);
    assert_eq!(decoded["plugins"][0]["plugin"], "coupon");
    assert_eq!(decoded["plugins"][0]["outcome"], "loaded");
}

/// 插件记录列表（重复字段）的编解码往返。
#[test]
fn test_plugin_records_roundtrip() {
    let response = json!({
        "ok": true,
        "plugins": [
            {
                "plugin": "coupon",
                "business": "Coupon",
                "version": "1.0.0",
                "patch": "1.0.0",
                "mode": "auto",
                "wasm": "v1.wasm",
            },
        ],
    });

    let encoded = encode_response(&response).unwrap();
    let decoded = decode_response(&encoded).unwrap();

    assert_eq!(decoded["plugins"][0]["plugin"], "coupon");
    assert_eq!(decoded["plugins"][0]["business"], "Coupon");
    assert_eq!(decoded["plugins"][0]["mode"], "auto");
    assert_eq!(decoded["plugins"][0]["wasm"], "v1.wasm");
}

// --------------------------------------------------
// 真实 Wasm 往返
// --------------------------------------------------

/// 清单应用 -> 调用 -> 列表 -> 卸载 的完整 protobuf 往返。
#[tokio::test]
async fn test_manifest_and_call_roundtrip() {
    let engine = HotEngine::new();

    let response = proto_request(
        &engine,
        json!({
            "op": "apply_manifest",
            "manifest": {
                "schema_version": 1,
                "health_check": {
                    "function": "health_check",
                    "expected": "ok",
                },
                "plugins": [{
                    "id": "coupon",
                    "wasm": wasm("v1.wasm"),
                    "version": "1.0.0",
                    "business": "Coupon",
                    "mode": "auto",
                }],
            },
        }),
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["loaded"], 1);
    assert_eq!(response["plugins"][0]["plugin"], "coupon");
    assert_eq!(response["plugins"][0]["outcome"], "loaded");

    // 按插件 ID 调用。
    let response = proto_request(
        &engine,
        json!({
            "op": "call",
            "plugin": "coupon",
            "function": "version",
            "input_text": "",
        }),
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["output_text"], "1");
    assert_eq!(response["output"], json!([49]));

    // 列表：插件记录通过重复字段返回。
    let response = proto_request(&engine, json!({"op": "list"})).await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["plugins"][0]["plugin"], "coupon");
    assert_eq!(response["plugins"][0]["business"], "Coupon");
    assert_eq!(response["plugins"][0]["version"], "1.0.0");
    assert_eq!(response["plugins"][0]["mode"], "auto");

    // 是否注册 + 数量。
    let response = proto_request(&engine, json!({"op": "contains", "plugin": "coupon"})).await;

    assert_eq!(response["contains"], true);
    assert_eq!(response["len"], 1);

    // 卸载。
    let response = proto_request(&engine, json!({"op": "unload", "plugin": "coupon"})).await;

    assert_eq!(response["ok"], true);

    let response = proto_request(&engine, json!({"op": "contains", "plugin": "coupon"})).await;

    assert_eq!(response["contains"], false);
}

/// `declare` 使用 `PluginSpec` 嵌套消息（含健康检查与业务校验）。
#[tokio::test]
async fn test_declare_with_plugin_spec() {
    let engine = HotEngine::new();

    let response = proto_request(
        &engine,
        json!({
            "op": "declare",
            "plugin": {
                "id": "coupon",
                "wasm": wasm("v1.wasm"),
                "version": "1.0.0",
                "business": "Coupon",
                "mode": "one_time",
                "health_check": {
                    "function": "health_check",
                    "expected": "ok",
                },
            },
        }),
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["plugin"], "coupon");

    // 业务路由调用（field 5 business）。
    let response = proto_request(
        &engine,
        json!({
            "op": "call_business",
            "business": "Coupon",
            "function": "build",
        }),
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["output_text"], "v1");
}

/// 一次性导入插件：清单不会自动升级，显式 `upgrade` 后才生效。
#[tokio::test]
async fn test_one_time_plugin_requires_explicit_upgrade() {
    let engine = HotEngine::new();

    let response = proto_request(
        &engine,
        json!({
            "op": "apply_manifest",
            "manifest": {
                "schema_version": 1,
                "plugins": [{
                    "id": "coupon",
                    "wasm": wasm("v1.wasm"),
                    "version": "1.0.0",
                    "business": "Coupon",
                    "mode": "one_time",
                }],
            },
        }),
    )
    .await;

    assert_eq!(response["loaded"], 1);

    // 业务版本变化但未声明升级：跳过。
    let response = proto_request(
        &engine,
        json!({
            "op": "apply_manifest",
            "manifest": {
                "schema_version": 1,
                "plugins": [{
                    "id": "coupon",
                    "wasm": wasm("v2.wasm"),
                    "version": "2.0.0",
                    "business": "Coupon",
                    "mode": "one_time",
                }],
            },
        }),
    )
    .await;

    assert_eq!(response["plugins"][0]["outcome"], "skipped_manual_upgrade");

    // 显式升级。
    let response = proto_request(
        &engine,
        json!({
            "op": "upgrade",
            "plugin": {
                "id": "coupon",
                "wasm": wasm("v2.wasm"),
                "version": "2.0.0",
                "business": "Coupon",
                "mode": "one_time",
            },
        }),
    )
    .await;

    assert_eq!(response["ok"], true);
    assert_eq!(response["outcome"], "manually_upgraded");

    let response = proto_request(
        &engine,
        json!({"op": "call", "plugin": "coupon", "function": "version"}),
    )
    .await;

    assert_eq!(response["output_text"], "2");
}

// --------------------------------------------------
// gRPC 帧
// --------------------------------------------------

/// 帧封装：1 字节压缩标志 + 4 字节大端长度。
#[test]
fn test_grpc_frame_header() {
    let payload = encode_request(&json!({"op": "ping"})).unwrap();
    let frame = encode_grpc_frame(&payload);

    assert_eq!(frame[0], 0);
    assert_eq!(frame.len(), payload.len() + 5);
    assert_eq!(
        u32::from_be_bytes(frame[1..5].try_into().unwrap()) as usize,
        payload.len()
    );
    assert_eq!(decode_grpc_frame(&frame).unwrap(), payload);
}

/// gRPC 帧往返：请求帧 -> 响应帧。
#[tokio::test]
async fn test_grpc_frame_roundtrip() {
    let engine = HotEngine::new();

    let payload = encode_request(&json!({"op": "ping"})).unwrap();
    let response_frame = engine.request_grpc_frame(&encode_grpc_frame(&payload)).await;

    let payload = decode_grpc_frame(&response_frame).unwrap();
    let response = decode_response(&payload).unwrap();

    assert_eq!(response["ok"], true);
    assert_eq!(response["engine"], "hot-engine");
}

/// 非法帧必须被显式拒绝。
#[test]
fn test_grpc_frame_rejects_invalid_frames() {
    let payload = encode_request(&json!({"op": "ping"})).unwrap();
    let mut frame = encode_grpc_frame(&payload);

    // 帧头不足 5 字节。
    assert!(decode_grpc_frame(&[0u8; 4]).is_err());

    // 压缩标志非 0。
    frame[0] = 1;
    let error = decode_grpc_frame(&frame).unwrap_err().to_string();
    assert!(error.contains("compressed"), "unexpected error: {error}");
    frame[0] = 0;

    // 长度与载荷不一致（截断）。
    frame.pop();
    let error = decode_grpc_frame(&frame).unwrap_err().to_string();
    assert!(error.contains("length mismatch"), "unexpected error: {error}");
}

/// 帧错误也返回带错误响应的合法帧，便于网关统一处理。
#[tokio::test]
async fn test_grpc_frame_error_is_encoded_as_response() {
    let engine = HotEngine::new();

    let response_frame = engine.request_grpc_frame(&[0u8; 3]).await;
    let payload = decode_grpc_frame(&response_frame).unwrap();
    let response = decode_response(&payload).unwrap();

    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("grpc frame is shorter")
    );
}




