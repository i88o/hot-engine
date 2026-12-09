
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GenerationState {
    Created = 0,
    Active = 1,
    Retired = 2,
}

impl GenerationState {
    fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Created,
            1 => Self::Active,
            2 => Self::Retired,
            _ => unreachable!("invalid generation state"),
        }
    }
}

pub struct AtomicGenerationState {
    state: AtomicU8,
}

impl AtomicGenerationState {
    pub fn new(state: GenerationState) -> Self {
        Self {
            state: AtomicU8::new(state as u8),
        }
    }

    pub fn load(&self) -> GenerationState {
        GenerationState::from_u8(
            self.state.load(Ordering::Acquire),
        )
    }

    pub fn activate(&self) -> Result<(), GenerationState> {
        self.transition(
            GenerationState::Created,
            GenerationState::Active,
        )
    }

    pub fn retire(&self) -> Result<(), GenerationState> {
        self.transition(
            GenerationState::Active,
            GenerationState::Retired,
        )
    }

    /// 仅用于 Manager 在切换失败时回滚候选 Generation。
    pub fn rollback_activation(
        &self,
    ) -> Result<(), GenerationState> {
        self.transition(
            GenerationState::Active,
            GenerationState::Created,
        )
    }

    fn transition(
        &self,
        from: GenerationState,
        to: GenerationState,
    ) -> Result<(), GenerationState> {
        self.state
            .compare_exchange(
                from as u8,
                to as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map(|_| ())
            .map_err(GenerationState::from_u8)
    }
}
