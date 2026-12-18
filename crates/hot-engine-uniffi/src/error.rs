/// Errors exposed through the UniFFI interface.
///
/// 消费端（Kotlin / Java）依赖这些错误变体做精细的错误处理与重试决策，
/// 因此尽量把引擎内部错误映射为语义明确的变体，而不是统一塞进 `Engine`。
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("failed to initialize runtime: {0}")]
    RuntimeInitialization(String),

    /// 插件未注册或不存在。
    #[error("plugin not found: {0}")]
    NotFound(String),

    /// 插件已经注册，重复加载会被拒绝。
    #[error("plugin already exists: {0}")]
    AlreadyExists(String),

    /// 健康检查失败（热更新候选版本会被拒绝，旧版本继续服务）。
    #[error("plugin health check failed: {0}")]
    HealthCheck(String),

    /// 调用方传入的参数不合法（空 ID、空路径等）。
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// 其他引擎操作失败（Runtime、卸载、内部错误等）。
    #[error("engine operation failed: {0}")]
    Engine(String),
}

impl FfiError {
    /// 将 Facade 层错误映射为 UniFFI 错误。
    pub fn from_engine(error: hot_engine::HotEngineError) -> Self {
        use hot_engine::HotEngineError;

        match error {
            HotEngineError::AlreadyExists(id) => FfiError::AlreadyExists(id),
            HotEngineError::NotFound(id) => FfiError::NotFound(id),
            HotEngineError::HealthCheck(message) => FfiError::HealthCheck(message),
            HotEngineError::NotLoaded(message) => FfiError::NotFound(message),
            HotEngineError::Unload(message) => FfiError::Engine(format!("unload failed: {message}")),
            HotEngineError::Runtime(message) => FfiError::Engine(format!("runtime error: {message}")),
            HotEngineError::Configuration(message) => FfiError::InvalidInput(message),
            HotEngineError::Internal(message) => FfiError::Engine(format!("internal error: {message}")),
        }
    }
}
