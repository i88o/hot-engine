//! Protobuf wire 协议与 gRPC 帧封装。
//!
//! 本模块是 `proto/hot_engine.proto` 声明的零新增依赖实现：
//! 只使用 `serde_json` 与标准库手写 protobuf wire 编解码，
//! 因此不需要引入 `prost` / `prost-build` / `tonic` 等新 crate。
//!
//! # 协议分层
//!
//! ```text
//! 消费端（kt / py / java）
//!        |
//!        +-- 优先：UniFFI 生成绑定（hot-engine-uniffi）
//!        |
//!        +-- 兜底：C ABI（hot-engine-cabi，独立 cdylib）
//!                 |
//!                 v
//!          [Protobuf 消息] <- gRPC 长度前缀帧封装
//!                 |
//!                 v
//!          JSON 请求对象（与 request_json 完全同一分派逻辑）
//!                 |
//!                 v
//!              HotEngine
//! ```
//!
//! # gRPC 兼容范围
//!
//! `.proto` 中声明了 `HotEngineService`，可供任意语言的 gRPC 代码生成器
//! 生成客户端/服务端桩代码。本模块实现的是 **gRPC 帧级协议**
//! （1 字节压缩标志 + 4 字节大端长度 + protobuf 消息），
//! 不启动 HTTP/2 监听（那需要新增 `tonic`/`h2` 依赖）。
//! 因此它可以直接接入已有的 gRPC 网关/代理，或用
//! [`HotEngine::request_proto`] 在进程内使用 protobuf 消息。

use serde_json::{Map, Value, json};

use crate::{HotEngine, HotEngineError, Result};

// --------------------------------------------------
// Protobuf wire 基础
// --------------------------------------------------

/// varint wire 类型。
const WIRE_VARINT: u64 = 0;

/// 64 位定长 wire 类型。
const WIRE_FIXED64: u64 = 1;

/// 长度分隔 wire 类型（string / bytes / 嵌套消息）。
const WIRE_LENGTH_DELIMITED: u64 = 2;

/// 32 位定长 wire 类型。
const WIRE_FIXED32: u64 = 5;

/// 解析出的 protobuf 字段值。
///
/// 为简化生命周期，长度分隔字段直接持有 `Vec<u8>`；
/// 本引擎的请求/响应消息都很小，拷贝开销可以忽略。
#[derive(Debug, Clone, PartialEq, Eq)]
enum FieldValue {
    Varint(u64),
    Fixed64(u64),
    Bytes(Vec<u8>),
    Fixed32(u32),
}

/// 从切片头部读取一个 varint，并推进切片。
fn read_varint(data: &mut &[u8]) -> Result<u64> {
    let mut value: u64 = 0;

    for index in 0..10 {
        let byte = *data
            .first()
            .ok_or_else(|| HotEngineError::Configuration("truncated protobuf varint".to_string()))?;

        *data = &data[1..];

        value |= u64::from(byte & 0x7f) << (index * 7);

        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }

    Err(HotEngineError::Configuration(
        "protobuf varint exceeds 10 bytes".to_string(),
    ))
}

/// 读取一段定长字节，并推进切片。
fn read_fixed(data: &mut &[u8], length: usize) -> Result<Vec<u8>> {
    if data.len() < length {
        return Err(HotEngineError::Configuration(
            "truncated protobuf fixed-width field".to_string(),
        ));
    }

    let bytes = data[..length].to_vec();

    *data = &data[length..];

    Ok(bytes)
}

