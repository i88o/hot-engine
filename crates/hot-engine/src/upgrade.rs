//! Upgrade level classification (patch / minor / major) and policy decisions.

use hot_engine_api::{HotEngineError, Result};

use crate::catalog::parse_version;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UpgradeLevel {
    Patch,
    Minor,
    Major,
}

impl UpgradeLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Patch => "patch",
            Self::Minor => "minor",
            Self::Major => "major",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradePolicy {
    PatchOnly,
    MinorAndPatch,
    All,
    Manual,
}

impl UpgradePolicy {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PatchOnly => "patch_only",
            Self::MinorAndPatch => "minor_and_patch",
            Self::All => "all",
            Self::Manual => "manual",
        }
    }

    pub fn allows(&self, level: UpgradeLevel) -> bool {
        match self {
            Self::PatchOnly => level == UpgradeLevel::Patch,
            Self::MinorAndPatch => level <= UpgradeLevel::Minor,
            Self::All => true,
            Self::Manual => false,
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "patch_only" | "patch" => Ok(Self::PatchOnly),
            "minor_and_patch" | "minor" => Ok(Self::MinorAndPatch),
            "all" | "auto" => Ok(Self::All),
            "manual" | "none" => Ok(Self::Manual),
            other => Err(HotEngineError::Configuration(format!(
                "unknown upgrade policy: {other}"
            ))),
        }
    }
}

impl Default for UpgradePolicy {
    fn default() -> Self {
        Self::PatchOnly
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpgradeRejectReason {
    InvalidVersion,
    SameVersion,
    Downgrade,
    NotPermitted,
}

impl UpgradeRejectReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InvalidVersion => "invalid_version",
            Self::SameVersion => "same_version",
            Self::Downgrade => "downgrade",
            Self::NotPermitted => "not_permitted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpgradeDecision {
    Apply { level: UpgradeLevel },
    Reject { reason: UpgradeRejectReason },
}

impl UpgradeDecision {
    pub fn is_apply(&self) -> bool {
        matches!(self, Self::Apply { .. })
    }

    pub fn level(&self) -> Option<UpgradeLevel> {
        match self {
            Self::Apply { level } => Some(*level),
            Self::Reject { .. } => None,
        }
    }

    pub fn reason(&self) -> Option<&UpgradeRejectReason> {
        match self {
            Self::Apply { .. } => None,
            Self::Reject { reason } => Some(reason),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Apply { level } => format!("apply {}", level.as_str()),
            Self::Reject { reason } => format!("reject {}", reason.as_str()),
        }
    }
}

pub fn classify(current: &str, candidate: &str) -> Result<UpgradeDecision> {
    let current_parts = parse_version(current.trim()).ok_or_else(|| {
        HotEngineError::Configuration(format!("invalid current version: {current}"))
    })?;

    let candidate_parts = parse_version(candidate.trim()).ok_or_else(|| {
        HotEngineError::Configuration(format!("invalid candidate version: {candidate}"))
    })?;

    if candidate_parts == current_parts {
        return Ok(UpgradeDecision::Reject {
            reason: UpgradeRejectReason::SameVersion,
        });
    }

    if candidate_parts < current_parts {
        return Ok(UpgradeDecision::Reject {
            reason: UpgradeRejectReason::Downgrade,
        });
    }

    let level = if candidate_parts.0 != current_parts.0 {
        UpgradeLevel::Major
    } else if candidate_parts.1 != current_parts.1 {
        UpgradeLevel::Minor
    } else {
        UpgradeLevel::Patch
    };

    Ok(UpgradeDecision::Apply { level })
}

pub fn decide(
    policy: UpgradePolicy,
    current: &str,
    candidate: &str,
) -> UpgradeDecision {
    match classify(current, candidate) {
        Ok(UpgradeDecision::Apply { level }) => {
            if policy.allows(level) {
                UpgradeDecision::Apply { level }
            } else {
                UpgradeDecision::Reject {
                    reason: UpgradeRejectReason::NotPermitted,
                }
            }
        }
        Ok(rejection) => rejection,
        Err(_) => UpgradeDecision::Reject {
            reason: UpgradeRejectReason::InvalidVersion,
        },
    }
}
