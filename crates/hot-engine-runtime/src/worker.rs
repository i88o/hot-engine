//! wasmi 插件 Worker：实现 Extism 1.x 内核调用协议。
//!
//! 调用协议逐步对齐 `extism` 1.42 `Plugin::raw_call`：
//! 1. 每次调用新建 `Store`（内核与插件都获得全新实例，天然重置状态）；
//! 2. 内核实例化 → 内核导出注册到 `extism:host/env` → 缺失导入补空实现；
//! 3. 插件实例化 → `alloc` 分配内核内存 → 写入输入 → `input_set`；
//! 4. 调用插件导出函数（无参，0/1 个结果）；
//! 5. `output_offset` + `output_length` 取输出；`error_get` 非零取错误字符串。
//!
//! 内核持有自己的线性内存（input/output 都存在内核内存里，与 extism 1.x 一致），
//! 插件通过导入的内核函数（input_load_u8 / store_u8 / output_set 等）与宿主交换数据。
//!
//! ## 资源约束
//! - **fuel**：约束指令条数，耗尽即 trap，可中断死循环；
//! - **StoreLimits**：约束线性内存上限，防止插件申请数 GB 内存拖垮宿主进程。
//!   两者互相独立，缺一不可。

use hot_engine_core::{CallOutcome, PluginWorker, RuntimeError};
use wasmi::{
    Engine, Extern, ExternType, Func, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, Val,
};

use crate::limits::ResourceLimits;
use crate::runtime::{DEFAULT_FUEL_LIMIT, EXTISM_ENV_MODULE, KERNEL_EXPORT_FUNCTIONS};

/// wasmi 插件 Worker（非 Send / Sync，由其执行线程独占使用）。
pub(crate) struct WasmiPluginWorker {
    engine: Engine,
    kernel: Module,
    plugin: Module,
    fuel_limit: u64,
    /// 单次调用的资源上限（内存、实例数、表、输出体积）。
    limits: ResourceLimits,
}

impl WasmiPluginWorker {
    /// 创建 Worker。`engine` 与 `kernel` 由运行时工厂共享（Module 可跨 Store 使用）。
    pub(crate) fn new(
        engine: Engine,
        kernel: Module,
        plugin: Module,
        fuel_limit: u64,
        limits: ResourceLimits,
    ) -> Self {
        Self {
            engine,
            kernel,
            plugin,
            fuel_limit,
            limits,
        }
    }

    /// 执行一次插件函数调用（完整内核协议）。
    pub(crate) fn raw_call(&self, function: &str, input: &[u8]) -> Result<Vec<u8>, RuntimeError> {
        self.raw_call_measured(function, input)
            .map(CallOutcome::into_output)
    }

