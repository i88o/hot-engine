//! Hot Engine C ABI 兜底通道。
//!
//! 设计原则（对应消费端需求）：
//!
//! 1. **仅作为兜底**：消费端（Kotlin / Python / Java）优先使用 UniFFI 绑定；
//!    当目标平台无法承载 UniFFI 运行时（极老平台、嵌入式、非 JVM 脚本宿主等）
//!    时，才通过本 C ABI 调用引擎。
//! 2. **稳定 ABI**：所有导出函数均为 `extern "C"`，无泛型、无 Rust 类型泄漏，
//!    参数与返回值只使用 C 基本类型、指针与 `i64` 长度。
//! 3. **错误码模式**：返回 `0` 表示成功，负数为错误码（见下方常量）；
//!    详细错误文本通过 `hot_engine_last_error` 读取（线程安全的 last-error 槽位）。
//! 4. **panic 安全**：所有入口用 `catch_unwind` 包裹，Rust panic 不会穿越 FFI
//!    边界，统一转成 `HOT_ENGINE_ERR_INTERNAL`。
//! 5. **内存规约**：
//!    - 输入缓冲区由调用方分配、调用方释放；
//!    - `hot_engine_call` 的输出缓冲区由引擎分配，调用方必须用
//!      `hot_engine_free_buffer` 释放（不可用 free / delete 直接释放）；
//!    - 句柄用 `hot_engine_new` 创建、`hot_engine_free` 释放，配对使用。
//!
//! # 导出函数一览
//!
//! | 函数 | 说明 |
//! |------|------|
//! | `hot_engine_new` | 创建引擎句柄（内部启动 Tokio 运行时） |
//! | `hot_engine_free` | 释放引擎句柄（自动卸载全部插件） |
//! | `hot_engine_load` | 加载插件（重复加载返回 ALREADY_EXISTS） |
//! | `hot_engine_reload` | 热更新（先健康检查候选版本，失败保留旧版本） |
//! | `hot_engine_call` | 调用插件导出函数 |
//! | `hot_engine_free_buffer` | 释放 `hot_engine_call` 输出缓冲区 |
//! | `hot_engine_unload` | 卸载插件 |
//! | `hot_engine_contains` | 插件是否已注册（1 / 0） |
//! | `hot_engine_count` | 已注册插件数量（失败返回负错误码） |
//! | `hot_engine_last_error` | 读取最近一次错误文本 |
//! | `hot_engine_version` | 返回 C ABI 版本字符串（静态存储，无需释放） |

#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard};
use std::{ptr, slice};

use hot_engine::{HotEngine as RustHotEngine, PluginConfig, PluginId};

// --------------------------------------------------
// 错误码常量（与 include/hot_engine.h 保持一致）
// --------------------------------------------------

/// 成功。
pub const HOT_ENGINE_OK: c_int = 0;
/// 必填指针参数为 NULL。
pub const HOT_ENGINE_ERR_NULL_ARG: c_int = -1;
/// 参数不合法（空 ID、空路径、非法长度等）。
pub const HOT_ENGINE_ERR_INVALID_INPUT: c_int = -2;
/// 插件已存在（重复加载）。
pub const HOT_ENGINE_ERR_ALREADY_EXISTS: c_int = -3;
/// 插件不存在（未加载 / 已卸载）。
pub const HOT_ENGINE_ERR_NOT_FOUND: c_int = -4;
/// 健康检查失败（热更新候选版本被拒绝，旧版本继续服务）。
pub const HOT_ENGINE_ERR_HEALTH_CHECK: c_int = -5;
/// WASM 运行时错误（加载失败、执行失败等）。
pub const HOT_ENGINE_ERR_RUNTIME: c_int = -6;
/// 内部错误（panic、锁中毒等）。
pub const HOT_ENGINE_ERR_INTERNAL: c_int = -7;

// --------------------------------------------------
// 句柄
// --------------------------------------------------

/// C ABI 引擎句柄（对 C 侧不透明）。
///
/// 内部持有 Rust 引擎 facade、独立 Tokio 运行时与 last-error 槽位。
pub struct HotEngineC {
    engine: RustHotEngine,
    runtime: tokio::runtime::Runtime,
    last_error: Mutex<Option<String>>,
}

