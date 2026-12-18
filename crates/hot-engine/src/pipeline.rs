//! Load gate that combines wasm file validation, fingerprint trust verification
//! and semantic version range checks before a plugin is loaded.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hot_engine_api::{HotEngineError, Result};

use crate::guard::{WasmFileGuard, WasmFileInfo};
use crate::trust::TrustStore;
use crate::version_set::{Version, VersionRange};

#[derive(Debug, Clone)]
pub struct GateDecision {
    pub plugin_id: String,
    pub wasm_path: PathBuf,
    pub fingerprint: u64,
    pub size_bytes: u64,
    pub version: Option<Version>,
    pub trusted: bool,
    pub version_permitted: bool,
}

impl GateDecision {
    pub fn is_admitted(&self) -> bool {
        self.trusted && self.version_permitted
    }

    pub fn to_text(&self) -> String {
        format!(
            "gate plugin={} fingerprint={:016x} size={} version={} trusted={} version_permitted={}",
            self.plugin_id,
            self.fingerprint,
            self.size_bytes,
            self.version
                .map(|version| version.to_string())
                .unwrap_or_else(|| "-".to_string()),
            self.trusted,
            self.version_permitted
        )
    }
}

#[derive(Debug, Clone)]
pub struct LoadGate {
    guard: WasmFileGuard,
    trust: Option<Arc<TrustStore>>,
    range: Option<VersionRange>,
}

impl LoadGate {
    pub fn new(guard: WasmFileGuard) -> Self {
        Self {
            guard,
            trust: None,
            range: None,
        }
    }

    pub fn with_trust(mut self, trust: Arc<TrustStore>) -> Self {
        self.trust = Some(trust);
        self
    }

    pub fn with_version_range(mut self, range: VersionRange) -> Self {
        self.range = Some(range);
        self
    }

    pub fn guard(&self) -> &WasmFileGuard {
        &self.guard
    }

    pub fn trust(&self) -> Option<&TrustStore> {
        self.trust.as_deref()
    }

    pub fn version_range(&self) -> Option<&VersionRange> {
        self.range.as_ref()
    }

    fn validate_plugin_id(plugin_id: &str) -> Result<()> {
        if plugin_id.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "gate plugin_id must not be empty".to_string(),
            ));
        }

        if plugin_id.len() > 128 {
            return Err(HotEngineError::Configuration(
                "gate plugin_id must not exceed 128 bytes".to_string(),
            ));
        }

        if plugin_id.chars().any(|character| character.is_control())
            || plugin_id.chars().any(|character| character.is_whitespace())
        {
            return Err(HotEngineError::Configuration(
                "gate plugin_id must not contain whitespace or control characters".to_string(),
            ));
        }

        Ok(())
    }

    pub fn check(
        &self,
        plugin_id: &str,
        wasm_path: impl AsRef<Path>,
        version: Option<&str>,
    ) -> Result<GateDecision> {
        Self::validate_plugin_id(plugin_id)?;

        let info: WasmFileInfo = self.guard.validate(wasm_path.as_ref())?;

        let parsed_version = match version {
            Some(text) => Some(Version::parse(text)?),
            None => None,
        };

        let trusted = match &self.trust {
            Some(store) => store.is_trusted(plugin_id, info.fingerprint),
            None => false,
        };

        let version_permitted = match (&self.range, &parsed_version) {
            (Some(range), Some(version)) => range.matches(version),
            (Some(range), None) => range.is_any(),
            (None, _) => true,
        };

        Ok(GateDecision {
            plugin_id: plugin_id.to_string(),
            wasm_path: info.path.clone(),
            fingerprint: info.fingerprint,
            size_bytes: info.size_bytes,
            version: parsed_version,
            trusted,
            version_permitted,
        })
    }

    pub fn require(
        &self,
        plugin_id: &str,
        wasm_path: impl AsRef<Path>,
        version: Option<&str>,
    ) -> Result<GateDecision> {
        let decision = self.check(plugin_id, wasm_path, version)?;

        if !decision.trusted {
            return Err(HotEngineError::Configuration(format!(
                "plugin '{}' is not trusted for loading",
                decision.plugin_id
            )));
        }

        if !decision.version_permitted {
            return Err(HotEngineError::Configuration(format!(
                "plugin '{}' version {} is outside the permitted range",
                decision.plugin_id,
                decision
                    .version
                    .map(|version| version.to_string())
                    .unwrap_or_else(|| "-".to_string())
            )));
        }

        Ok(decision)
    }

    pub fn verify_unchanged(
        &self,
        decision: &GateDecision,
        wasm_path: impl AsRef<Path>,
    ) -> Result<()> {
        let observed = self.guard.validate(wasm_path.as_ref())?;

        if observed.fingerprint != decision.fingerprint {
            return Err(HotEngineError::Configuration(format!(
                "plugin '{}' wasm file changed: expected {:016x}, observed {:016x}",
                decision.plugin_id, decision.fingerprint, observed.fingerprint
            )));
        }

        Ok(())
    }
}
