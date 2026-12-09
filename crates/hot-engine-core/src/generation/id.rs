use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_GENERATION_ID: AtomicU64 = AtomicU64::new(1);

/// Generation 唯一标识
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GenerationId(u64);

impl GenerationId {
    pub fn new() -> Self {
        let id = NEXT_GENERATION_ID.fetch_add(1, Ordering::Relaxed);

        Self(id)
    }

    pub fn value(&self) -> u64 {
        self.0
    }
}

impl Default for GenerationId {
    fn default() -> Self {
        Self::new()
    }
}