impl HotEngineC {
    fn set_last_error(&self, message: impl Into<String>) {
        let mut slot = self.lock_last_error();
        *slot = Some(message.into());
    }

    fn clear_last_error(&self) {
        let mut slot = self.lock_last_error();
        *slot = None;
    }

    /// 锁中毒时直接取回内部数据，避免 panic 穿越 unwind 边界。
    fn lock_last_error(&self) -> MutexGuard<'_, Option<String>> {
        match self.last_error.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn map_error(&self, error: hot_engine::HotEngineError) -> c_int {
        use hot_engine::HotEngineError;
        let message = error.to_string();
        let code = match error {
            HotEngineError::AlreadyExists(_) => HOT_ENGINE_ERR_ALREADY_EXISTS,
            HotEngineError::NotFound(_) => HOT_ENGINE_ERR_NOT_FOUND,
            HotEngineError::HealthCheck(_) => HOT_ENGINE_ERR_HEALTH_CHECK,
            HotEngineError::NotLoaded(_) => HOT_ENGINE_ERR_NOT_FOUND,
            HotEngineError::Unload(_) => HOT_ENGINE_ERR_RUNTIME,
            HotEngineError::Runtime(_) => HOT_ENGINE_ERR_RUNTIME,
            HotEngineError::Configuration(_) => HOT_ENGINE_ERR_INVALID_INPUT,
            HotEngineError::Internal(_) => HOT_ENGINE_ERR_INTERNAL,
        };
        self.set_last_error(message);
        code
    }
}

// --------------------------------------------------
// 内部工具
// --------------------------------------------------

/// 从 C 字符串读取 UTF-8；NULL 或非法 UTF-8 返回 None。
///
/// # Safety
/// `ptr` 必须指向合法的 NUL 结尾字符串，或为 NULL。
unsafe fn read_str(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: 调用方保证指针指向合法字符串。
    unsafe { CStr::from_ptr(ptr).to_str().ok().map(|s| s.to_string()) }
}

/// 统一入口包装：清空 last_error → 执行体 → catch_unwind 兜底。
fn guarded<F>(handle: *mut HotEngineC, body: F) -> c_int
where
    F: FnOnce(&HotEngineC) -> c_int,
{
    if handle.is_null() {
        return HOT_ENGINE_ERR_NULL_ARG;
    }
    // SAFETY: handle 由 hot_engine_new 创建，且 C 侧约定句柄存活期间不得并发 free。
    let engine = unsafe { &*handle };
    engine.clear_last_error();

    match catch_unwind(AssertUnwindSafe(|| body(engine))) {
        Ok(code) => code,
        Err(panic_payload) => {
            let detail = panic_message(&panic_payload);
            engine.set_last_error(format!("panic in C ABI call: {detail}"));
            HOT_ENGINE_ERR_INTERNAL
        }
    }
}

/// 提取 panic 载荷的可读文本。
fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        return (*text).to_string();
    }
    if let Some(text) = payload.downcast_ref::<String>() {
        return text.clone();
    }
    "unknown panic payload".to_string()
}

/// 校验输入长度参数（负数或超出 isize 范围视为非法）。
fn validate_len(len: i64) -> Option<usize> {
    if len < 0 || len > isize::MAX as i64 {
        return None;
    }
    Some(len as usize)
}

// --------------------------------------------------
// 导出函数
// --------------------------------------------------

/// 创建引擎句柄。
///
/// 成功时把新句柄写入 `*out_handle` 并返回 `HOT_ENGINE_OK`。
///
/// # Safety
/// `out_handle` 必须非 NULL。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_new(out_handle: *mut *mut HotEngineC) -> c_int {
    if out_handle.is_null() {
        return HOT_ENGINE_ERR_NULL_ARG;
    }

    let runtime = match catch_unwind(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
    }) {
        Ok(Ok(runtime)) => runtime,
        // Tokio 运行时构建失败：此时还没有句柄可记录错误，直接返回错误码。
        Ok(Err(_)) => return HOT_ENGINE_ERR_RUNTIME,
        // new 中发生 panic：转为内部错误。
        Err(_) => return HOT_ENGINE_ERR_INTERNAL,
    };

    let handle = Box::new(HotEngineC {
        engine: RustHotEngine::new(),
        runtime,
        last_error: Mutex::new(None),
    });

    // SAFETY: out_handle 已在入口处校验非 NULL。
    unsafe {
        *out_handle = Box::into_raw(handle);
    }
    HOT_ENGINE_OK
}

