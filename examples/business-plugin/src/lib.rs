//! 业务插件示例。
//!
//! 该插件演示 Hot Engine 约定的三个导出函数：
//!
//! - `health_check`：健康检查；
//! - `version`：业务版本；
//! - `BusinessDescription`：业务描述，用于业务路由。
//!
//! 另外提供 `build` 与 `describe`，方便热更新测试观察当前运行的补丁版本。

use extism_pdk::*;

/// 插件健康检查。
///
/// 正常情况下返回 `ok`。
#[plugin_fn]
pub fn health_check(_input: String) -> FnResult<String> {
    Ok("ok".to_string())
}

/// 返回当前插件业务版本。
#[plugin_fn]
pub fn version(_input: String) -> FnResult<String> {
    Ok("2.1.0".to_string())
}

/// 负责的业务描述。
///
/// Hot Engine 会调用该函数判定插件业务，并建立 `业务 -> 插件` 路由。
#[plugin_fn]
pub fn BusinessDescription(_input: String) -> FnResult<String> {
    Ok("Coupon".to_string())
}

/// 返回当前补丁标识，用于验证补丁热更新是否生效。
#[plugin_fn]
pub fn build(_input: String) -> FnResult<String> {
    #[cfg(feature = "v2")]
    {
        Ok("v2".to_string())
    }

    #[cfg(not(feature = "v2"))]
    {
        Ok("v1".to_string())
    }
}

/// 返回业务描述与补丁版本的组合，便于人眼确认。
#[plugin_fn]
pub fn describe(_input: String) -> FnResult<String> {
    #[cfg(feature = "v2")]
    {
        Ok("Coupon:2.1.0:v2".to_string())
    }

    #[cfg(not(feature = "v2"))]
    {
        Ok("Coupon:2.1.0:v1".to_string())
    }
}