/// 遍历 protobuf 消息的所有字段。
///
/// - group 类型（3 / 4）属于 proto2 遗留类型，本引擎明确拒绝；
/// - 未知字段直接跳过，保证前后向兼容。
fn for_each_field<F>(mut data: &[u8], mut visit: F) -> Result<()>
where
    F: FnMut(u32, FieldValue) -> Result<()>,
{
    while !data.is_empty() {
        let tag = read_varint(&mut data)?;
        let number = u32::try_from(tag >> 3)
            .map_err(|_| HotEngineError::Configuration("invalid protobuf field number".to_string()))?;
        let wire = tag & 0x07;

        let value = match wire {
            WIRE_VARINT => FieldValue::Varint(read_varint(&mut data)?),
            WIRE_FIXED64 => {
                let bytes = read_fixed(&mut data, 8)?;
                FieldValue::Fixed64(u64::from_le_bytes(bytes.try_into().unwrap()))
            }
            WIRE_LENGTH_DELIMITED => {
                let length = usize::try_from(read_varint(&mut data)?)
                    .map_err(|_| HotEngineError::Configuration("protobuf length overflow".to_string()))?;
                FieldValue::Bytes(read_fixed(&mut data, length)?)
            }
            WIRE_FIXED32 => {
                let bytes = read_fixed(&mut data, 4)?;
                FieldValue::Fixed32(u32::from_le_bytes(bytes.try_into().unwrap()))
            }
            _ => {
                return Err(HotEngineError::Configuration(format!(
                    "unsupported protobuf wire type {wire}"
                )));
            }
        };

        visit(number, value)?;
    }

    Ok(())
}

/// 写出 varint。
fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;

        if value != 0 {
            byte |= 0x80;
        }

        out.push(byte);

        if value == 0 {
            break;
        }
    }
}

/// 写出字段 tag。
fn put_tag(out: &mut Vec<u8>, number: u32, wire: u64) {
    put_varint(out, (u64::from(number) << 3) | wire);
}

/// 写出 varint 字段（默认值 0 不写出，符合 proto3 语义）。
fn put_varint_field(out: &mut Vec<u8>, number: u32, value: u64) {
    if value != 0 {
        put_tag(out, number, WIRE_VARINT);
        put_varint(out, value);
    }
}

/// 写出 bool 字段。
fn put_bool_field(out: &mut Vec<u8>, number: u32, value: bool) {
    put_varint_field(out, number, u64::from(value));
}

/// 写出 string / bytes / 嵌套消息字段（空值不写出）。
fn put_bytes_field(out: &mut Vec<u8>, number: u32, bytes: &[u8]) {
    if !bytes.is_empty() {
        put_tag(out, number, WIRE_LENGTH_DELIMITED);
        put_varint(out, bytes.len() as u64);
        out.extend_from_slice(bytes);
    }
}

/// 写出 string 字段。
fn put_string_field(out: &mut Vec<u8>, number: u32, value: &str) {
    put_bytes_field(out, number, value.as_bytes());
}

/// 从 `FieldValue::Bytes` / `Varint` 中解析 UTF-8 字符串。
fn field_string(value: &FieldValue) -> Result<String> {
    match value {
        FieldValue::Bytes(bytes) => String::from_utf8(bytes.clone()).map_err(|_| {
            HotEngineError::Configuration("protobuf string field is not valid utf-8".to_string())
        }),
        _ => Err(HotEngineError::Configuration(
            "protobuf field expects a length-delimited string".to_string(),
        )),
    }
}

/// 从 `FieldValue::Varint` 中解析数值。
fn field_varint(value: &FieldValue) -> Result<u64> {
    match value {
        FieldValue::Varint(value) => Ok(*value),
        _ => Err(HotEngineError::Configuration(
            "protobuf field expects a varint".to_string(),
        )),
    }
}

// --------------------------------------------------
// 请求解码：EngineRequest / PluginManifest / PluginSpec
// --------------------------------------------------

/// 将 `HealthCheckSpec` 消息解码为 JSON 对象。
fn decode_health_check(bytes: &[u8]) -> Result<Value> {
    let mut object = Map::new();

    for_each_field(bytes, |number, value| {
        match number {
            1 => {
                object.insert("function".to_string(), json!(field_string(&value)?));
            }
            2 => {
                object.insert("input".to_string(), json!(field_string(&value)?));
            }
            3 => {
                object.insert("expected".to_string(), json!(field_string(&value)?));
            }
            _ => {}
        }

        Ok(())
    })?;

    Ok(Value::Object(object))
}

/// 将 `PluginMode` 枚举值解码为 JSON 序列化名。
fn decode_mode(value: u64) -> &'static str {
    match value {
        1 => "one_time",
        _ => "auto",
    }
}