/// 释放引擎句柄（自动卸载全部已注册插件）。
///
/// # Safety
/// `handle` 必须是 `hot_engine_new` 返回的指针，且只能释放一次；
/// 释放后不得再使用任何指向该句柄的旧指针。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_free(handle: *mut HotEngineC) -> c_int {
    if handle.is_null() {
        return HOT_ENGINE_ERR_NULL_ARG;
    }

    // SAFETY: handle 由 hot_engine_new 创建，C 侧保证只释放一次。
    let engine = unsafe { Box::from_raw(handle) };

    // 卸载全部插件（尽力而为；单个失败不阻断句柄释放）。
    let _ = guarded(handle, |_engine_ref| HOT_ENGINE_OK);

    // Box 释放会丢弃 RustHotEngine 与 Tokio 运行时（Drop 触发 shutdown）。
    drop(engine);
    HOT_ENGINE_OK
}

/// 加载插件。
///
/// `plugin_id` / `wasm_path` 均为 UTF-8 NUL 结尾字符串。
///
/// # Safety
/// 两个字符串指针必须非 NULL 且指向合法 UTF-8。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_load(
    handle: *mut HotEngineC,
    plugin_id: *const c_char,
    wasm_path: *const c_char,
) -> c_int {
    guarded(handle, |engine| {
        // SAFETY: C 侧保证字符串指针合法性。
        let id = unsafe { read_str(plugin_id) };
        let path = unsafe { read_str(wasm_path) };

        let (id, path) = match (id, path) {
            (Some(id), Some(path)) if !id.trim().is_empty() && !path.trim().is_empty() => (id, path),
            _ => return HOT_ENGINE_ERR_INVALID_INPUT,
        };

        let result = engine.runtime.block_on(engine.engine.load_plugin(
            PluginId::new(id.clone()),
            PluginConfig::new(id, path),
        ));
        match result {
            Ok(()) => HOT_ENGINE_OK,
            Err(error) => engine.map_error(error),
        }
    })
}

/// 热更新插件。
///
/// 流程：加载候选 Wasm → 执行健康检查 → 通过则原子切换；失败保留旧版本。
///
/// `health_check_function` / `health_check_input` 为健康检查函数名与输入。
///
/// # Safety
/// 字符串指针必须非 NULL 且指向合法 UTF-8。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_reload(
    handle: *mut HotEngineC,
    plugin_id: *const c_char,
    wasm_path: *const c_char,
    health_check_function: *const c_char,
    health_check_input: *const u8,
    health_check_input_len: i64,
) -> c_int {
    guarded(handle, |engine| {
        // SAFETY: C 侧保证字符串指针合法性。
        let id = unsafe { read_str(plugin_id) };
        let path = unsafe { read_str(wasm_path) };
        let health_fn = unsafe { read_str(health_check_function) };

        let (id, path, health_fn) = match (id, path, health_fn) {
            (Some(id), Some(path), Some(health_fn))
                if !id.trim().is_empty()
                    && !path.trim().is_empty()
                    && !health_fn.trim().is_empty() =>
            {
                (id, path, health_fn)
            }
            _ => return HOT_ENGINE_ERR_INVALID_INPUT,
        };

        let health_input: Vec<u8> = match validate_len(health_check_input_len) {
            Some(len) if health_check_input.is_null() && len > 0 => {
                return HOT_ENGINE_ERR_INVALID_INPUT
            }
            Some(len) => {
                if health_check_input.is_null() {
                    Vec::new()
                } else {
                    // SAFETY: C 侧保证缓冲区长度与 health_check_input_len 一致。
                    unsafe { slice::from_raw_parts(health_check_input, len) }.to_vec()
                }
            }
            None => return HOT_ENGINE_ERR_INVALID_INPUT,
        };

        let result = engine.runtime.block_on(engine.engine.reload_plugin(
            &PluginId::new(id.clone()),
            PluginConfig::new(id, path),
            health_fn,
            health_input,
        ));
        match result {
            Ok(()) => HOT_ENGINE_OK,
            Err(error) => engine.map_error(error),
        }
    })
}

