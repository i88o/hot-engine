//! 示例业务插件（与热更新消费端联调使用的“优惠券业务”占位实现）。
//!
//! 导出的三个函数与消费端 `ManifestDefaults` 的默认函数名一一对应：
//! - `health_check`          → 固定返回 "ok"（健康检查探针）
//! - `version`               → 返回插件自述版本号（业务识别用）
//! - `BusinessDescription`   → 返回业务标识 "Coupon"（防止拿错业务包）
//!
//! 使用 extism-pdk 编写，编译目标 `wasm32-unknown-unknown`，
//! 可被本引擎（wasmi 内核运行时）与任意 Extism 1.x 宿主加载。

#![allow(non_snake_case)]

use extism_pdk::{plugin_fn, FnResult};

/// 健康检查探针：固定返回 "ok"。
#[plugin_fn]
pub fn health_check(_input: String) -> FnResult<String> {
    Ok("ok".into())
}

/// 版本自述：返回 "1"（v1.0.0 的业务自述版本）。
#[plugin_fn]
pub fn version(_input: String) -> FnResult<String> {
    Ok("1".into())
}

/// 业务标识：返回 "Coupon"，消费端以此校验插件业务包未被调换。
#[plugin_fn]
pub fn BusinessDescription(_input: String) -> FnResult<String> {
    Ok("Coupon".into())
}

/// 业务示例：发放优惠券（返回一段 JSON 文本，便于联调观测）。
#[plugin_fn]
pub fn issue_coupon(_input: String) -> FnResult<String> {
    Ok("{\"coupon\":\"HOT-2026\",\"discount\":10}".into())
}



/// 压力测试：用于验证引擎的 duration budget 是否能够中断 WASM 执行。
#[plugin_fn]
pub fn slow(_input: String) -> FnResult<String> {
    let mut value = 0u64;

    for i in 0..100_000_000u64 {
        value = value.wrapping_add(i);
    }

    Ok(value.to_string())
}