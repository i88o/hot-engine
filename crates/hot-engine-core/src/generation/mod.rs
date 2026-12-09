
mod id;
mod manager;
mod state;

pub use id::GenerationId;
pub use manager::GenerationManager;
pub use state::GenerationState;

use std::sync::Arc;

use crate::worker::WorkerHandle;
use state::AtomicGenerationState;

pub struct Generation {
    id: GenerationId,
    plugin_name: String,
    worker: WorkerHandle,
    state: AtomicGenerationState,
}

impl Generation {
    pub fn new(
        plugin_name: impl Into<String>,
        worker: WorkerHandle,
    ) -> Self {
        Self {
            id: GenerationId::new(),
            plugin_name: plugin_name.into(),
            worker,
            state: AtomicGenerationState::new(
                GenerationState::Created,
            ),
        }
    }

    pub fn id(&self) -> GenerationId {
        self.id
    }

    pub fn plugin_name(&self) -> &str {
        &self.plugin_name
    }

    pub fn state(&self) -> GenerationState {
        self.state.load()
    }

    pub fn worker(&self) -> &WorkerHandle {
        &self.worker
    }

    pub(crate) fn activate(
        &self,
    ) -> Result<(), GenerationState> {
        self.state.activate()
    }

    pub(crate) fn retire(
        &self,
    ) -> Result<(), GenerationState> {
        self.state.retire()
    }


    pub(crate) fn rollback_activation(
    &self,
) -> Result<(), GenerationState> {
    self.state.rollback_activation()
}
}

pub type SharedGeneration = Arc<Generation>;
