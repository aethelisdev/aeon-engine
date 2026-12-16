// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuitheme` design token assets ([`UiThemeAsset`], [`UiTokenValue`]) supporting
//! Dark, Light, HighContrast, and custom brand palettes with hot-reloadable token lookup.

use ae_plugin_api::{UiAssetHeader, UiAssetHeaderError, UiAssetKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Semantic palette mode represented by a [`UiThemeAsset`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub enum UiThemeMode {
    /// Default dark studio/game palette.
    #[default]
    Dark,
    /// High-legibility daylight palette.
    Light,
    /// Accessibility high-contrast WCAG palette.
    HighContrast,
    /// User-authored named brand theme variant.
    Brand(String),
}

/// Typed design token stored inside a [`UiThemeAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiTokenValue {
    /// Linear RGBA color `[r, g, b, a]`.
    Color([f32; 4]),
    /// Finite scalar pixel size, width, radius, or opacity.
    Float(f32),
    /// Font identifier or named text token.
    Text(String),
    /// Boolean flag token.
    Bool(bool),
}

impl UiTokenValue {
    /// Returns `true` when floating-point values inside `self` are strictly finite.
    #[must_use]
    pub fn is_finite_valid(&self) -> bool {
        match self {
            Self::Color(c) => c.iter().all(|v| v.is_finite()),
            Self::Float(v) => v.is_finite(),
            Self::Text(_) | Self::Bool(_) => true,
        }
    }
}

/// Validation errors emitted while parsing or validating `.aeuitheme` or `.aeuistyle` assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiThemeError {
    /// Header format version or kind check failed.
    InvalidHeader(UiAssetHeaderError),
    /// Selector inside a `.aeuistyle` rule failed syntax validation.
    InvalidSelector {
        /// Rule index inside `rules`.
        rule_index: usize,
        /// Human-readable parse error.
        detail: String,
    },
    /// Non-finite (`NaN` / `inf`) float token or literal detected.
    NonFiniteToken {
        /// Offending token or property key.
        key: String,
    },
    /// JSON serialization/deserialization failed.
    SerializationError {
        /// Underlying parser message.
        detail: String,
    },
}

impl From<UiAssetHeaderError> for UiThemeError {
    fn from(err: UiAssetHeaderError) -> Self {
        Self::InvalidHeader(err)
    }
}

impl fmt::Display for UiThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader(err) => write!(f, "invalid theme/style header: {err}"),
            Self::InvalidSelector { rule_index, detail } => {
                write!(f, "invalid selector on rule #{rule_index}: {detail}")
            }
            Self::NonFiniteToken { key } => write!(f, "non-finite value in token '{key}'"),
            Self::SerializationError { detail } => write!(f, "theme/style JSON error: {detail}"),
        }
    }
}

/// Canonical versioned `.aeuitheme` asset holding named design tokens and semantic mode metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiThemeAsset {
    /// Versioned asset envelope (`UiAssetKind::Theme`).
    pub header: UiAssetHeader,
    /// Stable identifier (e.g. `"dark_default"`, `"brand_neon"`).
    pub theme_id: String,
    /// Palette mode classification.
    pub mode: UiThemeMode,
    /// Monotonic revision counter bumped on theme hot-reloads.
    pub revision: u64,
    /// Named design token map (`"color.surface"`, `"color.accent"`, `"radius.sm"`, etc.).
    pub tokens: BTreeMap<String, UiTokenValue>,
}

impl Default for UiThemeAsset {
    fn default() -> Self {
        Self::dark_default()
    }
}

