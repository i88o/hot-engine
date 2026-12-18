//! Directory scan of wasm files into a plugin catalog with parsed versions and
//! strict mode.

use std::path::Path;

use hot_engine_api::{HotEngineError, Result};

use crate::guard::{WasmFileGuard, WasmFileInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub file_name: String,
    pub plugin_id: String,
    pub version: Option<String>,
    pub info: WasmFileInfo,
}

impl CatalogEntry {
    pub fn version_parts(&self) -> Option<(u64, u64, u64)> {
        self.version.as_deref().and_then(parse_version)
    }

    pub fn display(&self) -> String {
        match &self.version {
            Some(version) => format!("{}@{}", self.plugin_id, version),
            None => self.plugin_id.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSkip {
    pub file_name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct CatalogReport {
    pub entries: Vec<CatalogEntry>,
    pub skipped: Vec<CatalogSkip>,
}

impl CatalogReport {
    pub fn is_complete(&self) -> bool {
        self.skipped.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn plugin_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .entries
            .iter()
            .map(|entry| entry.plugin_id.clone())
            .collect();

        ids.sort();
        ids.dedup();
        ids
    }

    pub fn versions_of(&self, plugin_id: &str) -> Vec<&CatalogEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.plugin_id == plugin_id)
            .collect()
    }

    pub fn latest(&self, plugin_id: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.plugin_id == plugin_id)
            .max_by(|left, right| {
                left.version_parts()
                    .cmp(&right.version_parts())
                    .then_with(|| left.file_name.cmp(&right.file_name))
            })
    }
}

pub struct WasmCatalog {
    guard: WasmFileGuard,
}

impl WasmCatalog {
    pub fn new(guard: WasmFileGuard) -> Self {
        Self { guard }
    }

    pub fn guard(&self) -> &WasmFileGuard {
        &self.guard
    }

    pub fn scan(&self, dir: impl AsRef<Path>) -> Result<CatalogReport> {
        let dir = dir.as_ref();

        if !dir.is_dir() {
            return Err(HotEngineError::Configuration(format!(
                "catalog directory does not exist: {}",
                dir.display()
            )));
        }

        let read_dir = std::fs::read_dir(dir).map_err(|error| {
            HotEngineError::Configuration(format!(
                "catalog directory is not readable: {}: {error}",
                dir.display()
            ))
        })?;

        let mut entries: Vec<CatalogEntry> = Vec::new();
        let mut skipped: Vec<CatalogSkip> = Vec::new();

        for item in read_dir {
            let item = match item {
                Ok(item) => item,
                Err(error) => {
                    skipped.push(CatalogSkip {
                        file_name: "<unknown>".to_string(),
                        reason: error.to_string(),
                    });

                    continue;
                }
            };

            let path = item.path();

            if !path.is_file() {
                continue;
            }

            let file_name = match path.file_name().and_then(|name| name.to_str()) {
                Some(name) => name.to_string(),
                None => {
                    skipped.push(CatalogSkip {
                        file_name: path.display().to_string(),
                        reason: "file name is not valid UTF-8".to_string(),
                    });

                    continue;
                }
            };

            if !file_name.to_ascii_lowercase().ends_with(".wasm") {
                continue;
            }

            match self.guard.validate(&path) {
                Ok(info) => {
                    let (plugin_id, version) = split_name(&file_name);

                    entries.push(CatalogEntry {
                        file_name,
                        plugin_id,
                        version,
                        info,
                    });
                }
                Err(error) => {
                    skipped.push(CatalogSkip {
                        file_name,
                        reason: error.to_string(),
                    });
                }
            }
        }

        entries.sort_by(|left, right| {
            left.plugin_id
                .cmp(&right.plugin_id)
                .then_with(|| left.version_parts().cmp(&right.version_parts()))
                .then_with(|| left.file_name.cmp(&right.file_name))
        });

        skipped.sort_by(|left, right| left.file_name.cmp(&right.file_name));

        Ok(CatalogReport { entries, skipped })
    }

    pub fn scan_strict(&self, dir: impl AsRef<Path>) -> Result<Vec<CatalogEntry>> {
        let report = self.scan(dir)?;

        if let Some(skipped) = report.skipped.first() {
            return Err(HotEngineError::Configuration(format!(
                "catalog contains invalid wasm files: {} ({})",
                skipped.file_name, skipped.reason
            )));
        }

        Ok(report.entries)
    }
}

impl Default for WasmCatalog {
    fn default() -> Self {
        Self::new(WasmFileGuard::default())
    }
}

pub fn split_name(file_name: &str) -> (String, Option<String>) {
    let stem = file_name
        .strip_suffix(".wasm")
        .or_else(|| file_name.strip_suffix(".WASM"))
        .unwrap_or(file_name);

    match stem.rsplit_once('-') {
        Some((plugin_id, version)) if parse_version(version).is_some() => {
            (plugin_id.to_string(), Some(version.to_string()))
        }
        _ => (stem.to_string(), None),
    }
}

pub fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');

    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;

    if parts.next().is_some() {
        return None;
    }

    Some((major, minor, patch))
}
