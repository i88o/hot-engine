//! Redaction helpers that keep logs safe: preview long inputs, mask secrets and
//! shorten absolute paths.

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_PREVIEW_CHARS: usize = 64;
pub const DEFAULT_KEEP_PREFIX: usize = 12;
pub const DEFAULT_KEEP_SUFFIX: usize = 8;
pub const MASK_TEXT: &str = "***";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedactionPolicy {
    pub preview_chars: usize,
    pub keep_prefix: usize,
    pub keep_suffix: usize,
}

impl RedactionPolicy {
    pub fn new(
        preview_chars: usize,
        keep_prefix: usize,
        keep_suffix: usize,
    ) -> Result<Self> {
        if preview_chars == 0 {
            return Err(HotEngineError::Configuration(
                "redaction preview_chars must be greater than zero".to_string(),
            ));
        }

        if keep_prefix + keep_suffix >= preview_chars {
            return Err(HotEngineError::Configuration(
                "redaction keep_prefix + keep_suffix must be smaller than preview_chars".to_string(),
            ));
        }

        Ok(Self {
            preview_chars,
            keep_prefix,
            keep_suffix,
        })
    }

    pub fn preview(&self, value: &str) -> String {
        let total = value.chars().count();

        if total <= self.preview_chars {
            return value.to_string();
        }

        let prefix: String = value.chars().take(self.keep_prefix).collect();

        let suffix: String = value
            .chars()
            .rev()
            .take(self.keep_suffix)
            .collect::<Vec<char>>()
            .into_iter()
            .rev()
            .collect();

        format!(
            "{}...{}({} chars)",
            prefix,
            suffix,
            total
        )
    }

    pub fn mask(&self, value: &str) -> String {
        if value.is_empty() {
            return String::new();
        }

        format!("{}({} chars)", MASK_TEXT, value.chars().count())
    }

    pub fn preview_bytes(&self, bytes: &[u8]) -> String {
        if bytes.is_empty() {
            return "empty".to_string();
        }

        let preview: String = bytes
            .iter()
            .take(8)
            .map(|byte| format!("{:02x}", byte))
            .collect::<Vec<String>>()
            .join(" ");

        format!("{} bytes [{}]", bytes.len(), preview)
    }
}

impl Default for RedactionPolicy {
    fn default() -> Self {
        Self {
            preview_chars: DEFAULT_PREVIEW_CHARS,
            keep_prefix: DEFAULT_KEEP_PREFIX,
            keep_suffix: DEFAULT_KEEP_SUFFIX,
        }
    }
}

pub fn redact_input(bytes: &[u8]) -> String {
    RedactionPolicy::default().preview_bytes(bytes)
}

pub fn redact_secret(value: &str) -> String {
    let total = value.chars().count();

    if total <= 4 {
        return MASK_TEXT.to_string();
    }

    let prefix: String = value.chars().take(2).collect();

    let suffix: String = value
        .chars()
        .rev()
        .take(2)
        .collect::<Vec<char>>()
        .into_iter()
        .rev()
        .collect();

    format!("{}{}{}", prefix, MASK_TEXT, suffix)
}

pub fn redact_path(path: &str) -> String {
    let total = path.chars().count();

    if total <= DEFAULT_PREVIEW_CHARS {
        return path.to_string();
    }

    let parts: Vec<&str> = path.split('/').collect();

    if parts.len() <= 2 {
        return RedactionPolicy::default().preview(path);
    }

    format!(
        ".../{}/{}",
        parts[parts.len() - 2],
        parts[parts.len() - 1]
    )
}
