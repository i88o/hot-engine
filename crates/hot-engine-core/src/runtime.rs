pub use hot_engine_api::PluginConfig;

/// Runtime 错误
#[derive(Debug)]
pub struct RuntimeError {
    message: String,
}

impl RuntimeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for RuntimeError {}

/// 单次调用的执行结果。
///
/// 除输出字节外，还回传本次调用实际消耗的指令数（fuel），
/// 供上层做预算度量、统计与告警。不支持计量的 Worker 返回 `None`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallOutcome {
    /// 插件输出。
    pub output: Vec<u8>,
    /// 本次调用消耗的 fuel（指令数）；无法计量时为 `None`。
    pub fuel_used: Option<u64>,
}

impl CallOutcome {
    pub fn new(output: Vec<u8>, fuel_used: Option<u64>) -> Self {
        Self { output, fuel_used }
    }

    /// 仅关心输出时使用。
    pub fn into_output(self) -> Vec<u8> {
        self.output
    }
}

/// 插件 Worker
///
/// Worker 必须在最终执行它的线程内部创建，
/// 并且由该线程独占使用。
///
/// 不要求 Send / Sync。
pub trait PluginWorker: 'static {
    /// 执行插件函数
    fn call(&mut self, function: &str, input: &[u8]) -> Result<Vec<u8>, RuntimeError>;

    /// 执行插件函数，并回传本次调用的 fuel 消耗。
    ///
    /// 默认实现退化为 [`PluginWorker::call`]，`fuel_used` 为 `None`。
    fn call_measured(
        &mut self,
        function: &str,
        input: &[u8],
    ) -> Result<CallOutcome, RuntimeError> {
        self.call(function, input)
            .map(|output| CallOutcome::new(output, None))
    }

    /// 覆盖后续调用的指令预算；不支持计量实现的 Worker 可以忽略。
    fn set_fuel_limit(&mut self, _fuel: u64) {}

    /// 当前指令预算；不支持的实现返回 `None`。
    fn fuel_limit(&self) -> Option<u64> {
        None
    }
}

/// 插件 Runtime 工厂
///
/// Runtime 可以在线程之间共享。
pub trait PluginRuntime: Send + Sync + 'static {
    /// 创建插件 Worker
    ///
    /// 实际调用时，应当在 Worker 最终执行的线程中创建。
    fn create_worker(&self, config: &PluginConfig) -> Result<Box<dyn PluginWorker>, RuntimeError>;
}
