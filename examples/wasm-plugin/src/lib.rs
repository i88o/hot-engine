
use extism_pdk::*;

/// 插件健康检查。
///
/// 正常情况下返回 "ok"。
#[plugin_fn]
pub fn health_check(_input: String) -> FnResult<String> {
    Ok("ok".to_string())
}

/// 返回当前插件版本。
#[plugin_fn]
pub fn version(_input: String) -> FnResult<String> {
    Ok("1".to_string())
}



///负责的业务描述
#[plugin_fn]
pub fn BusinessDescription(_input: String) -> FnResult<String> {
    Ok("Coupon".to_string())
}
