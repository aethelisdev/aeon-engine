// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless disk readers and writers for versioned text UI assets (`.aeuistyle`, `.aeuitheme`,
//! `.aeuiloc`, `.aeuitemplate`) with path-traversal protection and schema validation via
//! [`ae_ui_reactive`].

use ae_plugin_api::{AssetGuid, EntityGuid, UiAssetHeader, UiAssetKind};
use ae_ui_reactive::template::UiTemplateNodeSnapshot;
use ae_ui_reactive::{
    UiBindingAsset, UiLocaleAsset, UiStyleSheetAsset, UiTemplateAsset, UiThemeAsset,
};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// Versioned `.aeuitree` UI screen or world-space hierarchy document persisted as JSON.
///
/// Reuses [`UiTemplateNodeSnapshot`] directly so screen trees and reusable templates share
/// one node serialization schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTreeAsset {
    /// Canonical asset version header (`UiAssetKind::Tree`).
    pub header: UiAssetHeader,
    /// Persistent asset identifier for cross-asset references.
    pub asset_guid: AssetGuid,
    /// Display name of this UI tree document.
    pub name: String,
    /// Persistent GUID identifying the root entry inside [`Self::nodes`].
    pub root_node_guid: EntityGuid,
    /// Ordered hierarchy node snapshots composing the UI tree.
    pub nodes: Vec<UiTemplateNodeSnapshot>,
}

impl UiTreeAsset {
    /// Creates a new version-current `.aeuitree` document.
    #[must_use]
    pub fn new(
        asset_guid: AssetGuid,
        name: impl Into<String>,
        root_node_guid: EntityGuid,
        nodes: Vec<UiTemplateNodeSnapshot>,
    ) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::Tree),
            asset_guid,
            name: name.into(),
            root_node_guid,
            nodes,
        }
    }

    /// Validates header version/kind and root node presence.
    pub fn validate(&self) -> Result<(), String> {
        self.header
            .validate(Some(UiAssetKind::Tree))
            .map_err(|err| format!("Invalid .aeuitree header: {err}"))?;
        if !self.nodes.iter().any(|n| n.guid == self.root_node_guid) {
            return Err(format!(
                "Missing root_node_guid {} in .aeuitree '{}'",
                self.root_node_guid.0, self.name
            ));
        }
        Ok(())
    }

    /// Encodes this tree document into pretty canonical JSON.
    pub fn to_pretty_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|err| err.to_string())
    }

    /// Parses and validates a `.aeuitree` JSON payload.
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let parsed: Self = serde_json::from_str(raw).map_err(|err| err.to_string())?;
        parsed.validate()?;
        Ok(parsed)
    }
}

/// Loads and validates a `.aeuitree` hierarchy asset from `path`.
pub fn load_ui_tree(path: &Path) -> Result<UiTreeAsset, String> {
    let raw = read_migrated_text_asset(path, UiAssetKind::Tree)?;
    UiTreeAsset::from_json_str(&raw)
        .map_err(|err| format!("Invalid .aeuitree '{}': {err}", path.display()))
}

/// Validates and saves a `.aeuitree` hierarchy asset to `path` in canonical JSON format.
pub fn save_ui_tree(path: &Path, asset: &UiTreeAsset) -> Result<(), String> {
    let json = asset
        .to_pretty_json()
        .map_err(|err| format!("Invalid .aeuitree '{}': {err}", path.display()))?;
    write_text_asset(path, UiAssetKind::Tree, &json)
}

fn ensure_safe_asset_path(path: &Path, expected_kind: UiAssetKind) -> Result<(), String> {
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!(
            "Refusing parent traversal in UI asset path '{}'",
            path.display()
        ));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .ok_or_else(|| format!("Missing extension on UI asset path '{}'", path.display()))?;
    if UiAssetKind::from_extension(ext) != Some(expected_kind) {
        return Err(format!(
            "Expected .{} asset extension on '{}'",
            expected_kind.extension(),
            path.display()
        ));
    }
    Ok(())
}

