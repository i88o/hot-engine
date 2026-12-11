
//! Coupon 业务插件示例。
//!
//! 演示 Hot Engine 约定的三个导出函数：
//!
//! - `health_check`：健康检查，正常返回 `ok`；
//! - `version`：业务版本（`1` / `2`）；
//! - `BusinessDescription`：业务描述，用于业务路由，返回 `Coupon`。
//!
//! 通过 feature 可以构建不同补丁版本：
//!
//! - 默认：`version = 1`，`build = v1`；
//! - `--features v2`：`version = 2`，`build = v2`；
//! - `--features broken`：健康检查失败，用于回滚测试。

use extism_pdk::*;

/// 插件健康检查。
#[plugin_fn]
pub fn health_check(_input: String) -> FnResult<String> {
    #[cfg(feature = "broken")]
    {
        // 触发 trap，使健康检查调用失败。
        panic!("broken plugin health check");
    }

    #[cfg(not(feature = "broken"))]
    {
        Ok("ok".to_string())
    }
}

/// 返回当前插件业务版本。
#[plugin_fn]
pub fn version(_input: String) -> FnResult<String> {
    #[cfg(feature = "v2")]
    {
        Ok("2".to_string())
    }

    #[cfg(feature = "broken")]
    {
        Ok("broken".to_string())
    }

    #[cfg(not(any(feature = "v2", feature = "broken")))]
    {
        Ok("1".to_string())
    }
}

/// 负责的业务描述。
///
/// Hot Engine 调用该函数判定业务，并建立 `业务 -> 插件` 路由。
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

    #[cfg(feature = "broken")]
    {
        Ok("broken".to_string())
    }

    #[cfg(not(any(feature = "v2", feature = "broken")))]
    {
        Ok("v1".to_string())
    }
}

