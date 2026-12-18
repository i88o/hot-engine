//! Semantic version parsing, comparators and range matching with `^` and `~`
//! shorthand support.

use std::cmp::Ordering;
use std::fmt;

use hot_engine_api::{HotEngineError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let trimmed = text.trim();
        let core = trimmed
            .split_once('-')
            .map(|(head, _)| head)
            .unwrap_or(trimmed);

        let mut parts = core.split('.');

        let major = parts.next().ok_or_else(|| {
            HotEngineError::Configuration(format!("version '{}' is missing major", trimmed))
        })?;

        let minor = parts.next().unwrap_or("0");
        let patch = parts.next().unwrap_or("0");

        if parts.next().is_some() {
            return Err(HotEngineError::Configuration(format!(
                "version '{}' has too many components",
                trimmed
            )));
        }

        let major = major.parse::<u64>().map_err(|_| {
            HotEngineError::Configuration(format!("version '{}' has invalid major", trimmed))
        })?;

        let minor = minor.parse::<u64>().map_err(|_| {
            HotEngineError::Configuration(format!("version '{}' has invalid minor", trimmed))
        })?;

        let patch = patch.parse::<u64>().map_err(|_| {
            HotEngineError::Configuration(format!("version '{}' has invalid patch", trimmed))
        })?;

        Ok(Self::new(major, minor, patch))
    }

    pub fn bump_major(&self) -> Self {
        Self::new(self.major + 1, 0, 0)
    }

    pub fn bump_minor(&self) -> Self {
        Self::new(self.major, self.minor + 1, 0)
    }

    pub fn bump_patch(&self) -> Self {
        Self::new(self.major, self.minor, self.patch + 1)
    }

    pub fn is_prerelease(text: &str) -> bool {
        text.trim().contains('-')
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparator {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
}

impl Comparator {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Eq => "=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Lt => "<",
            Self::Le => "<=",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "=" | "==" => Some(Self::Eq),
            ">" => Some(Self::Gt),
            ">=" => Some(Self::Ge),
            "<" => Some(Self::Lt),
            "<=" => Some(Self::Le),
            _ => None,
        }
    }

    pub fn satisfied_by(&self, ordering: Ordering) -> bool {
        match self {
            Self::Eq => ordering == Ordering::Equal,
            Self::Gt => ordering == Ordering::Greater,
            Self::Ge => ordering != Ordering::Less,
            Self::Lt => ordering == Ordering::Less,
            Self::Le => ordering != Ordering::Greater,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionConstraint {
    pub comparator: Comparator,
    pub version: Version,
}

impl VersionConstraint {
    pub fn new(comparator: Comparator, version: Version) -> Self {
        Self {
            comparator,
            version,
        }
    }

    pub fn matches(&self, candidate: &Version) -> bool {
        self.comparator.satisfied_by(candidate.cmp(&self.version))
    }
}

impl fmt::Display for VersionConstraint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}{}", self.comparator.as_str(), self.version)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRange {
    constraints: Vec<VersionConstraint>,
    any: bool,
}

impl VersionRange {
    pub fn any() -> Self {
        Self {
            constraints: Vec::new(),
            any: true,
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let trimmed = text.trim();

        if trimmed.is_empty() {
            return Err(HotEngineError::Configuration(
                "version range must not be empty".to_string(),
            ));
        }

        if trimmed == "*" {
            return Ok(Self::any());
        }

        let mut constraints: Vec<VersionConstraint> = Vec::new();

        for part in trimmed.split(',') {
            let part = part.trim();

            if part.is_empty() {
                return Err(HotEngineError::Configuration(format!(
                    "version range '{}' contains an empty constraint",
                    trimmed
                )));
            }

            if let Some(rest) = part.strip_prefix('^') {
                let base = Version::parse(rest)?;

                let upper = if base.major > 0 {
                    base.bump_major()
                } else if base.minor > 0 {
                    base.bump_minor()
                } else {
                    base.bump_patch()
                };

                constraints.push(VersionConstraint::new(Comparator::Ge, base));
                constraints.push(VersionConstraint::new(Comparator::Lt, upper));

                continue;
            }

            if let Some(rest) = part.strip_prefix('~') {
                let base = Version::parse(rest)?;

                constraints.push(VersionConstraint::new(Comparator::Ge, base));
                constraints.push(VersionConstraint::new(Comparator::Lt, base.bump_minor()));

                continue;
            }

            let (comparator, rest) = if let Some(rest) = part.strip_prefix(">=") {
                (Comparator::Ge, rest)
            } else if let Some(rest) = part.strip_prefix("<=") {
                (Comparator::Le, rest)
            } else if let Some(rest) = part.strip_prefix('>') {
                (Comparator::Gt, rest)
            } else if let Some(rest) = part.strip_prefix('<') {
                (Comparator::Lt, rest)
            } else if let Some(rest) = part.strip_prefix("==") {
                (Comparator::Eq, rest)
            } else if let Some(rest) = part.strip_prefix('=') {
                (Comparator::Eq, rest)
            } else {
                (Comparator::Eq, part)
            };

            constraints.push(VersionConstraint::new(comparator, Version::parse(rest)?));
        }

        Ok(Self {
            constraints,
            any: false,
        })
    }

    pub fn matches(&self, candidate: &Version) -> bool {
        if self.any {
            return true;
        }

        self.constraints
            .iter()
            .all(|constraint| constraint.matches(candidate))
    }

    pub fn matches_text(&self, candidate: &str) -> Result<bool> {
        let version = Version::parse(candidate)?;

        Ok(self.matches(&version))
    }

    pub fn constraints(&self) -> &[VersionConstraint] {
        &self.constraints
    }

    pub fn is_any(&self) -> bool {
        self.any
    }

    pub fn is_empty(&self) -> bool {
        self.constraints.is_empty()
    }

    pub fn select_highest(&self, candidates: &[Version]) -> Option<Version> {
        let mut best: Option<Version> = None;

        for candidate in candidates {
            if !self.matches(candidate) {
                continue;
            }

            best = match best {
                Some(current) => {
                    if candidate > &current {
                        Some(*candidate)
                    } else {
                        Some(current)
                    }
                }
                None => Some(*candidate),
            };
        }

        best
    }

    pub fn to_text(&self) -> String {
        if self.any {
            return "*".to_string();
        }

        self.constraints
            .iter()
            .map(|constraint| constraint.to_string())
            .collect::<Vec<String>>()
            .join(", ")
    }
}

impl fmt::Display for VersionRange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.to_text())
    }
}
