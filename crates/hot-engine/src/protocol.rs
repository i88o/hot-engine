//! JSON 调试协议。
//!
//! 该协议是 C ABI、命令行工具以及临时联调的统一入口：
//! 请求与响应都是单个 JSON 文本，便于跨语言调用与抓包排查。
//!
//! # 请求
//!
//! ```json
//! {"op": "call", "plugin": "coupon", "function": "version", "input_text": ""}
//! ```
//!
//! # 响应
//!
//! ```json
//! {"ok": true, "output": [118, 49], "output_text": "v1"}
//! ```
//!
//! 失败时统一返回：
//!
//! ```json
//! {"ok": false, "error": "plugin not found: coupon"}
//! ```
//!
//! # 支持的 op
//!
//! | op | 说明 |
//! |---|---|
//! | `ping` | 探活，返回引擎版本 |
//! | `list` | 列出已注册插件及其版本记录 |
//! | `call` | 按插件 ID 调用函数 |
//! | `call_business` | 按业务标识调用函数 |
//! | `load` | 直接加载插件（不带版本信息） |
//! | `declare` | 按插件声明加载（含健康检查与业务校验） |
//! | `upgrade` | 显式声明一次性导入插件的升级 |
//! | `reload` | 直接热更新插件（不带版本信息） |
//! | `unload` | 卸载插件 |
//! | `apply_manifest` | 应用插件清单 |
//! | `business_of` | 查询插件业务标识 |
//! | `plugin_of_business` | 按业务标识查询插件 ID |
//! | `contains` | 查询插件是否已注册 |

use serde_json::{Value, json};

use crate::{
    HotEngine, HotEngineError, PluginConfig, PluginId, PluginManifest, PluginSpec, Result,
    report_to_json,
};

impl HotEngine {
    /// 处理一个 JSON 请求，返回 JSON 响应。
    ///
    /// 该入口不会返回 `Err`：所有错误都会包装成 `{"ok": false, ...}`，
    /// 便于 C ABI / 命令行跨语言调用。
    pub async fn request_json(&self, request: &str) -> String {
        match self.handle_request(request).await {
            Ok(response) => response.to_string(),
            Err(error) => error_response(&error.to_string()).to_string(),
        }
    }

    async fn handle_request(&self, request: &str) -> Result<Value> {
        let request: Value = serde_json::from_str(request).map_err(|error| {
            HotEngineError::Configuration(format!("invalid request json: {error}"))
        })?;

        self.dispatch(&request).await
    }

    /// 分派一个已解析的 JSON 请求对象。
    ///
    /// JSON 与 Protobuf 两种协议共用同一套分派逻辑，保证：
    /// 同一个语义请求在不同协议上得到等价的响应。
    pub(crate) async fn dispatch(&self, request: &Value) -> Result<Value> {
        let op = request
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or_default();

        match op {
            "ping" => Ok(json!({
                "ok": true,
                "engine": "hot-engine",
                "version": env!("CARGO_PKG_VERSION"),
            })),

            "list" => self.json_list().await,

            "call" => {
                let plugin_id = PluginId::new(require_str(&request, "plugin")?);
                let function = require_str(&request, "function")?;
                let input = input_bytes(&request)?;

                let output = self.call(&plugin_id, function, input).await?;

                Ok(output_response(output))
            }

            "call_business" => {
                let business = require_str(&request, "business")?;
                let function = require_str(&request, "function")?;
                let input = input_bytes(&request)?;

                let output = self.call_by_business(business, function, input).await?;

                Ok(output_response(output))
            }

            "load" => {
                let plugin_id = require_str(&request, "plugin")?;
                let wasm = require_str(&request, "wasm")?;
                let name = request
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(plugin_id);

                self.load_plugin(PluginId::new(plugin_id), PluginConfig::new(name, wasm))
                    .await?;

                Ok(ok_response())
            }

            "declare" => {
                let spec = spec_from_request(&request)?;

                self.declare_plugin(&spec).await?;

                Ok(json!({"ok": true, "plugin": spec.id}))
            }

            "upgrade" => {
                let spec = spec_from_request(&request)?;

                let outcome = self.upgrade_plugin(&spec).await?;

                Ok(json!({
                    "ok": true,
                    "plugin": spec.id,
                    "outcome": outcome.code(),
                }))
            }

            "reload" => {
                let plugin_id = PluginId::new(require_str(&request, "plugin")?);
                let wasm = require_str(&request, "wasm")?;

                let health_check_function = request
                    .get("health_check")
                    .and_then(Value::as_str)
                    .unwrap_or("health_check");

                let input = input_bytes(&request)?;

                self.reload_plugin(
                    &plugin_id,
                    PluginConfig::new(plugin_id.to_string(), wasm),
                    health_check_function,
                    input,
                )
                .await?;

                Ok(ok_response())
            }

            "unload" => {
                let plugin_id = PluginId::new(require_str(&request, "plugin")?);

                self.unload_plugin(&plugin_id).await?;

                Ok(ok_response())
            }

            "apply_manifest" => {
                let manifest = manifest_from_request(&request)?;

                let report = self.apply_manifest(&manifest).await?;

                let mut response = report_to_json(&report);

                if let Some(object) = response.as_object_mut() {
                    object.insert("ok".to_string(), Value::Bool(true));
                }

                Ok(response)
            }

            "business_of" => {
                let plugin_id = PluginId::new(require_str(&request, "plugin")?);

                Ok(json!({
                    "ok": true,
                    "plugin": plugin_id.to_string(),
                    "business": self.business_of(&plugin_id).await,
                }))
            }

            "plugin_of_business" => {
                let business = require_str(&request, "business")?;

                Ok(json!({
                    "ok": true,
                    "business": business,
                    "plugin": self
                        .plugin_for_business(business)
                        .await
                        .map(|plugin_id| plugin_id.into_string()),
                }))
            }

            "contains" => {
                let plugin_id = PluginId::new(require_str(&request, "plugin")?);

                Ok(json!({
                    "ok": true,
                    "plugin": plugin_id.to_string(),
                    "contains": self.contains(&plugin_id).await,
                    "len": self.len().await,
                }))
            }

            other => Err(HotEngineError::Configuration(format!(
                "unknown op '{other}'"
            ))),
        }
    }

