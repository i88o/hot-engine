/// Hot Engine 公共错误。
#[derive(Debug, thiserror::Error)]
pub enum HotEngineError {
    /// 插件已经注册。
    #[error("plugin already exists: {0}")]
    AlreadyExists(String),

    /// 插件不存在。
    #[error("plugin not found: {0}")]
    NotFound(String),

    /// 插件健康检查失败。
    #[error("plugin health check failed: {0}")]
    HealthCheck(String),

    /// 插件尚未加载。
    #[error("plugin is not loaded: {0}")]
    NotLoaded(String),

    /// 插件卸载失败。
    #[error("plugin unload failed: {0}")]
    Unload(String),

    /// Runtime 执行或加载错误。
    #[error("runtime error: {0}")]
    Runtime(String),

    /// 配置错误。
    #[error("configuration error: {0}")]
    Configuration(String),

    /// 插件清单解析或校验失败。
    #[error("manifest error: {0}")]
    Manifest(String),

    /// 未找到业务对应的插件。
    #[error("business not found: {0}")]
    BusinessNotFound(String),

    /// 业务标识冲突。
    #[error("business conflict: {0}")]
    BusinessConflict(String),

    /// 业务标识与插件声明不一致。
    #[error("business mismatch: {0}")]
    BusinessMismatch(String),

    /// 一次性导入的插件需要显式声明升级。
    #[error("manual upgrade required: {0}")]
    ManualUpgradeRequired(String),

    /// 内部错误。
    #[error("internal error: {0}")]
    Internal(String),
}

/// Hot Engine 公共结果类型。
pub type Result<T> = std::result::Result<T, HotEngineError>;
