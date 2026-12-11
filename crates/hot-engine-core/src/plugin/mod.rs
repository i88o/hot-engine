mod error;
mod health;
mod manager;
mod policy;
mod record;
mod registry;
mod report;

pub use error::PluginManagerError;
pub use health::{BusinessProbe, HealthCheckRequest};
pub use manager::{PluginManager, PreparedGeneration};
pub use policy::{PluginUpdatePlan, UpdateReason, plan_update};
pub use record::PluginRecord;
pub use registry::{PluginRegistry, PluginRegistryError};
pub use report::{ManifestApplyReport, PluginApplyReport, PluginOutcome};