    /// 插件列表 JSON。
    async fn json_list(&self) -> Result<Value> {
        let plugins: Vec<Value> = self
            .plugins()
            .await
            .into_iter()
            .map(|(plugin_id, record)| {
                json!({
                    "plugin": plugin_id.into_string(),
                    "business": record.business,
                    "version": record.version,
                    "patch": record.patch,
                    "mode": record.mode.as_str(),
                    "wasm": record.wasm_path.to_string_lossy(),
                })
            })
            .collect();

        Ok(json!({"ok": true, "plugins": plugins}))
    }
}

// --------------------------------------------------
// Helpers
// --------------------------------------------------

/// 读取必填字符串字段。
fn require_str<'a>(request: &'a Value, name: &str) -> Result<&'a str> {
    request
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| HotEngineError::Configuration(format!("missing field '{name}'")))
}

/// 解析输入字节。
///
/// 支持三种写法：
///
/// - `input_text`：UTF-8 文本；
/// - `input`：字符串，或 0-255 的字节数组。
fn input_bytes(request: &Value) -> Result<Vec<u8>> {
    if let Some(text) = request.get("input_text").and_then(Value::as_str) {
        return Ok(text.as_bytes().to_vec());
    }

    match request.get("input") {
        None | Some(Value::Null) => Ok(Vec::new()),

        Some(Value::String(text)) => Ok(text.as_bytes().to_vec()),

        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_u64()
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or_else(|| {
                        HotEngineError::Configuration(
                            "field 'input' must be an array of bytes (0-255)".to_string(),
                        )
                    })
            })
            .collect(),

        Some(_) => Err(HotEngineError::Configuration(
            "field 'input' must be a string or an array of bytes".to_string(),
        )),
    }
}

/// 从请求中解析插件声明。
fn spec_from_request(request: &Value) -> Result<PluginSpec> {
    let value = request
        .get("plugin")
        .ok_or_else(|| HotEngineError::Configuration("missing field 'plugin'".to_string()))?;

    if !value.is_object() {
        return Err(HotEngineError::Configuration(
            "field 'plugin' must be an object for this op".to_string(),
        ));
    }

    serde_json::from_value(value.clone())
        .map_err(|error| HotEngineError::Manifest(format!("invalid plugin spec: {error}")))
}

/// 从请求中解析插件清单。
fn manifest_from_request(request: &Value) -> Result<PluginManifest> {
    if let Some(text) = request.get("manifest_json").and_then(Value::as_str) {
        return PluginManifest::from_json(text);
    }

    let value = request
        .get("manifest")
        .ok_or_else(|| HotEngineError::Configuration("missing field 'manifest'".to_string()))?;

    if let Some(text) = value.as_str() {
        return PluginManifest::from_json(text);
    }

    serde_json::from_value(value.clone())
        .map_err(|error| HotEngineError::Manifest(format!("invalid manifest: {error}")))
}

/// 成功响应。
fn ok_response() -> Value {
    json!({"ok": true})
}

/// 调用结果响应。
fn output_response(output: Vec<u8>) -> Value {
    match String::from_utf8(output.clone()) {
        Ok(text) => json!({
            "ok": true,
            "output": output,
            "output_text": text,
        }),

        Err(_) => json!({
            "ok": true,
            "output": output,
        }),
    }
}

/// 错误响应。
fn error_response(message: &str) -> Value {
    json!({"ok": false, "error": message})
}
