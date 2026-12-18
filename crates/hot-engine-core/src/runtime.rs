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

/// 插件 Worker
///
/// Worker 必须在最终执行它的线程内部创建，
/// 并且由该线程独占使用。
///
/// 不要求 Send / Sync。
pub trait PluginWorker: 'static {
    /// 执行插件函数
    fn call(&mut self, function: &str, input: &[u8]) -> Result<Vec<u8>, RuntimeError>;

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