/// 将 `PluginSpec` 消息解码为 JSON 对象。
fn decode_plugin_spec(bytes: &[u8]) -> Result<Value> {
    let mut object = Map::new();

    for_each_field(bytes, |number, value| {
        match number {
            1 => {
                object.insert("id".to_string(), json!(field_string(&value)?));
            }
            2 => {
                object.insert("wasm".to_string(), json!(field_string(&value)?));
            }
            3 => {
                object.insert("version".to_string(), json!(field_string(&value)?));
            }
            4 => {
                object.insert("patch".to_string(), json!(field_string(&value)?));
            }
            5 => {
                object.insert("business".to_string(), json!(field_string(&value)?));
            }
            6 => {
                object.insert("business_function".to_string(), json!(field_string(&value)?));
            }
            7 => {
                object.insert("mode".to_string(), json!(decode_mode(field_varint(&value)?)));
            }
            8 => {
                object.insert(
                    "allow_patch_hotfix".to_string(),
                    json!(field_varint(&value)? != 0),
                );
            }
            9 => {
                if let FieldValue::Bytes(bytes) = value {
                    object.insert("health_check".to_string(), decode_health_check(&bytes)?);
                }
            }
            _ => {}
        }

        Ok(())
    })?;

    Ok(Value::Object(object))
}

/// 将 `PluginManifest` 消息解码为 JSON 对象。
fn decode_manifest(bytes: &[u8]) -> Result<Value> {
    let mut object = Map::new();
    let mut plugins: Vec<Value> = Vec::new();

    for_each_field(bytes, |number, value| {
        match number {
            1 => {
                object.insert("schema_version".to_string(), json!(field_varint(&value)?));
            }
            2 => {
                if let FieldValue::Bytes(bytes) = value {
                    object.insert("health_check".to_string(), decode_health_check(&bytes)?);
                }
            }
            3 => {
                if let FieldValue::Bytes(bytes) = value {
                    plugins.push(decode_plugin_spec(&bytes)?);
                }
            }
            _ => {}
        }

        Ok(())
    })?;

    object.insert("plugins".to_string(), Value::Array(plugins));

    Ok(Value::Object(object))
}

/// 将 protobuf `input` 字节字段转换为 JSON 字节数组。
fn bytes_to_json(bytes: &[u8]) -> Value {
    Value::Array(
        bytes
            .iter()
            .map(|byte| Value::from(u64::from(*byte)))
            .collect(),
    )
}

/// 将 `EngineRequest` 消息解码为 JSON 请求对象。
///
/// 解码结果与 [`crate::HotEngine::request_json`] 的输入完全同构，
/// 之后统一交给 `dispatch` 分派，不会绕过任何业务校验。
pub fn decode_request(bytes: &[u8]) -> Result<Value> {
    let mut object = Map::new();

    for_each_field(bytes, |number, value| {
        match number {
            1 => {
                object.insert("op".to_string(), json!(field_string(&value)?));
            }
            2 => {
                object.insert("plugin".to_string(), json!(field_string(&value)?));
            }
            3 => {
                object.insert("function".to_string(), json!(field_string(&value)?));
            }
            4 => {
                if let FieldValue::Bytes(bytes) = value {
                    object.insert("input".to_string(), bytes_to_json(&bytes));
                }
            }
            5 => {
                object.insert("business".to_string(), json!(field_string(&value)?));
            }
            6 => {
                object.insert("wasm".to_string(), json!(field_string(&value)?));
            }
            7 => {
                object.insert("name".to_string(), json!(field_string(&value)?));
            }
            8 => {
                // protobuf 用独立的 spec 字段承载声明对象；
                // 映射到 JSON 协议的 `plugin` 对象字段。
                if let FieldValue::Bytes(bytes) = value {
                    object.insert("plugin".to_string(), decode_plugin_spec(&bytes)?);
                }
            }
            9 => {
                if let FieldValue::Bytes(bytes) = value {
                    object.insert("manifest".to_string(), decode_manifest(&bytes)?);
                }
            }
            10 => {
                object.insert("health_check".to_string(), json!(field_string(&value)?));
            }
            11 => {
                object.insert("manifest_json".to_string(), json!(field_string(&value)?));
            }
            12 => {
                object.insert("input_text".to_string(), json!(field_string(&value)?));
            }
            _ => {}
        }

        Ok(())
    })?;

    Ok(Value::Object(object))
}


// --------------------------------------------------
// 响应编码：EngineResponse / PluginRecord
// --------------------------------------------------

/// 读取 JSON 对象中的字符串字段。
fn json_string<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