    /// 执行一次插件函数调用，并回传本次消耗的 fuel。
    pub(crate) fn raw_call_measured(
        &self,
        function: &str,
        input: &[u8],
    ) -> Result<CallOutcome, RuntimeError> {
        // 1. 全新 Store + Linker：与 extism 的 reset-and-reinstantiate 语义一致。
        //
        // Store 挂载 StoreLimits：fuel 只约束指令条数，管不住线性内存增长；
        // 没有 limiter 时插件可申请数 GB 内存直到宿主 OOM。
        let limits = StoreLimitsBuilder::new()
            .memory_size(self.limits.memory_bytes())
            .instances(self.limits.instances())
            .table_elements(self.limits.table_elements())
            .tables(self.limits.tables())
            .build();
        let mut store = Store::new(&self.engine, limits);
        store.limiter(|state| state);
        store
            .set_fuel(self.fuel_limit)
            .map_err(|error| RuntimeError::new(format!("failed to set fuel: {error}")))?;

        let mut linker = Linker::<StoreLimits>::new(&self.engine);

        // 2. 实例化内核（内核无导入），并把导出注册到 extism:host/env。
        let kernel = self.instantiate_kernel(&mut store, &mut linker)?;

        // 3. 内核未覆盖的 extism:host/env 导入（日志等）注入空实现。
        self.add_stub_imports(&mut store, &mut linker)?;

        // 4. 实例化插件。
        let instance_pre = linker
            .instantiate(&mut store, &self.plugin)
            .map_err(|error| {
                RuntimeError::new(format!("failed to instantiate plugin: {error}"))
            })?;
        let plugin = instance_pre
            .start(&mut store)
            .map_err(|error| {
                RuntimeError::new(format!("failed to start plugin instance: {error}"))
            })?;

        // 5. 写入输入：alloc（内核内存）→ 写字节 → input_set(offset, len)。
        let memory = match kernel.get_export(&store, "memory") {
            Some(Extern::Memory(memory)) => memory,
            _ => {
                return Err(RuntimeError::new(
                    "internal error: extism kernel does not export a linear memory",
                ));
            }
        };
        let alloc = kernel
            .get_typed_func::<i64, i64>(&store, "alloc")
            .map_err(|error| RuntimeError::new(format!("missing kernel export 'alloc': {error}")))?;
        let input_set = kernel
            .get_typed_func::<(i64, i64), ()>(&store, "input_set")
            .map_err(|error| {
                RuntimeError::new(format!("missing kernel export 'input_set': {error}"))
            })?;

        let (offset, length): (i64, i64) = if input.is_empty() {
            // 与 extism memory_new 的空输入行为一致：句柄为 (0, 0)。
            (0, 0)
        } else {
            let offset = alloc
                .call(&mut store, input.len() as i64)
                .map_err(|error| RuntimeError::new(format!("kernel alloc failed: {error}")))?;
            if offset == 0 {
                return Err(RuntimeError::new(
                    "kernel out of memory while staging input",
                ));
            }
            memory
                .write(&mut store, offset as usize, input)
                .map_err(|error| {
                    RuntimeError::new(format!(
                        "failed to write input into kernel memory: {error}"
                    ))
                })?;
            (offset, input.len() as i64)
        };
        input_set
            .call(&mut store, (offset, length))
            .map_err(|error| RuntimeError::new(format!("kernel input_set failed: {error}")))?;

        // 6. 调用插件导出函数：0 个参数、至多 1 个 i32 结果（extism 协议约束）。
        let func = plugin
            .get_func(&store, function)
            .ok_or_else(|| RuntimeError::new(format!("function not found in plugin: '{function}'")))?;
        let ty = func.ty(&store);
        let result_count = ty.results().len();
        if result_count > 1 {
            return Err(RuntimeError::new(format!(
                "function '{function}' has {result_count} results, expected 0 or 1"
            )));
        }
        let mut results = vec![Val::I32(0); result_count];
        func.call(&mut store, &[], &mut results).map_err(|error| {
            let message = error.to_string();
            if message.to_lowercase().contains("fuel") {
                // fuel 耗尽给出明确提示，便于消费端区分超时与其他失败。
                RuntimeError::new(format!(
                    "plugin function '{function}' exhausted its fuel budget: {message}"
                ))
            } else {
                RuntimeError::new(format!("plugin function '{function}' failed: {message}"))
            }
        })?;

        // 6.1 读取本次调用实际消耗的 fuel：调用前预算 - 调用后剩余。
        //
        // 该差值即插件本次执行的指令数，供上层做预算度量与异常告警。
        let fuel_used = store
            .get_fuel()
            .ok()
            .map(|remaining| self.fuel_limit.saturating_sub(remaining));

        // 7. 读取输出与错误：output_offset/output_length 指向内核内存；
        //    error_get 非零表示插件主动报错（extism error）。
        let output_offset = self
            .kernel_call_zero_to_i64(&kernel, &mut store, "output_offset")?;
        let output_length =
            self.kernel_call_zero_to_i64(&kernel, &mut store, "output_length")?;
        let error_offset = self.kernel_call_zero_to_i64(&kernel, &mut store, "error_get")?;

        if error_offset != 0 {
            // 错误字符串存放在内核内存中；长度用内核 length(handle) 读取。
            let error_length = kernel
                .get_typed_func::<i64, i64>(&store, "length")
                .map_err(|error| {
                    RuntimeError::new(format!("missing kernel export 'length': {error}"))
                })?
                .call(&mut store, error_offset)
                .map_err(|error| {
                    RuntimeError::new(format!("kernel length(error) failed: {error}"))
                })?;
            let message = self
                .read_kernel_bytes(&store, &memory, error_offset, error_length)
                .and_then(|bytes| {
                    String::from_utf8(bytes)
                        .map_err(|error| RuntimeError::new(format!("error is not utf-8: {error}")))
                })
                .unwrap_or_else(|_| "plugin reported an error without message".to_string());
            return Err(RuntimeError::new(format!(
                "plugin function '{function}' returned an error: {message}"
            )));
        }

        if output_length == 0 {
            return Ok(CallOutcome::new(Vec::new(), fuel_used));
        }

        // 先校验长度再分配：插件报一个超大长度即可让宿主直接 OOM。
        let output_length = self.limits.check_output_length(output_length)?;

        let output = self
            .read_kernel_bytes(&store, &memory, output_offset, output_length as i64)
            .map_err(|error| {
                RuntimeError::new(format!("failed to read output from kernel memory: {error}"))
            })?;

        Ok(CallOutcome::new(output, fuel_used))
    }

