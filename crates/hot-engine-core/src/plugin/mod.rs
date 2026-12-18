mod manager;

pub use manager::PluginManager;

mod error;

pub use error::PluginManagerError;

mod registry;

pub use registry::{PluginRegistry, PluginRegistryError};

mod self_healing;

pub use self_healing::{RebuildPolicy, SelfHealingManager};
