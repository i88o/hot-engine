//! Minimal INI document parser and writer with typed accessors and line-numbered
//! errors.

use std::fs;
use std::path::Path;
use std::time::Duration;

use hot_engine_api::{HotEngineError, Result};

pub const DEFAULT_SECTION: &str = "default";
pub const MAX_INI_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniSection {
    name: String,
    entries: Vec<(String, String)>,
}

impl IniSection {
    pub fn new(name: impl Into<String>) -> Result<Self> {
        let name = name.into();

        validate_token(&name, "section name")?;

        Ok(Self {
            name,
            entries: Vec::new(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn entries(&self) -> &[(String, String)] {
        &self.entries
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) -> Result<()> {
        let key = key.into();
        let value = value.into();

        validate_token(&key, "key")?;

        if value.contains('\n') || value.contains('\r') {
            return Err(HotEngineError::Configuration(
                "ini value must not contain line breaks".to_string(),
            ));
        }

        match self
            .entries
            .iter_mut()
            .find(|(existing, _)| existing == &key)
        {
            Some((_, slot)) => {
                *slot = value;
            }
            None => {
                self.entries.push((key, value));
            }
        }

        Ok(())
    }

    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.entries.len();

        self.entries.retain(|(existing, _)| existing != key);

        self.entries.len() != before
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn to_lines(&self) -> Vec<String> {
        let mut lines = Vec::with_capacity(self.entries.len() + 2);

        lines.push(format!("[{}]", self.name));

        for (key, value) in &self.entries {
            lines.push(format!("{} = {}", key, value));
        }

        lines.push(String::new());

        lines
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IniDocument {
    sections: Vec<IniSection>,
}

impl IniDocument {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut document = Self::new();
        let mut current: Option<IniSection> = None;

        for (index, raw_line) in text.lines().enumerate() {
            let line_number = index + 1;
            let line = raw_line.trim();

            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }

            if let Some(stripped) = line.strip_prefix('[') {
                let name = stripped.strip_suffix(']').ok_or_else(|| {
                    HotEngineError::Configuration(format!(
                        "ini line {}: section header must end with ']'",
                        line_number
                    ))
                })?;

                if let Some(section) = current.take() {
                    document.push_section(section)?;
                }

                current = Some(IniSection::new(name.trim())?);

                continue;
            }

            let (key, value) = line.split_once('=').ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "ini line {}: expected 'key = value'",
                    line_number
                ))
            })?;

            let key = key.trim();

            if key.is_empty() {
                return Err(HotEngineError::Configuration(format!(
                    "ini line {}: key must not be empty",
                    line_number
                )));
            }

            let value = value.trim();

            if current.is_none() {
                current = Some(IniSection::new(DEFAULT_SECTION)?);
            }

            let section = current.as_mut().ok_or_else(|| {
                HotEngineError::Internal("ini section state is unavailable".to_string())
            })?;

            if section.get(key).is_some() {
                return Err(HotEngineError::Configuration(format!(
                    "ini line {}: duplicate key '{}' in section '{}'",
                    line_number,
                    key,
                    section.name()
                )));
            }

            section.set(key, value)?;
        }

        if let Some(section) = current.take() {
            document.push_section(section)?;
        }

        Ok(document)
    }

    fn push_section(&mut self, section: IniSection) -> Result<()> {
        if self.sections.iter().any(|item| item.name == section.name) {
            return Err(HotEngineError::Configuration(format!(
                "ini section already exists: {}",
                section.name
            )));
        }

        self.sections.push(section);

        Ok(())
    }

    pub fn section(&self, name: &str) -> Option<&IniSection> {
        self.sections.iter().find(|section| section.name == name)
    }

    pub fn section_mut(&mut self, name: &str) -> Result<&mut IniSection> {
        validate_token(name, "section name")?;

        let position = self
            .sections
            .iter()
            .position(|section| section.name == name);

        match position {
            Some(index) => Ok(&mut self.sections[index]),
            None => {
                self.sections.push(IniSection::new(name)?);

                self.sections
                    .last_mut()
                    .ok_or_else(|| HotEngineError::Internal("ini section insert failed".to_string()))
            }
        }
    }