    /// 实例化内核模块，并把内核导出（函数 + 内存 + extism_context 全局）注册到
    /// `extism:host/env` 命名空间，供插件导入。
    fn instantiate_kernel(
        &self,
        store: &mut Store<StoreLimits>,
        linker: &mut Linker<StoreLimits>,
    ) -> Result<Instance, RuntimeError> {
        let instance_pre = linker
            .instantiate(&mut *store, &self.kernel)
            .map_err(|error| {
                RuntimeError::new(format!("failed to instantiate extism kernel: {error}"))
            })?;
        let kernel = instance_pre
            .start(&mut *store)
            .map_err(|error| {
                RuntimeError::new(format!("failed to start extism kernel: {error}"))
            })?;

        for name in KERNEL_EXPORT_FUNCTIONS {
            if let Some(extern_item) = kernel.get_export(&*store, name) {
                linker
                    .define(EXTISM_ENV_MODULE, name, extern_item)
                    .map_err(|error| {
                        RuntimeError::new(format!(
                            "failed to register kernel export '{name}': {error}"
                        ))
                    })?;
            }
        }
        // 内核内存同样注册：部分 PDK 版本会从内核导入 memory。
        if let Some(memory) = kernel.get_export(&*store, "memory") {
            linker
                .define(EXTISM_ENV_MODULE, "memory", memory)
                .map_err(|error| {
                    RuntimeError::new(format!("failed to register kernel memory: {error}"))
                })?;
        }
        Ok(kernel)
    }

    /// 调用内核的“无参数 → i64”导出函数（output_offset / output_length / error_get）。
    fn kernel_call_zero_to_i64(
        &self,
        kernel: &Instance,
        store: &mut Store<StoreLimits>,
        name: &str,
    ) -> Result<i64, RuntimeError> {
        let func = kernel
            .get_typed_func::<(), i64>(&*store, name)
            .map_err(|error| {
                RuntimeError::new(format!("missing kernel export '{name}': {error}"))
            })?;
        func.call(&mut *store, ())
            .map_err(|error| RuntimeError::new(format!("kernel {name} failed: {error}")))
    }

    /// 对插件导入的、内核未提供的 `extism:host/env` 函数注入空实现。
    ///
    /// 典型场景：`log_debug/log_error/log_trace`（无返回）与 `get_log_level`（i32 返回）。
    /// 空实现按导入签名返回全零值，保持插件可加载；业务能力不受影响。
    fn add_stub_imports(
        &self,
        store: &mut Store<StoreLimits>,
        linker: &mut Linker<StoreLimits>,
    ) -> Result<(), RuntimeError> {
        for import in self.plugin.imports() {
            if import.module() != EXTISM_ENV_MODULE {
                continue; // 非内核命名空间已在加载阶段拒绝。
            }
            if linker.get(&*store, EXTISM_ENV_MODULE, import.name()).is_some() {
                continue; // 内核已提供。
            }
            let ty = match import.ty() {
                ExternType::Func(ty) => ty.clone(),
                other => {
                    return Err(RuntimeError::new(format!(
                        "unsupported import kind from extism:host/env::{}: {other:?}",
                        import.name()
                    )));
                }
            };
            let stub = Func::new(&mut *store, ty, |_, _, _| {
                // 结果缓冲已由 wasmi 预填充为默认值（全零），直接返回即可。
                Ok(())
            });
            linker
                .define(EXTISM_ENV_MODULE, import.name(), stub)
                .map_err(|error| {
                    RuntimeError::new(format!(
                        "failed to register stub for '{}': {error}",
                        import.name()
                    ))
                })?;
        }
        Ok(())
    }

    /// 从内核内存读取 `[offset, offset + length)` 字节。
    fn read_kernel_bytes(
        &self,
        store: &Store<StoreLimits>,
        memory: &Memory,
        offset: i64,
        length: i64,
    ) -> Result<Vec<u8>, RuntimeError> {
        if offset < 0 || length < 0 {
            return Err(RuntimeError::new("negative offset/length from kernel"));
        }
        let mut buffer = vec![0u8; length as usize];
        memory
            .read(store, offset as usize, &mut buffer)
            .map_err(|error| RuntimeError::new(error.to_string()))?;
        Ok(buffer)
    }
}

impl PluginWorker for WasmiPluginWorker {
    /// 执行插件函数（透传给内核协议实现）。
    fn call(&mut self, function: &str, input: &[u8]) -> Result<Vec<u8>, RuntimeError> {
        self.raw_call(function, input)
    }

    /// 执行插件函数，并回传本次消耗的 fuel。
    fn call_measured(
        &mut self,
        function: &str,
        input: &[u8],
    ) -> Result<CallOutcome, RuntimeError> {
        self.raw_call_measured(function, input)
    }

    /// 覆盖后续调用的指令预算。
    fn set_fuel_limit(&mut self, fuel: u64) {
        self.fuel_limit = fuel;
    }

    /// 当前指令预算。
    fn fuel_limit(&self) -> Option<u64> {
        Some(self.fuel_limit)
    }
}

/// 提醒：`DEFAULT_FUEL_LIMIT` 默认约 20 亿条指令（见 runtime.rs），
/// 可通过 `ExtismPluginRuntime::with_fuel_limit` 调整；fuel 耗尽会以
/// "exhausted its fuel budget" 错误返回，消费端可按需重试或告警。
const _: () = {
    assert!(DEFAULT_FUEL_LIMIT > 0);
};