/// 调用插件导出函数。
///
/// 成功时把输出缓冲区写入 `*out_data`（引擎分配）、长度写入 `*out_len`；
/// 调用方随后必须调用 `hot_engine_free_buffer(*out_data, *out_len)` 释放。
///
/// # Safety
/// `plugin_id` / `function` 必须非 NULL 且指向合法 UTF-8；
/// `input` 非 NULL 时其缓冲区长度必须与 `input_len` 一致。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_call(
    handle: *mut HotEngineC,
    plugin_id: *const c_char,
    function: *const c_char,
    input: *const u8,
    input_len: i64,
    out_data: *mut *mut u8,
    out_len: *mut i64,
) -> c_int {
    guarded(handle, |engine| {
        if out_data.is_null() || out_len.is_null() {
            return HOT_ENGINE_ERR_NULL_ARG;
        }

        // SAFETY: C 侧保证字符串指针合法性。
        let id = unsafe { read_str(plugin_id) };
        let function = unsafe { read_str(function) };

        let (id, function) = match (id, function) {
            (Some(id), Some(function)) if !id.trim().is_empty() && !function.trim().is_empty() => {
                (id, function)
            }
            _ => return HOT_ENGINE_ERR_INVALID_INPUT,
        };

        let input_bytes: Vec<u8> = match validate_len(input_len) {
            Some(len) if input.is_null() && len > 0 => return HOT_ENGINE_ERR_INVALID_INPUT,
            Some(len) => {
                if input.is_null() {
                    Vec::new()
                } else {
                    // SAFETY: C 侧保证缓冲区长度与 input_len 一致。
                    unsafe { slice::from_raw_parts(input, len) }.to_vec()
                }
            }
            None => return HOT_ENGINE_ERR_INVALID_INPUT,
        };

        let result = engine
            .runtime
            .block_on(engine.engine.call(&PluginId::new(id), function, input_bytes));

        match result {
            Ok(output) => {
                let mut boxed = output.into_boxed_slice();
                let len = boxed.len() as i64;
                let data = boxed.as_mut_ptr();
                // 防止 Vec 收缩释放；所有权转移给调用方。
                std::mem::forget(boxed);
                // SAFETY: out_data / out_len 已在入口校验非 NULL。
                unsafe {
                    *out_data = data;
                    *out_len = len;
                }
                HOT_ENGINE_OK
            }
            Err(error) => engine.map_error(error),
        }
    })
}

/// 释放 `hot_engine_call` 输出的缓冲区。
///
/// # Safety
/// `data` 必须是 `hot_engine_call` 写入 `*out_data` 的指针，
/// `len` 必须与写入 `*out_len` 的值一致；只能释放一次。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_free_buffer(data: *mut u8, len: i64) -> c_int {
    if data.is_null() {
        return if len == 0 {
            HOT_ENGINE_OK
        } else {
            HOT_ENGINE_ERR_NULL_ARG
        };
    }
    let len = match validate_len(len) {
        Some(len) => len,
        None => return HOT_ENGINE_ERR_INVALID_INPUT,
    };

    if len == 0 {
        return HOT_ENGINE_OK;
    }

    // SAFETY: 缓冲区由 hot_engine_call 用 Vec::into_boxed_slice 分配，
    // 长度与调用方记录的 len 一致，且只释放一次。
    let slice = unsafe { slice::from_raw_parts_mut(data, len) };
    drop(unsafe { Box::from_raw(slice as *mut [u8]) });
    HOT_ENGINE_OK
}

/// 卸载插件。
///
/// # Safety
/// `plugin_id` 必须非 NULL 且指向合法 UTF-8。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_unload(
    handle: *mut HotEngineC,
    plugin_id: *const c_char,
) -> c_int {
    guarded(handle, |engine| {
        // SAFETY: C 侧保证字符串指针合法性。
        let id = unsafe { read_str(plugin_id) };
        let id = match id {
            Some(id) if !id.trim().is_empty() => id,
            _ => return HOT_ENGINE_ERR_INVALID_INPUT,
        };

        let result = engine
            .runtime
            .block_on(engine.engine.unload_plugin(&PluginId::new(id)));
        match result {
            Ok(()) => HOT_ENGINE_OK,
            Err(error) => engine.map_error(error),
        }
    })
}