/// 将 JSON 字节数组还原为 protobuf `bytes`。
///
/// `field` 只用于错误信息，便于定位是请求 `input` 还是响应 `output` 出错。
fn json_to_bytes(value: &Value, field: &str) -> Result<Vec<u8>> {
    let items = value.as_array().ok_or_else(|| {
        HotEngineError::Configuration(format!("field '{field}' must be an array of bytes"))
    })?;

    items
        .iter()
        .map(|item| {
            item.as_u64()
                .and_then(|byte| u8::try_from(byte).ok())
                .ok_or_else(|| {
                    HotEngineError::Configuration(format!(
                        "field '{field}' must contain bytes (0-255)"
                    ))
                })
        })
        .collect()
}

/// 将 `PluginRecord` JSON 对象编码为 protobuf 消息。
fn encode_plugin_record(value: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();

    if let Some(plugin) = json_string(value, "plugin") {
        put_string_field(&mut out, 1, plugin);
    }
    if let Some(business) = json_string(value, "business") {
        put_string_field(&mut out, 2, business);
    }
    if let Some(version) = json_string(value, "version") {
        put_string_field(&mut out, 3, version);
    }
    if let Some(patch) = json_string(value, "patch") {
        put_string_field(&mut out, 4, patch);
    }
    if let Some(mode) = json_string(value, "mode") {
        put_string_field(&mut out, 5, mode);
    }
    if let Some(wasm) = json_string(value, "wasm") {
        put_string_field(&mut out, 6, wasm);
    }

    Ok(out)
}

/// 将 `EngineResponse` JSON 对象编码为 protobuf 消息。
///
/// 该响应结构与 JSON 调试协议一一对应：
/// 清单应用报告放在 `report_json` 字段，插件列表放在 `plugins` 重复字段。
pub fn encode_response(value: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();

    put_bool_field(
        &mut out,
        1,
        value.get("ok").and_then(Value::as_bool).unwrap_or(false),
    );

    if let Some(error) = json_string(value, "error") {
        put_string_field(&mut out, 2, error);
    }
    if let Some(output) = value.get("output") {
        put_bytes_field(&mut out, 3, &json_to_bytes(output, "output")?);
    }
    if let Some(output_text) = json_string(value, "output_text") {
        put_string_field(&mut out, 4, output_text);
    }
    if let Some(engine) = json_string(value, "engine") {
        put_string_field(&mut out, 5, engine);
    }
    if let Some(version) = json_string(value, "version") {
        put_string_field(&mut out, 6, version);
    }

    if let Some(plugins) = value.get("plugins").and_then(Value::as_array) {
        let is_report = value.get("loaded").is_some()
            || plugins
                .first()
                .is_some_and(|entry| entry.get("outcome").is_some());

        if is_report {
            let report = serde_json::to_string(value).map_err(|error| {
                HotEngineError::Configuration(format!("failed to encode report json: {error}"))
            })?;

            put_string_field(&mut out, 7, &report);
        } else {
            for plugin in plugins {
                put_bytes_field(&mut out, 8, &encode_plugin_record(plugin)?);
            }
        }
    }

    if let Some(plugin) = json_string(value, "plugin") {
        put_string_field(&mut out, 9, plugin);
    }
    if let Some(business) = json_string(value, "business") {
        put_string_field(&mut out, 10, business);
    }
    if let Some(outcome) = json_string(value, "outcome") {
        put_string_field(&mut out, 11, outcome);
    }
    if let Some(contains) = value.get("contains").and_then(Value::as_bool) {
        put_bool_field(&mut out, 12, contains);
    }
    if let Some(len) = value.get("len").and_then(Value::as_u64) {
        put_varint_field(&mut out, 13, len);
    }

    Ok(out)
}

/// 将 protobuf `PluginRecord` 消息解码为 JSON 对象。
///
/// 字段布局与 [`encode_plugin_record`] 一一对应。
fn decode_plugin_record(bytes: &[u8]) -> Result<Value> {
    let mut object = Map::new();

    for_each_field(bytes, |number, value| {
        match number {
            1 => {
                object.insert("plugin".to_string(), json!(field_string(&value)?));
            }
            2 => {
                object.insert("business".to_string(), json!(field_string(&value)?));
            }
            3 => {
                object.insert("version".to_string(), json!(field_string(&value)?));
            }
            4 => {
                object.insert("patch".to_string(), json!(field_string(&value)?));
            }
            5 => {
                object.insert("mode".to_string(), json!(field_string(&value)?));
            }
            6 => {
                object.insert("wasm".to_string(), json!(field_string(&value)?));
            }
            _ => {}
        }

        Ok(())
    })?;

    Ok(Value::Object(object))
}

