// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuiloc` localization String Table asset schema ([`UiLocaleAsset`]), ECS
//! [`UiLocalizedText`] binding component, and `{0}` positional parameter formatter.

use ae_plugin_api::{UiAssetHeader, UiAssetHeaderError, UiAssetKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Errors returned while validating or deserializing `.aeuiloc` localization assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiLocaleError {
    /// Asset header version or kind check failed.
    InvalidHeader(UiAssetHeaderError),
    /// Locale tag string was empty or whitespace-only.
    EmptyLocaleCode,
    /// JSON serialization or parsing error.
    SerializationError {
        /// Underlying parser/encoder message.
        detail: String,
    },
}

impl From<UiAssetHeaderError> for UiLocaleError {
    fn from(err: UiAssetHeaderError) -> Self {
        Self::InvalidHeader(err)
    }
}

impl fmt::Display for UiLocaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader(err) => write!(f, "invalid localization header: {err}"),
            Self::EmptyLocaleCode => write!(f, "localization table locale code cannot be empty"),
            Self::SerializationError { detail } => {
                write!(f, "localization JSON error: {detail}")
            }
        }
    }
}

/// Canonical versioned `.aeuiloc` String Table asset mapping translation keys to formatted text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiLocaleAsset {
    /// Versioned asset envelope (`UiAssetKind::Localization`).
    pub header: UiAssetHeader,
    /// BCP-47 locale tag (e.g. `"en-US"`, `"tr-TR"`, `"ja-JP"`).
    pub locale: String,
    /// Optional parent/fallback locale checked before global fallback (e.g. `"en-US"` for `"en-GB"`).
    #[serde(default)]
    pub fallback_locale: Option<String>,
    /// Monotonic hot-reload revision counter.
    pub revision: u64,
    /// Translation key-to-template map (`"menu.play" -> "Play"`, `"hud.score" -> "Score: {0}"`).
    pub entries: BTreeMap<String, String>,
}

impl UiLocaleAsset {
    /// Creates an empty `.aeuiloc` string table stamped with [`UiAssetHeader::new(UiAssetKind::Localization)`].
    #[must_use]
    pub fn new(locale: impl Into<String>) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::Localization),
            locale: locale.into(),
            fallback_locale: None,
            revision: 1,
            entries: BTreeMap::new(),
        }
    }

    /// Sets an explicit fallback locale chain tag.
    #[must_use]
    pub fn with_fallback_locale(mut self, fallback: impl Into<String>) -> Self {
        self.fallback_locale = Some(fallback.into());
        self
    }

    /// Inserts or updates a translation key entry.
    pub fn insert(&mut self, key: impl Into<String>, pattern: impl Into<String>) {
        self.entries.insert(key.into(), pattern.into());
    }

    /// Looks up a translation pattern by exact key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Validates asset header and non-empty locale code.
    pub fn validate(&self) -> Result<(), UiLocaleError> {
        self.header.validate(Some(UiAssetKind::Localization))?;
        if self.locale.trim().is_empty() {
            return Err(UiLocaleError::EmptyLocaleCode);
        }
        Ok(())
    }

    /// Serializes into canonical pretty-printed JSON for `.aeuiloc` storage.
    pub fn to_pretty_json(&self) -> Result<String, UiLocaleError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|err| UiLocaleError::SerializationError {
            detail: err.to_string(),
        })
    }

    /// Parses and validates a `.aeuiloc` JSON text asset.
    pub fn from_json_str(json: &str) -> Result<Self, UiLocaleError> {
        let asset: Self =
            serde_json::from_str(json).map_err(|err| UiLocaleError::SerializationError {
                detail: err.to_string(),
            })?;
        asset.validate()?;
        Ok(asset)
    }
}

/// ECS component binding a UI text entity reactively to a `.aeuiloc` String Table key and `{0}` args.
///
/// Updated automatically on locale switch or `.aeuiloc` hot reload.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiLocalizedText {
    /// Lookup key inside [`UiLocaleAsset::entries`] (e.g. `"hud.wave_banner"`).
    pub table_key: String,
    /// Positional formatting arguments substituted for `{0}`, `{1}`, ...
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional named formatting arguments for ICU patterns (`{count, plural, ...}`, `{date, date, short}`).
    #[serde(default)]
    pub named_args: BTreeMap<String, String>,
    /// Literal fallback text displayed when key exists in neither active nor fallback tables.
    #[serde(default)]
    pub fallback_text: String,
    /// Optional registered [`UiWidget`](ae_ui_widgets::UiWidget) type name when also pushing to `"label"`/`"text"`.
    #[serde(default)]
    pub target_widget_type: Option<String>,
}

impl UiLocalizedText {
    /// Creates a localized binding for `table_key`.
    #[must_use]
    pub fn new(table_key: impl Into<String>) -> Self {
        Self {
            table_key: table_key.into(),
            args: Vec::new(),
            named_args: BTreeMap::new(),
            fallback_text: String::new(),
            target_widget_type: None,
        }
    }

    /// Attaches named ICU formatting arguments (`count`, `gender`, `when`, etc.).
    #[must_use]
    pub fn with_named_args(mut self, named_args: BTreeMap<String, String>) -> Self {
        self.named_args = named_args;
        self
    }

    /// Attaches positional `{0}`, `{1}`, ... replacement arguments.
    #[must_use]
    pub fn with_args(mut self, args: Vec<String>) -> Self {
        self.args = args;
        self
    }

    /// Sets fallback text used if all locale tables lack [`Self::table_key`].
    #[must_use]
    pub fn with_fallback(mut self, fallback: impl Into<String>) -> Self {
        self.fallback_text = fallback.into();
        self
    }
}

/// Substitutes positional `{0}`, `{1}`, ... placeholders inside `pattern` using `args`.
///
/// Preserves literal `{{` / `}}` escapes and leaves out-of-range placeholders untouched without
/// panicking.
#[must_use]
pub fn format_localized_template(pattern: &str, args: &[String]) -> String {
    if args.is_empty() && !pattern.contains('{') {
        return pattern.to_string();
    }
    let mut out = String::with_capacity(pattern.len() + args.len() * 8);
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '{' {
            if chars.get(i + 1) == Some(&'{') {
                out.push('{');
                i += 2;
                continue;
            }
            if let Some(close_rel) = chars[i + 1..].iter().position(|&c| c == '}') {
                let inner: String = chars[i + 1..i + 1 + close_rel].iter().collect();
                if let Ok(idx) = inner.parse::<usize>()
                    && let Some(arg) = args.get(idx)
                {
                    out.push_str(arg);
                    i += close_rel + 2;
                    continue;
                }
            }
        } else if ch == '}' && chars.get(i + 1) == Some(&'}') {
            out.push('}');
            i += 2;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}
