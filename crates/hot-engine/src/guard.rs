//! Wasm file pre-checks: existence, size limit, magic number, binary version and
//! FNV-1a fingerprint for change detection.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use hot_engine_api::{HotEngineError, Result};

pub const WASM_MAGIC: [u8; 4] = [0x00, 0x61, 0x73, 0x6d];
pub const WASM_VERSION_1: u32 = 1;
pub const DEFAULT_MAX_WASM_BYTES: u64 = 64 * 1024 * 1024;
pub const HEADER_LEN: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmFileInfo {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub version: u32,
    pub fingerprint: u64,
}

impl WasmFileInfo {
    pub fn size_kib(&self) -> u64 {
        self.size_bytes / 1024
    }

    pub fn is_version_1(&self) -> bool {
        self.version == WASM_VERSION_1
    }
}

#[derive(Debug, Clone)]
pub struct WasmFileGuard {
    max_size_bytes: u64,
    allow_other_versions: bool,
}

impl WasmFileGuard {
    pub fn new(max_size_bytes: u64) -> Result<Self> {
        if max_size_bytes == 0 {
            return Err(HotEngineError::Configuration(
                "max_size_bytes must be greater than zero".to_string(),
            ));
        }

        Ok(Self {
            max_size_bytes,
            allow_other_versions: false,
        })
    }

    pub fn with_any_version(mut self) -> Self {
        self.allow_other_versions = true;
        self
    }

    pub fn max_size_bytes(&self) -> u64 {
        self.max_size_bytes
    }

    pub fn inspect(path: impl AsRef<Path>) -> Result<WasmFileInfo> {
        Self::default().validate(path)
    }

    pub fn validate(&self, path: impl AsRef<Path>) -> Result<WasmFileInfo> {
        let path = path.as_ref();

        let metadata = std::fs::metadata(path).map_err(|error| {
            HotEngineError::Configuration(format!(
                "wasm file is not readable: {}: {error}",
                path.display()
            ))
        })?;

        if !metadata.is_file() {
            return Err(HotEngineError::Configuration(format!(
                "wasm path is not a file: {}",
                path.display()
            )));
        }

        let size_bytes = metadata.len();

        if size_bytes == 0 {
            return Err(HotEngineError::Configuration(format!(
                "wasm file is empty: {}",
                path.display()
            )));
        }

        if size_bytes > self.max_size_bytes {
            return Err(HotEngineError::Configuration(format!(
                "wasm file exceeds {} bytes: {} ({} bytes)",
                self.max_size_bytes,
                path.display(),
                size_bytes
            )));
        }

        if size_bytes < HEADER_LEN as u64 {
            return Err(HotEngineError::Configuration(format!(
                "wasm file is shorter than {} bytes: {}",
                HEADER_LEN,
                path.display()
            )));
        }

        let mut header = [0u8; HEADER_LEN];
        let mut file = File::open(path).map_err(|error| {
            HotEngineError::Configuration(format!(
                "wasm file is not readable: {}: {error}",
                path.display()
            ))
        })?;

        file.read_exact(&mut header).map_err(|error| {
            HotEngineError::Configuration(format!(
                "wasm header is not readable: {}: {error}",
                path.display()
            ))
        })?;

        if header[0..4] != WASM_MAGIC {
            return Err(HotEngineError::Configuration(format!(
                "wasm magic bytes are invalid: {}",
                path.display()
            )));
        }

        let version = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);

        if version != WASM_VERSION_1 && !self.allow_other_versions {
            return Err(HotEngineError::Configuration(format!(
                "unsupported wasm version {version}: {}",
                path.display()
            )));
        }

        let fingerprint = fingerprint_of(path)?;

        Ok(WasmFileInfo {
            path: path.to_path_buf(),
            size_bytes,
            version,
            fingerprint,
        })
    }

    pub fn ensure_same(&self, expected: &WasmFileInfo, path: impl AsRef<Path>) -> Result<()> {
        let current = self.validate(path)?;

        if current.fingerprint != expected.fingerprint {
            return Err(HotEngineError::Configuration(format!(
                "wasm file changed on disk: {}",
                current.path.display()
            )));
        }

        Ok(())
    }
}

impl Default for WasmFileGuard {
    fn default() -> Self {
        Self {
            max_size_bytes: DEFAULT_MAX_WASM_BYTES,
            allow_other_versions: false,
        }
    }
}

pub fn fingerprint_of(path: impl AsRef<Path>) -> Result<u64> {
    let mut file = File::open(path.as_ref()).map_err(|error| {
        HotEngineError::Configuration(format!(
            "wasm file is not readable: {}: {error}",
            path.as_ref().display()
        ))
    })?;

    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut buffer = [0u8; 8192];

    loop {
        let read = file.read(&mut buffer).map_err(|error| {
            HotEngineError::Configuration(format!(
                "wasm file is not readable: {}: {error}",
                path.as_ref().display()
            ))
        })?;

        if read == 0 {
            break;
        }

        for byte in &buffer[..read] {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    Ok(hash)
}