/// 将 protobuf `EngineResponse` 消息解码为 JSON 响应对象。
///
/// 与 [`encode_response`] 互为逆运算，主要供 gRPC 网关桥接到 JSON 调试协议、
/// 以及跨语言链路的响应断言使用：
///
/// - 字段 7 的清单报告 JSON 会展开并合并到响应对象；
/// - 字段 8 的重复 `PluginRecord` 还原为 `plugins` 数组。
///
/// proto3 默认值（`false` / `0` / 空字符串）不会出现在 wire 上，
/// 因此 `ok` 在解码时先置为 `false`，与协议语义保持一致。
pub fn decode_response(bytes: &[u8]) -> Result<Value> {
    let mut object = Map::new();
    let mut plugins: Vec<Value> = Vec::new();

    // proto3 的布尔默认值为 false：未出现在 wire 上时按协议语义补齐，
    // 与各语言生成式 gRPC 客户端看到的值保持一致。
    object.insert("ok".to_string(), Value::Bool(false));
    object.insert("contains".to_string(), Value::Bool(false));

    for_each_field(bytes, |number, value| {
        match number {
            1 => {
                object.insert("ok".to_string(), json!(field_varint(&value)? != 0));
            }
            2 => {
                object.insert("error".to_string(), json!(field_string(&value)?));
            }
            3 => {
                if let FieldValue::Bytes(bytes) = value {
                    object.insert("output".to_string(), bytes_to_json(&bytes));
                }
            }
            4 => {
                object.insert("output_text".to_string(), json!(field_string(&value)?));
            }
            5 => {
                object.insert("engine".to_string(), json!(field_string(&value)?));
            }
            6 => {
                object.insert("version".to_string(), json!(field_string(&value)?));
            }
            7 => {
                let report: Value = serde_json::from_str(&field_string(&value)?).map_err(|error| {
                    HotEngineError::Configuration(format!("invalid report_json: {error}"))
                })?;

                if let Value::Object(fields) = report {
                    for (key, entry) in fields {
                        object.insert(key, entry);
                    }
                }
            }
            8 => {
                if let FieldValue::Bytes(bytes) = value {
                    plugins.push(decode_plugin_record(&bytes)?);
                }
            }
            9 => {
                object.insert("plugin".to_string(), json!(field_string(&value)?));
            }
            10 => {
                object.insert("business".to_string(), json!(field_string(&value)?));
            }
            11 => {
                object.insert("outcome".to_string(), json!(field_string(&value)?));
            }
            12 => {
                object.insert("contains".to_string(), json!(field_varint(&value)? != 0));
            }
            13 => {
                object.insert("len".to_string(), json!(field_varint(&value)?));
            }
            _ => {}
        }

        Ok(())
    })?;

    // 清单报告的 `plugins` 已随报告 JSON 合并，重复字段出现时以记录为准。
    if !plugins.is_empty() {
        object.insert("plugins".to_string(), Value::Array(plugins));
    }

    Ok(Value::Object(object))
}

// --------------------------------------------------
// gRPC 帧封装
// --------------------------------------------------

/// gRPC 帧头长度：1 字节压缩标志 + 4 字节大端消息长度。
const GRPC_FRAME_HEADER_LEN: usize = 5;

/// 将 protobuf 消息封装为 gRPC 长度前缀帧。
///
/// 压缩标志固定为 0（未压缩），与 gRPC over HTTP/2 的
/// `Length-Prefixed-Message` 编码一致。
pub fn encode_grpc_frame(payload: &[u8]) -> Vec<u8> {
    let length = u32::try_from(payload.len()).unwrap_or(u32::MAX).to_be_bytes();

    let mut frame = Vec::with_capacity(GRPC_FRAME_HEADER_LEN + payload.len());

    frame.push(0);
    frame.extend_from_slice(&length);
    frame.extend_from_slice(payload);

    frame
}

