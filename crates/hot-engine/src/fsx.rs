//! Small file system helpers: directory creation, atomic writes, limited reads and
//! safe removal.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_MAX_READ_BYTES: u64 = 16 * 1024 * 1024;

pub fn ensure_dir(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();

    if path.as_os_str().is_empty() {
        return Err(HotEngineError::Configuration(
            "directory path must not be empty".to_string(),
        ));
    }

    if path.is_dir() {
        return Ok(());
    }

    fs::create_dir_all(path).map_err(|error| {
        HotEngineError::Runtime(format!(
            "failed to create directory {}: {}",
            path.display(),
            error
        ))
    })
}

pub fn ensure_parent_dir(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();

    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => ensure_dir(parent),
        _ => Ok(()),
    }
}

pub fn atomic_write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> Result<()> {
    let path = path.as_ref();

    if path.as_os_str().is_empty() {
        return Err(HotEngineError::Configuration(
            "target path must not be empty".to_string(),
        ));
    }

    ensure_parent_dir(path)?;

    let temporary = temporary_path(path);

    {
        let mut file = fs::File::create(&temporary).map_err(|error| {
            HotEngineError::Runtime(format!(
                "failed to create temporary file {}: {}",
                temporary.display(),
                error
            ))
        })?;

        file.write_all(contents.as_ref()).map_err(|error| {
            HotEngineError::Runtime(format!(
                "failed to write temporary file {}: {}",
                temporary.display(),
                error
            ))
        })?;

        file.sync_all().map_err(|error| {
            HotEngineError::Runtime(format!(
                "failed to sync temporary file {}: {}",
                temporary.display(),
                error
            ))
        })?;
    }

    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);

        return Err(HotEngineError::Runtime(format!(
            "failed to replace {}: {}",
            path.display(),
            error
        )));
    }

    Ok(())
}

fn temporary_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".to_string());

    let temporary = format!(".{}.tmp", file_name);

    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(temporary),
        _ => PathBuf::from(temporary),
    }
}

pub fn read_limited(path: impl AsRef<Path>, max_bytes: u64) -> Result<Vec<u8>> {
    let path = path.as_ref();

    if max_bytes == 0 {
        return Err(HotEngineError::Configuration(
            "read limit must be greater than zero".to_string(),
        ));
    }

    let metadata = fs::metadata(path).map_err(|error| {
        HotEngineError::Runtime(format!("failed to stat {}: {}", path.display(), error))
    })?;

    if metadata.len() > max_bytes {
        return Err(HotEngineError::Configuration(format!(
            "file {} is larger than {} bytes",
            path.display(),
            max_bytes
        )));
    }

    fs::read(path).map_err(|error| {
        HotEngineError::Runtime(format!("failed to read {}: {}", path.display(), error))
    })
}

pub fn read_text_limited(path: impl AsRef<Path>, max_bytes: u64) -> Result<String> {
    let bytes = read_limited(&path, max_bytes)?;

    String::from_utf8(bytes).map_err(|error| {
        HotEngineError::Configuration(format!(
            "file {} is not valid utf-8: {}",
            path.as_ref().display(),
            error
        ))
    })
}

pub fn remove_if_exists(path: impl AsRef<Path>) -> Result<bool> {
    let path = path.as_ref();

    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) => {
            if error.kind() == std::io::ErrorKind::NotFound {
                Ok(false)
            } else {
                Err(HotEngineError::Runtime(format!(
                    "failed to remove {}: {}",
                    path.display(),
                    error
                )))
            }
        }
    }
}

pub fn file_size(path: impl AsRef<Path>) -> Result<u64> {
    let path = path.as_ref();

    let metadata = fs::metadata(path).map_err(|error| {
        HotEngineError::Runtime(format!("failed to stat {}: {}", path.display(), error))
    })?;

    Ok(metadata.len())
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().is_file()
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    path.as_ref().is_dir()
}