fn read_text_asset(path: &Path, kind: UiAssetKind) -> Result<String, String> {
    ensure_safe_asset_path(path, kind)?;
    std::fs::read_to_string(path)
        .map_err(|err| format!("Failed reading UI asset '{}': {err}", path.display()))
}

fn read_migrated_text_asset(path: &Path, kind: UiAssetKind) -> Result<String, String> {
    let raw = read_text_asset(path, kind)?;
    super::migration::UiAssetMigrator::upgrade_json_str_if_header_present(&raw, Some(kind))
        .map_err(|err| format!("Failed migrating UI asset '{}': {err}", path.display()))
}

fn write_text_asset(path: &Path, kind: UiAssetKind, content: &str) -> Result<(), String> {
    ensure_safe_asset_path(path, kind)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed creating '{}': {err}", parent.display()))?;
    }
    std::fs::write(path, content)
        .map_err(|err| format!("Failed writing UI asset '{}': {err}", path.display()))
}

/// Loads and validates a `.aeuistyle` stylesheet asset from `path`.
pub fn load_ui_style_sheet(path: &Path) -> Result<UiStyleSheetAsset, String> {
    let raw = read_migrated_text_asset(path, UiAssetKind::Style)?;
    UiStyleSheetAsset::from_json_str(&raw)
        .map_err(|err| format!("Invalid .aeuistyle '{}': {err}", path.display()))
}

/// Validates and saves a `.aeuistyle` stylesheet asset to `path` in canonical JSON format.
pub fn save_ui_style_sheet(path: &Path, asset: &UiStyleSheetAsset) -> Result<(), String> {
    let json = asset
        .to_pretty_json()
        .map_err(|err| format!("Invalid .aeuistyle '{}': {err}", path.display()))?;
    write_text_asset(path, UiAssetKind::Style, &json)
}

/// Loads and validates a `.aeuitheme` design token theme asset from `path`.
pub fn load_ui_theme(path: &Path) -> Result<UiThemeAsset, String> {
    let raw = read_migrated_text_asset(path, UiAssetKind::Theme)?;
    UiThemeAsset::from_json_str(&raw)
        .map_err(|err| format!("Invalid .aeuitheme '{}': {err}", path.display()))
}

/// Validates and saves a `.aeuitheme` design token theme asset to `path`.
pub fn save_ui_theme(path: &Path, asset: &UiThemeAsset) -> Result<(), String> {
    let json = asset
        .to_pretty_json()
        .map_err(|err| format!("Invalid .aeuitheme '{}': {err}", path.display()))?;
    write_text_asset(path, UiAssetKind::Theme, &json)
}

/// Loads and validates a `.aeuiloc` String Table localization asset from `path`.
pub fn load_ui_locale_table(path: &Path) -> Result<UiLocaleAsset, String> {
    let raw = read_migrated_text_asset(path, UiAssetKind::Localization)?;
    UiLocaleAsset::from_json_str(&raw)
        .map_err(|err| format!("Invalid .aeuiloc '{}': {err}", path.display()))
}

/// Validates and saves a `.aeuiloc` String Table localization asset to `path`.
pub fn save_ui_locale_table(path: &Path, asset: &UiLocaleAsset) -> Result<(), String> {
    let json = asset
        .to_pretty_json()
        .map_err(|err| format!("Invalid .aeuiloc '{}': {err}", path.display()))?;
    write_text_asset(path, UiAssetKind::Localization, &json)
}

/// Loads and validates a `.aeuitemplate` reusable component template from `path`.
pub fn load_ui_template(path: &Path) -> Result<UiTemplateAsset, String> {
    let raw = read_migrated_text_asset(path, UiAssetKind::Template)?;
    UiTemplateAsset::from_json_str(&raw)
        .map_err(|err| format!("Invalid .aeuitemplate '{}': {err}", path.display()))
}