/// 从 gRPC 帧中解出 protobuf 消息。
///
/// 拒绝压缩消息、长度不匹配以及截断帧，避免跨语言调用时静默读错数据。
pub fn decode_grpc_frame(frame: &[u8]) -> Result<Vec<u8>> {
    if frame.len() < GRPC_FRAME_HEADER_LEN {
        return Err(HotEngineError::Configuration(
            "grpc frame is shorter than 5-byte header".to_string(),
        ));
    }

    if frame[0] != 0 {
        return Err(HotEngineError::Configuration(
            "compressed grpc frames are not supported".to_string(),
        ));
    }

    let length = u32::from_be_bytes(frame[1..5].try_into().unwrap()) as usize;
    let payload = &frame[GRPC_FRAME_HEADER_LEN..];

    if payload.len() != length {
        return Err(HotEngineError::Configuration(format!(
            "grpc frame length mismatch: header says {length}, got {}",
            payload.len()
        )));
    }

    Ok(payload.to_vec())
}

/// 生成 protobuf 格式的错误响应（永不失败、永不 panic）。
fn error_payload(message: &str) -> Vec<u8> {
    encode_response(&json!({"ok": false, "error": message})).unwrap_or_default()
}

// --------------------------------------------------
// HotEngine 协议入口
// --------------------------------------------------

impl HotEngine {
    /// 处理一个 protobuf `EngineRequest`，返回 protobuf `EngineResponse`。
    ///
    /// 与 [`Self::request_json`] 共用分派逻辑和全部业务校验；
    /// 任何解码/执行错误都编码为 `ok = false` 的响应，不跨 FFI 抛异常。
    pub async fn request_proto(&self, request: &[u8]) -> Vec<u8> {
        let result = async {
            let value = decode_request(request)?;

            self.dispatch(&value).await
        }
        .await;

        match result {
            Ok(response) => {
                encode_response(&response).unwrap_or_else(|error| error_payload(&error.to_string()))
            }
            Err(error) => error_payload(&error.to_string()),
        }
    }

    /// 处理一个 gRPC 长度前缀帧，返回同样格式的响应帧。
    ///
    /// 帧错误也会返回带错误响应的合法帧，便于 gRPC 网关统一处理。
    pub async fn request_grpc_frame(&self, frame: &[u8]) -> Vec<u8> {
        match decode_grpc_frame(frame) {
            Ok(payload) => encode_grpc_frame(&self.request_proto(&payload).await),
            Err(error) => encode_grpc_frame(&error_payload(&error.to_string())),
        }
    }
}


// --------------------------------------------------
// 请求编码：JSON -> Protobuf（供网关/测试构造消息）
// --------------------------------------------------

/// 将 `HealthCheckSpec` JSON 对象编码为 protobuf 消息。
fn encode_health_check(value: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();

    if let Some(function) = json_string(value, "function") {
        put_string_field(&mut out, 1, function);
    }
    if let Some(input) = json_string(value, "input") {
        put_string_field(&mut out, 2, input);
    }
    if let Some(expected) = json_string(value, "expected") {
        put_string_field(&mut out, 3, expected);
    }

    Ok(out)
}

/// 将 `PluginMode` 的 JSON 序列化名编码为枚举值。
fn encode_mode(value: &Value) -> u64 {
    match json_string(value, "mode") {
        Some("one_time") => 1,
        _ => 0,
    }
}

/// 将 `PluginSpec` JSON 对象编码为 protobuf 消息。
fn encode_plugin_spec(value: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();

    if let Some(id) = json_string(value, "id") {
        put_string_field(&mut out, 1, id);
    }
    if let Some(wasm) = json_string(value, "wasm") {
        put_string_field(&mut out, 2, wasm);
    }
    if let Some(version) = json_string(value, "version") {
        put_string_field(&mut out, 3, version);
    }
    if let Some(patch) = json_string(value, "patch") {
        put_string_field(&mut out, 4, patch);
    }
    if let Some(business) = json_string(value, "business") {
        put_string_field(&mut out, 5, business);
    }
    if let Some(function) = json_string(value, "business_function") {
        put_string_field(&mut out, 6, function);
    }

    put_varint_field(&mut out, 7, encode_mode(value));
    put_bool_field(
        &mut out,
        8,
        value
            .get("allow_patch_hotfix")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    );

    if let Some(health_check) = value.get("health_check") {
        if health_check.is_object() {
            put_bytes_field(&mut out, 9, &encode_health_check(health_check)?);
        }
    }

    Ok(out)
}