impl UiThemeAsset {
    /// Creates an empty named theme stamped with [`UiAssetHeader::new(UiAssetKind::Theme)`].
    #[must_use]
    pub fn new(theme_id: impl Into<String>, mode: UiThemeMode) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::Theme),
            theme_id: theme_id.into(),
            mode,
            revision: 1,
            tokens: BTreeMap::new(),
        }
    }

    /// Returns a built-in Dark baseline theme asset (`"dark"`).
    #[must_use]
    pub fn dark_default() -> Self {
        let mut t = Self::new("dark", UiThemeMode::Dark);
        t.insert_token(
            "color.surface",
            UiTokenValue::Color([0.11, 0.13, 0.17, 0.95]),
        );
        t.insert_token("color.text", UiTokenValue::Color([0.93, 0.95, 0.98, 1.0]));
        t.insert_token("color.accent", UiTokenValue::Color([0.22, 0.54, 0.98, 1.0]));
        t.insert_token("color.border", UiTokenValue::Color([0.26, 0.31, 0.39, 1.0]));
        t.insert_token("radius.md", UiTokenValue::Float(6.0));
        t.insert_token("border.thin", UiTokenValue::Float(1.0));
        t.insert_token("font.body", UiTokenValue::Float(14.0));
        t
    }

    /// Returns a built-in Light baseline theme asset (`"light"`).
    #[must_use]
    pub fn light_default() -> Self {
        let mut t = Self::new("light", UiThemeMode::Light);
        t.insert_token(
            "color.surface",
            UiTokenValue::Color([0.95, 0.96, 0.98, 0.98]),
        );
        t.insert_token("color.text", UiTokenValue::Color([0.10, 0.12, 0.16, 1.0]));
        t.insert_token("color.accent", UiTokenValue::Color([0.14, 0.44, 0.90, 1.0]));
        t.insert_token("color.border", UiTokenValue::Color([0.74, 0.78, 0.84, 1.0]));
        t.insert_token("radius.md", UiTokenValue::Float(6.0));
        t.insert_token("border.thin", UiTokenValue::Float(1.0));
        t.insert_token("font.body", UiTokenValue::Float(14.0));
        t
    }

    /// Returns a built-in High-Contrast accessibility theme asset (`"high_contrast"`).
    #[must_use]
    pub fn high_contrast_default() -> Self {
        let mut t = Self::new("high_contrast", UiThemeMode::HighContrast);
        t.insert_token("color.surface", UiTokenValue::Color([0.0, 0.0, 0.0, 1.0]));
        t.insert_token("color.text", UiTokenValue::Color([1.0, 1.0, 1.0, 1.0]));
        t.insert_token("color.accent", UiTokenValue::Color([1.0, 0.90, 0.0, 1.0]));
        t.insert_token("color.border", UiTokenValue::Color([1.0, 1.0, 1.0, 1.0]));
        t.insert_token("radius.md", UiTokenValue::Float(2.0));
        t.insert_token("border.thin", UiTokenValue::Float(2.0));
        t.insert_token("font.body", UiTokenValue::Float(16.0));
        t
    }

    /// Inserts or replaces a design token key.
    pub fn insert_token(&mut self, key: impl Into<String>, value: UiTokenValue) {
        self.tokens.insert(key.into(), value);
    }

    /// Looks up token `key`, normalizing optional leading `$` prefix (`"$color.accent"`).
    #[must_use]
    pub fn get_token(&self, key: &str) -> Option<&UiTokenValue> {
        let normalized = key.strip_prefix('$').unwrap_or(key);
        self.tokens.get(normalized)
    }

    /// Validates asset header and guarantees every numeric token is strictly finite.
    pub fn validate(&self) -> Result<(), UiThemeError> {
        self.header.validate(Some(UiAssetKind::Theme))?;
        for (key, value) in &self.tokens {
            if !value.is_finite_valid() {
                return Err(UiThemeError::NonFiniteToken { key: key.clone() });
            }
        }
        Ok(())
    }

    /// Serializes this theme into canonical pretty JSON for `.aeuitheme` persistence.
    pub fn to_pretty_json(&self) -> Result<String, UiThemeError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|err| UiThemeError::SerializationError {
            detail: err.to_string(),
        })
    }

    /// Parses and validates a `.aeuitheme` JSON document.
    pub fn from_json_str(json: &str) -> Result<Self, UiThemeError> {
        let asset: Self =
            serde_json::from_str(json).map_err(|err| UiThemeError::SerializationError {
                detail: err.to_string(),
            })?;
        asset.validate()?;
        Ok(asset)
    }
}