/// Validates and saves a `.aeuitemplate` reusable component template to `path`.
pub fn save_ui_template(path: &Path, asset: &UiTemplateAsset) -> Result<(), String> {
    let json = asset
        .to_pretty_json()
        .map_err(|err| format!("Invalid .aeuitemplate '{}': {err}", path.display()))?;
    write_text_asset(path, UiAssetKind::Template, &json)
}

/// Loads and validates a `.aeuibind` MVVM binding table asset from `path`.
pub fn load_ui_bindings(path: &Path) -> Result<UiBindingAsset, String> {
    let raw = read_migrated_text_asset(path, UiAssetKind::Binding)?;
    UiBindingAsset::from_json_str(&raw)
        .map_err(|err| format!("Invalid .aeuibind '{}': {err}", path.display()))
}

/// Validates and saves a `.aeuibind` MVVM binding table asset to `path`.
pub fn save_ui_bindings(path: &Path, asset: &UiBindingAsset) -> Result<(), String> {
    let json = asset
        .to_pretty_json()
        .map_err(|err| format!("Invalid .aeuibind '{}': {err}", path.display()))?;
    write_text_asset(path, UiAssetKind::Binding, &json)
}

/// Recursively collects UI asset files matching `expected_kind` under `root`, sorted deterministically.
#[must_use]
pub fn discover_ui_assets(root: &Path, expected_kind: UiAssetKind) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_recursive(root, expected_kind, &mut out);
    out.sort();
    out
}

fn collect_recursive(dir: &Path, kind: UiAssetKind, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !ae_world::is_excluded_workspace_scan_dir(&path) {
                collect_recursive(&path, kind, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(UiAssetKind::from_extension)
            == Some(kind)
        {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ui_reactive::{
        UiStyleDeclValue, UiStyleProperty, UiStyleRuleDecl, UiThemeMode, UiTokenValue,
    };

    #[test]
    fn test_ui_asset_disk_roundtrip_for_style_theme_and_localization() {
        let root = std::env::temp_dir().join(format!("ae_assets_ui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let theme_path = root.join("dark.aeuitheme");
        let style_path = root.join("hud.aeuistyle");
        let loc_path = root.join("locales/tr.aeuiloc");

        let mut theme = UiThemeAsset::new("studio_dark", UiThemeMode::Dark);
        theme.insert_token("color.accent", UiTokenValue::Color([0.1, 0.7, 0.9, 1.0]));
        save_ui_theme(&theme_path, &theme).expect("save .aeuitheme");
        assert_eq!(load_ui_theme(&theme_path).expect("load .aeuitheme"), theme);

        let mut sheet = UiStyleSheetAsset::new("hud");
        sheet.add_rule(
            "Button.primary:hover",
            vec![UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::TokenRef("$color.accent".to_string()),
            }],
        );
        save_ui_style_sheet(&style_path, &sheet).expect("save .aeuistyle");
        assert_eq!(
            load_ui_style_sheet(&style_path).expect("load .aeuistyle"),
            sheet
        );

        let mut loc = UiLocaleAsset::new("tr-TR");
        loc.insert("menu.play", "Oyna");
        save_ui_locale_table(&loc_path, &loc).expect("save .aeuiloc");
        assert_eq!(load_ui_locale_table(&loc_path).expect("load .aeuiloc"), loc);
        assert_eq!(
            discover_ui_assets(&root, UiAssetKind::Localization),
            vec![loc_path]
        );

        let bind_path = root.join("hud.aeuibind");
        let bind_asset = UiBindingAsset::new();
        save_ui_bindings(&bind_path, &bind_asset).expect("save .aeuibind");
        assert_eq!(
            load_ui_bindings(&bind_path).expect("load .aeuibind"),
            bind_asset
        );
        assert!(load_ui_bindings(&theme_path).is_err());

        // Negative checks: parent traversal and wrong extension must be rejected cleanly.
        assert!(load_ui_theme(Path::new("../escape.aeuitheme")).is_err());
        assert!(load_ui_theme(&style_path).is_err());
        assert!(load_ui_locale_table(&theme_path).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
