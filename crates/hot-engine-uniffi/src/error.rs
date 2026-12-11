/// Errors exposed through the UniFFI interface.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("failed to initialize runtime: {0}")]
    RuntimeInitialization(String),

    #[error("engine operation failed: {0}")]
    Engine(String),
}