/// 将 `PluginManifest` JSON 对象编码为 protobuf 消息。
fn encode_manifest(value: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();

    if let Some(schema_version) = value.get("schema_version").and_then(Value::as_u64) {
        put_varint_field(&mut out, 1, schema_version);
    }
    if let Some(health_check) = value.get("health_check") {
        if health_check.is_object() {
            put_bytes_field(&mut out, 2, &encode_health_check(health_check)?);
        }
    }
    if let Some(plugins) = value.get("plugins").and_then(Value::as_array) {
        for plugin in plugins {
            put_bytes_field(&mut out, 3, &encode_plugin_spec(plugin)?);
        }
    }

    Ok(out)
}

/// 将 JSON 请求对象编码为 protobuf `EngineRequest` 消息。
///
/// 与 [`decode_request`] 互为逆运算：网关、跨语言桩代码和测试用例
/// 可以直接用它把 JSON 调试协议请求转成 protobuf 消息，无需引入
/// `prost` 等代码生成器。
///
/// 字段映射与 JSON 协议保持一致，特别注意两处多态字段：
///
/// - `plugin` 为字符串时写入字段 2；为对象（`declare` / `upgrade`）时写入字段 8；
/// - `manifest` 为对象时写入字段 9；为字符串时写入字段 11 的 `manifest_json`。
///
/// 未知字段会被忽略，避免消费端提前升级协议导致请求被拒绝。
pub fn encode_request(value: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();

    if let Some(op) = json_string(value, "op") {
        put_string_field(&mut out, 1, op);
    }

    match value.get("plugin") {
        Some(Value::String(plugin)) => put_string_field(&mut out, 2, plugin),

        // 对象形态交由字段 8 处理；`null` 视为未提供。
        Some(Value::Object(_)) | Some(Value::Null) | None => {}

        Some(_) => {
            return Err(HotEngineError::Configuration(
                "field 'plugin' must be a string or an object".to_string(),
            ));
        }
    }

    if let Some(function) = json_string(value, "function") {
        put_string_field(&mut out, 3, function);
    }

    match value.get("input") {
        Some(Value::String(text)) => put_bytes_field(&mut out, 4, text.as_bytes()),

        Some(input @ Value::Array(_)) => {
            let bytes = json_to_bytes(input, "input")?;
            put_bytes_field(&mut out, 4, &bytes);
        }

        Some(Value::Null) | None => {}

        Some(_) => {
            return Err(HotEngineError::Configuration(
                "field 'input' must be a string or an array of bytes".to_string(),
            ));
        }
    }

    if let Some(business) = json_string(value, "business") {
        put_string_field(&mut out, 5, business);
    }
    if let Some(wasm) = json_string(value, "wasm") {
        put_string_field(&mut out, 6, wasm);
    }
    if let Some(name) = json_string(value, "name") {
        put_string_field(&mut out, 7, name);
    }

    if let Some(plugin) = value.get("plugin") {
        if plugin.is_object() {
            put_bytes_field(&mut out, 8, &encode_plugin_spec(plugin)?);
        }
    }

    if let Some(health_check) = json_string(value, "health_check") {
        put_string_field(&mut out, 10, health_check);
    }

    match value.get("manifest") {
        Some(Value::Object(_)) => {
            let manifest = &value["manifest"];
            put_bytes_field(&mut out, 9, &encode_manifest(manifest)?);
        }

        Some(Value::String(text)) => {
            // `manifest_json` 优先级更高，避免同一字段写出两个值。
            if json_string(value, "manifest_json").is_none() {
                put_string_field(&mut out, 11, text);
            }
        }

        Some(Value::Null) | None => {}

        Some(_) => {
            return Err(HotEngineError::Configuration(
                "field 'manifest' must be an object or a json string".to_string(),
            ));
        }
    }

    if let Some(manifest_json) = json_string(value, "manifest_json") {
        put_string_field(&mut out, 11, manifest_json);
    }

    Ok(out)
}

