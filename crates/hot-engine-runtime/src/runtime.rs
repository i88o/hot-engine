//! 基于 `wasmi` 解释器的插件运行时。
//!
//! ## 设计说明（为什么不再使用 extism / wasmtime）
//!
//! 原 `hot-engine-runtime` 直接依赖 `extism`，而 `extism` 1.x 依赖 `wasmtime` JIT。
//! `wasmtime`/`cranelift` 的 rustc 编译内存峰值极大（>2GB），在低内存环境
//! （1~2GB 沙箱、部分 CI 与嵌入式构建机）会被 OOM Kill。
//!
//! 因此本运行时改为使用轻量解释器 `wasmi` **直接实现 Extism 1.x 内核（kernel）协议**：
//! - 内核模块 `extism-runtime.wasm` 与 `extism` 1.42 发布版逐字节一致
//!   （`assets/extism-runtime.wasm`，由 include_bytes! 内嵌）；
//! - 插件仍由 `extism_pdk`（Rust）/ PDK（Go/JS 等）编译出的标准 Extism 插件，
//!   无需为用户重编插件；
//! - 宿主侧调用协议（alloc → 写输入 → input_set → 调用导出函数 →
//!   output_offset/output_length/error_get）与 `extism` 1.42 `Plugin::call` 完全对齐；
//! - 解释执行天然适合热更新场景：加载快、内存低、无 JIT 编译抖动；
//!   如需极限性能，可在自有机器上切回 extism/wasmtime 实现（见 README）。
//!
//! ## 每次调用的生命周期（与 extism 语义一致）
//! 1. 新建 `Store`（全新内核 + 全新插件实例，天然隔离上一次调用的内存）；
//! 2. 实例化内核模块，并把内核的全部导出注册到 `extism:host/env` 命名空间；
//! 3. 对插件导入中内核未提供的 `extism:host/env` 函数（如日志类）注入空实现；
//!    非内核命名空间的导入（如 WASI）直接报错——本引擎未启用 WASI；
//! 4. 实例化插件 → 分配内核内存写入输入 → `input_set`；
//! 5. 调用插件导出函数（无参数，0/1 个 i32 返回值）；
//! 6. 读取 `output_offset`/`output_length` 取回输出；`error_get` 非零则视为调用失败，
//!    错误信息即内核内存中的 UTF-8 字符串（与 extism `call_get_error_code` 行为一致）。
//!
//! ## 资源约束
//! - `fuel`：指令条数上限，可中断死循环；
//! - `memory_limit`：线性内存上限，防止插件申请数 GB 内存拖垮宿主进程。
//!
//! 两者互相独立：fuel 管不住内存增长，内存上限也管不住死循环。

use hot_engine_core::{PluginConfig, PluginRuntime, PluginWorker, RuntimeError};
use wasmi::{Config, Engine, Module};

use crate::limits::ResourceLimits;
use crate::worker::WasmiPluginWorker;

/// Extism 内核模块二进制（取自 extism 1.42 发布包，协议与官方实现逐字节一致）。
pub(crate) const EXTISM_KERNEL_WASM: &[u8] = include_bytes!("../assets/extism-runtime.wasm");

/// Extism 内核命名空间：插件（extism_pdk）从该命名空间导入内核函数。
pub(crate) const EXTISM_ENV_MODULE: &str = "extism:host/env";

/// 默认调用预算（wasmi fuel ≈ 指令条数）。
///
/// wasmi 解释器吞吐约 1~3 亿指令/秒，该默认值约等于 10~20 秒的纯计算上限，
/// 用于兜底防死循环；可通过 [`ExtismPluginRuntime::with_fuel_limit`] 调整。
pub const DEFAULT_FUEL_LIMIT: u64 = 2_000_000_000;

/// 默认单次调用的线性内存上限：64 MiB。
///
/// 单个 Wasm 插件实例的线性内存通常远小于该值；超过即视为异常插件，
/// 实例化或内存增长会被 wasmi 直接拒绝，避免拖垮宿主进程。
pub use crate::limits::DEFAULT_MEMORY_LIMIT_BYTES;

