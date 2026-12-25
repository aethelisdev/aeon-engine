// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Locale-specific asset variant override registry resolving BCP-47 locale tags with
//! exact -> language-prefix -> base-asset fallback order.

use ae_plugin_api::AssetGuid;
use serde::{Deserialize, Serialize};

/// Maps one base asset GUID to a localized replacement asset GUID for a BCP-47 locale tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocaleAssetOverride {
    /// Default / fallback asset GUID (e.g. English banner texture or font).
    pub base_asset: AssetGuid,
    /// Normalized lowercase BCP-47 locale tag (e.g. `"tr-tr"` or `"ja"`).
    pub locale: String,
    /// Replacement asset GUID loaded whenever `locale` matches.
    pub override_asset: AssetGuid,
}

/// Ordered collection of [`LocaleAssetOverride`] entries with deterministic fallback resolution.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LocaleAssetOverrideTable {
    /// Registered locale override entries.
    pub overrides: Vec<LocaleAssetOverride>,
}

impl LocaleAssetOverrideTable {
    /// Creates an empty override table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            overrides: Vec::new(),
        }
    }

    /// Inserts or replaces an override mapping `(base_asset, locale) -> override_asset`.
    ///
    /// Returns `false` if `locale` is empty or whitespace-only.
    pub fn insert(
        &mut self,
        base_asset: AssetGuid,
        locale: &str,
        override_asset: AssetGuid,
    ) -> bool {
        let normalized = normalize_locale_tag(locale);
        if normalized.is_empty() {
            return false;
        }
        if let Some(existing) = self
            .overrides
            .iter_mut()
            .find(|e| e.base_asset == base_asset && e.locale == normalized)
        {
            existing.override_asset = override_asset;
        } else {
            self.overrides.push(LocaleAssetOverride {
                base_asset,
                locale: normalized,
                override_asset,
            });
        }
        true
    }

    /// Resolves the effective asset GUID for `(base_asset, active_locale)`.
    #[must_use]
    pub fn resolve(&self, base_asset: AssetGuid, active_locale: &str) -> AssetGuid {
        let normalized = normalize_locale_tag(active_locale);
        if normalized.is_empty() {
            return base_asset;
        }
        if let Some(exact) = self
            .overrides
            .iter()
            .find(|e| e.base_asset == base_asset && e.locale == normalized)
        {
            return exact.override_asset;
        }
        if let Some((lang, _)) = normalized.split_once('-')
            && let Some(prefix) = self
                .overrides
                .iter()
                .find(|e| e.base_asset == base_asset && e.locale == lang)
        {
            return prefix.override_asset;
        }
        base_asset
    }

    /// Removes an override entry matching `(base_asset, locale)`.
    ///
    /// Returns `true` when an entry was removed, `false` if absent or `locale` is empty.
    pub fn remove(&mut self, base_asset: AssetGuid, locale: &str) -> bool {
        let normalized = normalize_locale_tag(locale);
        if normalized.is_empty() {
            return false;
        }
        let prev = self.overrides.len();
        self.overrides
            .retain(|e| !(e.base_asset == base_asset && e.locale == normalized));
        self.overrides.len() != prev
    }

    /// Returns `true` when zero overrides are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.overrides.is_empty()
    }

    /// Serializes this override table into pretty JSON.
    pub fn to_pretty_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|err| err.to_string())
    }

    /// Parses a JSON payload back into a [`LocaleAssetOverrideTable`].
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let mut parsed: Self = serde_json::from_str(raw).map_err(|err| err.to_string())?;
        for entry in &mut parsed.overrides {
            entry.locale = normalize_locale_tag(&entry.locale);
        }
        Ok(parsed)
    }
}

fn normalize_locale_tag(tag: &str) -> String {
    tag.trim().replace('_', "-").to_ascii_lowercase()
}
