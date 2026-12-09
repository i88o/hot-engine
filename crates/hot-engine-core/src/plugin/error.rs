use crate::RuntimeError;

/// 插件管理错误。
#[derive(Debug, thiserror::Error)]
pub enum PluginManagerError {
    #[error("runtime error: {0}")]
    Runtime(#[from] RuntimeError),

    #[error("plugin health check failed: {0}")]
    HealthCheck(String),

    #[error("generation activation failed: {0}")]
    Activation(String),

    #[error("plugin is not loaded")]
    NotLoaded,

    #[error("plugin unload failed: {0}")]
    Unload(String),
}
