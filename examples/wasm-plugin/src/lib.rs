use extism_pdk::*;

/// 插件健康检查。
///
/// 模拟健康检查失败。
#[plugin_fn]
pub fn health_check(_input: String) -> FnResult<String> {
    Err(WithReturnCode::new(
        Error::msg("mock health check failed"),
        1,
    ))
}

/// 返回当前插件版本。
#[plugin_fn]
pub fn version(_input: String) -> FnResult<String> {
    Ok("broken".to_string())
}