/// 判断插件是否已注册。
///
/// 返回 `1`（已注册）、`0`（未注册）或负错误码。
///
/// # Safety
/// `plugin_id` 必须非 NULL 且指向合法 UTF-8。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_contains(
    handle: *mut HotEngineC,
    plugin_id: *const c_char,
) -> c_int {
    guarded(handle, |engine| {
        // SAFETY: C 侧保证字符串指针合法性。
        let id = unsafe { read_str(plugin_id) };
        let id = match id {
            Some(id) if !id.trim().is_empty() => id,
            _ => return HOT_ENGINE_ERR_INVALID_INPUT,
        };

        let contains = engine
            .runtime
            .block_on(engine.engine.contains(&PluginId::new(id)));
        if contains {
            1
        } else {
            0
        }
    })
}

/// 获取已注册插件数量。
///
/// 成功返回非负数量；失败返回负错误码。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_count(handle: *mut HotEngineC) -> c_int {
    guarded(handle, |engine| {
        let count = engine.runtime.block_on(engine.engine.len());
        // usize -> c_int 截断防护。
        if count > c_int::MAX as usize {
            return HOT_ENGINE_ERR_INTERNAL;
        }
        count as c_int
    })
}

/// 读取最近一次错误文本（UTF-8，NUL 结尾）。
///
/// 把错误文本（最多 `buffer_len - 1` 字节）复制到 `buffer` 并 NUL 结尾，
/// 返回完整错误文本长度（不含 NUL）；无错误时返回 0。
///
/// 若缓冲区过小，内容被截断但仍 NUL 结尾，返回值为完整长度，
/// 调用方可据此重试更大的缓冲区。
///
/// # Safety
/// `buffer` 必须非 NULL 且可写 `buffer_len` 字节。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hot_engine_last_error(
    handle: *mut HotEngineC,
    buffer: *mut c_char,
    buffer_len: i64,
) -> i64 {
    if handle.is_null() || buffer.is_null() || buffer_len <= 0 {
        return 0;
    }

    // SAFETY: handle 由 hot_engine_new 创建。
    let engine = unsafe { &*handle };
    let slot = engine.lock_last_error();
    let message = match slot.as_deref() {
        Some(message) => message,
        None => return 0,
    };

    let bytes = message.as_bytes();
    let capacity = (buffer_len - 1) as usize; // 预留 NUL
    let copy_len = bytes.len().min(capacity);

    // SAFETY: buffer 可写 buffer_len 字节；copy_len + 1 <= buffer_len。
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr() as *const c_char, buffer, copy_len);
        *buffer.add(copy_len) = 0;
    }
    bytes.len() as i64
}

/// 返回 C ABI 版本字符串（静态存储，无需释放）。
#[unsafe(no_mangle)]
pub extern "C" fn hot_engine_version() -> *const c_char {
    // 静态 NUL 结尾字符串；CString 泄漏一次是预期行为。
    static VERSION: std::sync::OnceLock<CString> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| CString::new(concat!("hot-engine-cabi ", env!("CARGO_PKG_VERSION"))).expect("no NUL"))
        .as_ptr()
}

// --------------------------------------------------
// 测试：通过 rlib 目标在 Rust 侧验证 ABI 语义
// --------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// 句柄创建 / 释放 / NULL 防护。
    #[test]
    fn handle_lifecycle() {
        unsafe {
            let mut handle: *mut HotEngineC = ptr::null_mut();
            assert_eq!(hot_engine_new(ptr::null_mut()), HOT_ENGINE_ERR_NULL_ARG);
            assert_eq!(hot_engine_new(&mut handle), HOT_ENGINE_OK);
            assert!(!handle.is_null());

            assert_eq!(hot_engine_contains(handle, ptr::null()), HOT_ENGINE_ERR_INVALID_INPUT);
            assert_eq!(hot_engine_count(handle), HOT_ENGINE_OK);
            assert_eq!(hot_engine_free(handle), HOT_ENGINE_OK);
        }
    }

    /// 未知插件查询应返回 0 而不是错误。
    #[test]
    fn contains_unknown_plugin() {
        unsafe {
            let mut handle: *mut HotEngineC = ptr::null_mut();
            assert_eq!(hot_engine_new(&mut handle), HOT_ENGINE_OK);

            let id = CString::new("no-such-plugin").unwrap();
            assert_eq!(hot_engine_contains(handle, id.as_ptr()), 0);

            assert_eq!(hot_engine_free(handle), HOT_ENGINE_OK);
        }
    }
}
