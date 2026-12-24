// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned canonical UI asset metadata headers and validation errors.
//!
//! Covers all text-based UI asset formats (`.aeuitree`, `.aeuitemplate`, `.aeuistyle`,
//! `.aeuitheme`, `.aeuianim`, `.aeuiflow`, `.aeuiaction`, `.aeuiloc`) with explicit
//! `format_version` bounds so upgrades stay explicit and corrupted versions are rejected.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Current canonical format version shared by engine UI asset schemas (`v1 -> v2`).
pub const CURRENT_UI_ASSET_FORMAT_VERSION: u32 = 2;

/// Canonical classification of a versioned text UI asset file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiAssetKind {
    /// Complete screen or world-space UI entity hierarchy (`.aeuitree`).
    #[default]
    Tree,
    /// Parameterized reusable UI component template with slots and variants (`.aeuitemplate`).
    Template,
    /// Selector-based stylesheet rules (`.aeuistyle`).
    Style,
    /// Theme design token bundle (`.aeuitheme`).
    Theme,
    /// EntityGuid-targeted keyframe/curve timeline (`.aeuianim`).
    Animation,
    /// Screen navigation graph (`.aeuiflow`).
    Flow,
    /// Visual state machine transition graph (`.aeuism`).
    StateMachine,
    /// Declarative trigger-to-action interaction rules (`.aeuiaction`).
    ActionGraph,
    /// Localization string table keyed by locale (`.aeuiloc`).
    Localization,
    /// Declarative MVVM data binding table (`.aeuibind`).
    Binding,
}

impl UiAssetKind {
    /// Returns the canonical lowercase file extension (without leading dot) for this UI asset kind.
    #[inline]
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Tree => "aeuitree",
            Self::Template => "aeuitemplate",
            Self::Style => "aeuistyle",
            Self::Theme => "aeuitheme",
            Self::Animation => "aeuianim",
            Self::Flow => "aeuiflow",
            Self::StateMachine => "aeuism",
            Self::ActionGraph => "aeuiaction",
            Self::Localization => "aeuiloc",
            Self::Binding => "aeuibind",
        }
    }

    /// Resolves a [`UiAssetKind`] from an ASCII case-insensitive extension string.
    #[must_use]
    pub fn from_extension(ext: &str) -> Option<Self> {
        let trimmed = ext.trim().trim_start_matches('.');
        if trimmed.eq_ignore_ascii_case("aeuitree") {
            Some(Self::Tree)
        } else if trimmed.eq_ignore_ascii_case("aeuitemplate") {
            Some(Self::Template)
        } else if trimmed.eq_ignore_ascii_case("aeuistyle") {
            Some(Self::Style)
        } else if trimmed.eq_ignore_ascii_case("aeuitheme") {
            Some(Self::Theme)
        } else if trimmed.eq_ignore_ascii_case("aeuianim") {
            Some(Self::Animation)
        } else if trimmed.eq_ignore_ascii_case("aeuiflow") {
            Some(Self::Flow)
        } else if trimmed.eq_ignore_ascii_case("aeuism") {
            Some(Self::StateMachine)
        } else if trimmed.eq_ignore_ascii_case("aeuiaction") {
            Some(Self::ActionGraph)
        } else if trimmed.eq_ignore_ascii_case("aeuiloc") {
            Some(Self::Localization)
        } else if trimmed.eq_ignore_ascii_case("aeuibind") {
            Some(Self::Binding)
        } else {
            None
        }
    }
}

/// Validation failure returned when inspecting a [`UiAssetHeader`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAssetHeaderError {
    /// Rejects `format_version == 0`, which is invalid across all engine asset envelopes.
    InvalidVersionZero,
    /// Rejects a `format_version` newer than `max_supported`.
    UnsupportedFutureVersion {
        /// Version number present in the input document.
        found: u32,
        /// Highest version understood by this runtime build.
        max_supported: u32,
    },
    /// Rejects a document whose header `asset_kind` differs from the caller's expected kind.
    KindMismatch {
        /// Kind requested by the loader.
        expected: UiAssetKind,
        /// Kind stored inside the asset header.
        found: UiAssetKind,
    },
}

impl fmt::Display for UiAssetHeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidVersionZero => {
                write!(f, "UI asset header has invalid format_version 0")
            }
            Self::UnsupportedFutureVersion {
                found,
                max_supported,
            } => write!(
                f,
                "UI asset format_version {found} exceeds maximum supported version {max_supported}"
            ),
            Self::KindMismatch { expected, found } => write!(
                f,
                "UI asset kind mismatch: expected {}, found {}",
                expected.extension(),
                found.extension()
            ),
        }
    }
}

impl std::error::Error for UiAssetHeaderError {}

/// Canonical versioned header persisted at the root of every text UI asset file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiAssetHeader {
    /// Schema revision number (`1..=CURRENT_UI_ASSET_FORMAT_VERSION`).
    pub format_version: u32,
    /// Semantic asset kind identifying the payload schema.
    #[serde(default)]
    pub asset_kind: UiAssetKind,
}

impl Default for UiAssetHeader {
    fn default() -> Self {
        Self::new(UiAssetKind::Tree)
    }
}

impl UiAssetHeader {
    /// Constructs a header stamped with [`CURRENT_UI_ASSET_FORMAT_VERSION`] and `asset_kind`.
    #[inline]
    #[must_use]
    pub const fn new(asset_kind: UiAssetKind) -> Self {
        Self {
            format_version: CURRENT_UI_ASSET_FORMAT_VERSION,
            asset_kind,
        }
    }

    /// Constructs an explicit-version header (used in migration fixtures and legacy decoders).
    #[inline]
    #[must_use]
    pub const fn with_version(format_version: u32, asset_kind: UiAssetKind) -> Self {
        Self {
            format_version,
            asset_kind,
        }
    }

    /// Validates that `format_version` lies within `1..=CURRENT_UI_ASSET_FORMAT_VERSION`.
    ///
    /// # Errors
    /// Returns [`UiAssetHeaderError::InvalidVersionZero`] when `version == 0` or
    /// [`UiAssetHeaderError::UnsupportedFutureVersion`] when `version > CURRENT_UI_ASSET_FORMAT_VERSION`.
    pub const fn validate_version(version: u32) -> Result<(), UiAssetHeaderError> {
        if version == 0 {
            return Err(UiAssetHeaderError::InvalidVersionZero);
        }
        if version > CURRENT_UI_ASSET_FORMAT_VERSION {
            return Err(UiAssetHeaderError::UnsupportedFutureVersion {
                found: version,
                max_supported: CURRENT_UI_ASSET_FORMAT_VERSION,
            });
        }
        Ok(())
    }

    /// Validates both `format_version` bounds and optional `expected_kind` match.
    ///
    /// # Errors
    /// Returns [`UiAssetHeaderError`] when version is invalid/unsupported or kind mismatches.
    pub fn validate(&self, expected_kind: Option<UiAssetKind>) -> Result<(), UiAssetHeaderError> {
        Self::validate_version(self.format_version)?;
        if let Some(expected) = expected_kind
            && self.asset_kind != expected
        {
            return Err(UiAssetHeaderError::KindMismatch {
                expected,
                found: self.asset_kind,
            });
        }
        Ok(())
    }
}
