pub mod generation;
pub mod runtime;
pub mod worker;

pub use generation::{
    Generation, GenerationId, GenerationManager, GenerationState, SharedGeneration,
};

pub use runtime::{PluginConfig, PluginRuntime, PluginWorker, RuntimeError};

pub mod plugin;

pub use plugin::{
    BusinessProbe, HealthCheckRequest, ManifestApplyReport, PluginApplyReport, PluginManager,
    PluginManagerError, PluginOutcome, PluginRecord, PluginRegistry, PluginRegistryError,
    PluginUpdatePlan, PreparedGeneration, UpdateReason, plan_update,
};

pub use worker::{WorkerExitHandle, WorkerHandle};
