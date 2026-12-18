mod manager;

pub use manager::PluginManager;

mod error;

pub use error::PluginManagerError;

mod registry;

pub use registry::{PluginRegistry, PluginRegistryError};