    pub fn set(
        &mut self,
        section: &str,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<()> {
        self.section_mut(section)?.set(key, value)
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.section(section).and_then(|item| item.get(key))
    }

    pub fn get_str(&self, section: &str, key: &str) -> Result<&str> {
        self.get(section, key).ok_or_else(|| {
            HotEngineError::Configuration(format!(
                "ini key missing: section '{}' key '{}'",
                section, key
            ))
        })
    }

    pub fn get_u64(&self, section: &str, key: &str) -> Result<u64> {
        let value = self.get_str(section, key)?;

        value.parse::<u64>().map_err(|_| {
            HotEngineError::Configuration(format!(
                "ini value is not a u64: section '{}' key '{}' value '{}'",
                section, key, value
            ))
        })
    }

    pub fn get_i64(&self, section: &str, key: &str) -> Result<i64> {
        let value = self.get_str(section, key)?;

        value.parse::<i64>().map_err(|_| {
            HotEngineError::Configuration(format!(
                "ini value is not an i64: section '{}' key '{}' value '{}'",
                section, key, value
            ))
        })
    }

    pub fn get_f64(&self, section: &str, key: &str) -> Result<f64> {
        let value = self.get_str(section, key)?;

        value.parse::<f64>().map_err(|_| {
            HotEngineError::Configuration(format!(
                "ini value is not an f64: section '{}' key '{}' value '{}'",
                section, key, value
            ))
        })
    }

    pub fn get_bool(&self, section: &str, key: &str) -> Result<bool> {
        let value = self.get_str(section, key)?;

        match value.to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" | "on" => Ok(true),
            "false" | "no" | "0" | "off" => Ok(false),
            _ => Err(HotEngineError::Configuration(format!(
                "ini value is not a bool: section '{}' key '{}' value '{}'",
                section, key, value
            ))),
        }
    }

    pub fn get_duration_ms(&self, section: &str, key: &str) -> Result<Duration> {
        let value = self.get_u64(section, key)?;

        if value == 0 {
            return Err(HotEngineError::Configuration(format!(
                "ini duration must be greater than zero: section '{}' key '{}'",
                section, key
            )));
        }

        Ok(Duration::from_millis(value))
    }

    pub fn sections(&self) -> &[IniSection] {
        &self.sections
    }

    pub fn section_names(&self) -> Vec<String> {
        self.sections
            .iter()
            .map(|section| section.name.clone())
            .collect()
    }

    pub fn remove_section(&mut self, name: &str) -> bool {
        let before = self.sections.len();

        self.sections.retain(|section| section.name != name);

        self.sections.len() != before
    }

    pub fn len(&self) -> usize {
        self.sections.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    pub fn to_text(&self) -> String {
        let mut lines: Vec<String> = Vec::new();

        for section in &self.sections {
            lines.extend(section.to_lines());
        }

        lines.join("\n")
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();

        if path.as_os_str().is_empty() {
            return Err(HotEngineError::Configuration(
                "ini save path must not be empty".to_string(),
            ));
        }

        fs::write(path, self.to_text()).map_err(|error| {
            HotEngineError::Runtime(format!("failed to write ini file {}: {}", path.display(), error))
        })
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();

        let metadata = fs::metadata(path).map_err(|error| {
            HotEngineError::Runtime(format!("failed to read ini file {}: {}", path.display(), error))
        })?;

        if metadata.len() > MAX_INI_BYTES {
            return Err(HotEngineError::Configuration(format!(
                "ini file {} is larger than {} bytes",
                path.display(),
                MAX_INI_BYTES
            )));
        }

        let text = fs::read_to_string(path).map_err(|error| {
            HotEngineError::Runtime(format!("failed to read ini file {}: {}", path.display(), error))
        })?;

        Self::parse(&text)
    }
}

fn validate_token(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(HotEngineError::Configuration(format!(
            "ini {} must not be empty",
            label
        )));
    }

    if value.len() > 128 {
        return Err(HotEngineError::Configuration(format!(
            "ini {} must not exceed 128 bytes",
            label
        )));
    }

    if value.chars().any(|character| character.is_control()) {
        return Err(HotEngineError::Configuration(format!(
            "ini {} must not contain control characters",
            label
        )));
    }

    if value.contains('=') || value.contains('[') || value.contains(']') {
        return Err(HotEngineError::Configuration(format!(
            "ini {} must not contain '=', '[' or ']'",
            label
        )));
    }

    Ok(())
}
