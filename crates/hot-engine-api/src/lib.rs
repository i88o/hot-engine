mod config;
mod error;
mod manifest;
mod plugin;

pub use config::PluginConfig;
pub use error::{HotEngineError, Result};
pub use manifest::{
    DEFAULT_BUSINESS_FUNCTIONS, DEFAULT_HEALTH_CHECK_FUNCTION, DEFAULT_VERSION_FUNCTION,
    HealthCheckSpec, MANIFEST_SCHEMA_VERSION, PluginManifest, PluginMode, PluginSpec,
};
pub use plugin::PluginId;