/// 内核导出函数清单：全部注册到 `extism:host/env`，供插件导入。
pub(crate) const KERNEL_EXPORT_FUNCTIONS: &[&str] = &[
    "alloc",
    "free",
    "length_unsafe",
    "length",
    "load_u8",
    "load_u64",
    "input_load_u8",
    "input_load_u64",
    "store_u8",
    "store_u64",
    "input_set",
    "output_set",
    "input_length",
    "input_offset",
    "output_length",
    "output_offset",
    "reset",
    "error_set",
    "error_get",
    "memory_bytes",
];

/// wasmi 运行时工厂。
///
/// 命名保留 `ExtismPluginRuntime`：对外行为与原 extism 实现完全兼容，
/// 仅底层由 wasmtime JIT 换成 wasmi 解释器（见模块注释）。
pub struct ExtismPluginRuntime {
    engine: Engine,
    kernel: Module,
    fuel_limit: u64,
    limits: ResourceLimits,
}

impl ExtismPluginRuntime {
    /// 创建运行时：开启 fuel 计量，预编译 Extism 内核模块。
    pub fn new() -> Self {
        Self::with_fuel_limit(DEFAULT_FUEL_LIMIT)
    }

    /// 以自定义 fuel 预算创建运行时。
    pub fn with_fuel_limit(fuel_limit: u64) -> Self {
        Self::with_limits(fuel_limit, DEFAULT_MEMORY_LIMIT_BYTES)
    }

    /// 以自定义 fuel 预算与内存上限创建运行时。
    pub fn with_limits(fuel_limit: u64, memory_limit: usize) -> Self {
        let limits = ResourceLimits::default()
            .with_memory_bytes(memory_limit)
            .expect("internal error: memory limit must be greater than zero");

        Self::with_resource_limits(fuel_limit, limits)
    }

    /// 以自定义 fuel 预算与完整资源上限创建运行时。
    pub fn with_resource_limits(fuel_limit: u64, limits: ResourceLimits) -> Self {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        // 内核模块是引擎自带的固定字节码，编译失败属于运行时内部错误。
        let kernel = Module::new(&engine, EXTISM_KERNEL_WASM)
            .expect("internal error: built-in extism kernel module failed to compile");
        Self {
            engine,
            kernel,
            fuel_limit,
            limits,
        }
    }

    /// 当前 fuel 预算。
    pub fn fuel_limit(&self) -> u64 {
        self.fuel_limit
    }

    /// 当前单次调用线性内存上限（字节）。
    pub fn memory_limit(&self) -> usize {
        self.limits.memory_bytes()
    }

    /// 当前完整资源上限。
    pub fn resource_limits(&self) -> ResourceLimits {
        self.limits
    }
}

impl Default for ExtismPluginRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginRuntime for ExtismPluginRuntime {
    /// 为一个插件创建 Worker（编译 wasm、校验导入）。
    ///
    /// Worker 必须在其执行线程内创建并被该线程独占使用（与 core 约定一致）。
    fn create_worker(&self, config: &PluginConfig) -> Result<Box<dyn PluginWorker>, RuntimeError> {
        // 加载本地 Wasm 文件。
        let wasm =
            std::fs::read(&config.wasm_path).map_err(|error| {
                RuntimeError::new(format!(
                    "failed to read wasm file '{}' for plugin '{}': {}",
                    config.wasm_path.display(),
                    config.name,
                    error
                ))
            })?;

        // 编译插件模块（wasmi 编译为内部 IR，内存占用小、速度快）。
        let plugin_module = Module::new(&self.engine, &wasm).map_err(|error| {
            RuntimeError::new(format!(
                "failed to compile wasm module for plugin '{}': {}",
                config.name, error
            ))
        })?;

        // 提前校验导入命名空间：除 extism:host/env 外一律拒绝，
        // 让“插件需要 WASI/HTTP 等宿主能力”的错误在加载阶段就暴露出来。
        for import in plugin_module.imports() {
            if import.module() != EXTISM_ENV_MODULE {
                return Err(RuntimeError::new(format!(
                    "plugin '{}' imports unsupported extern module '{}::{}' \
                     (this engine only provides the extism:host/env kernel environment; \
                     WASI is not enabled)",
                    config.name,
                    import.module(),
                    import.name()
                )));
            }
        }

        Ok(Box::new(WasmiPluginWorker::new(
            self.engine.clone(),
            self.kernel.clone(),
            plugin_module,
            self.fuel_limit,
            self.limits,
        )))
    }
}
