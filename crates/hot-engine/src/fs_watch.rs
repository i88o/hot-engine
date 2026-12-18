//! Polling based file change detection using size and modification time stamps.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::UNIX_EPOCH;

use hot_engine_api::{HotEngineError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_millis: u64,
}

impl FileStamp {
    pub fn to_text(&self) -> String {
        format!(
            "{} size={} modified_ms={}",
            self.path.display(),
            self.size_bytes,
            self.modified_millis
        )
    }
}

#[derive(Debug, Clone)]
pub struct FileChange {
    pub key: String,
    pub path: PathBuf,
    pub previous: Option<FileStamp>,
    pub current: FileStamp,
}

impl FileChange {
    pub fn is_new(&self) -> bool {
        self.previous.is_none()
    }

    pub fn to_text(&self) -> String {
        match &self.previous {
            Some(previous) => format!(
                "{} changed: size {}->{} modified_ms {}->{}",
                self.key, previous.size_bytes, self.current.size_bytes,
                previous.modified_millis, self.current.modified_millis
            ),
            None => format!("{} appeared: {}", self.key, self.current.to_text()),
        }
    }
}

#[derive(Debug, Default)]
pub struct FileWatcher {
    stamps: RwLock<HashMap<String, FileStamp>>,
}

impl FileWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stamp_of(path: impl AsRef<Path>) -> Result<FileStamp> {
        let path = path.as_ref();

        let metadata = fs::metadata(path).map_err(|error| {
            HotEngineError::Runtime(format!("failed to stat {}: {}", path.display(), error))
        })?;

        let modified_millis = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);

        Ok(FileStamp {
            path: path.to_path_buf(),
            size_bytes: metadata.len(),
            modified_millis,
        })
    }

    fn validate_key(key: &str) -> Result<()> {
        if key.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "watcher key must not be empty".to_string(),
            ));
        }

        if key.len() > 256 {
            return Err(HotEngineError::Configuration(
                "watcher key must not exceed 256 bytes".to_string(),
            ));
        }

        if key.chars().any(|character| character.is_control()) {
            return Err(HotEngineError::Configuration(
                "watcher key must not contain control characters".to_string(),
            ));
        }

        Ok(())
    }

    pub fn register(&self, key: impl Into<String>, path: impl AsRef<Path>) -> Result<FileStamp> {
        let key = key.into();

        Self::validate_key(&key)?;

        let stamp = Self::stamp_of(path)?;

        let mut stamps = self
            .stamps
            .write()
            .map_err(|_| HotEngineError::Internal("file watcher poisoned".to_string()))?;

        stamps.insert(key, stamp.clone());

        Ok(stamp)
    }

    pub fn changed(&self, key: &str) -> Result<bool> {
        Self::validate_key(key)?;

        let previous = match self.stamps.read() {
            Ok(stamps) => stamps.get(key).cloned(),
            Err(_) => None,
        };

        let previous = previous.ok_or_else(|| {
            HotEngineError::Configuration(format!("watcher key '{}' is not registered", key))
        })?;

        let current = Self::stamp_of(&previous.path)?;

        Ok(current != previous)
    }

    pub fn refresh(&self, key: &str) -> Result<Option<FileChange>> {
        Self::validate_key(key)?;

        let previous = match self.stamps.read() {
            Ok(stamps) => stamps.get(key).cloned(),
            Err(_) => None,
        };

        let previous = previous.ok_or_else(|| {
            HotEngineError::Configuration(format!("watcher key '{}' is not registered", key))
        })?;

        let current = Self::stamp_of(&previous.path)?;

        if current == previous {
            return Ok(None);
        }

        let mut stamps = self
            .stamps
            .write()
            .map_err(|_| HotEngineError::Internal("file watcher poisoned".to_string()))?;

        stamps.insert(key.to_string(), current.clone());

        Ok(Some(FileChange {
            key: key.to_string(),
            path: current.path.clone(),
            previous: Some(previous),
            current,
        }))
    }

    pub fn poll(&self) -> Result<Vec<FileChange>> {
        let keys: Vec<String> = match self.stamps.read() {
            Ok(stamps) => stamps.keys().cloned().collect(),
            Err(_) => Vec::new(),
        };

        let mut changes: Vec<FileChange> = Vec::new();

        for key in keys {
            if let Some(change) = self.refresh(&key)? {
                changes.push(change);
            }
        }

        changes.sort_by(|left, right| left.key.cmp(&right.key));

        Ok(changes)
    }

    pub fn get(&self, key: &str) -> Option<FileStamp> {
        match self.stamps.read() {
            Ok(stamps) => stamps.get(key).cloned(),
            Err(_) => None,
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        match self.stamps.read() {
            Ok(stamps) => stamps.contains_key(key),
            Err(_) => false,
        }
    }

    pub fn remove(&self, key: &str) -> bool {
        match self.stamps.write() {
            Ok(mut stamps) => stamps.remove(key).is_some(),
            Err(_) => false,
        }
    }

    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = match self.stamps.read() {
            Ok(stamps) => stamps.keys().cloned().collect(),
            Err(_) => Vec::new(),
        };

        keys.sort();

        keys
    }

    pub fn tracked(&self) -> usize {
        match self.stamps.read() {
            Ok(stamps) => stamps.len(),
            Err(_) => 0,
        }
    }

    pub fn clear(&self) {
        if let Ok(mut stamps) = self.stamps.write() {
            stamps.clear();
        }
    }
}
