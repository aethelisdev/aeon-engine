// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Schema-versioned UI asset upgrade pipeline (`UiAssetMigrator`) upgrading v1 JSON UI trees
//! and templates cleanly to [`CURRENT_UI_ASSET_FORMAT_VERSION`], rejecting corrupted headers.

use ae_plugin_api::{
    CURRENT_UI_ASSET_FORMAT_VERSION, UiAssetHeader, UiAssetHeaderError, UiAssetKind, UiElement,
    UiElementV1,
};
use serde_json::{Map, Value};
use std::fmt;

/// Error returned when parsing, validating, or upgrading a versioned UI asset JSON document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAssetMigrationError {
    /// Input document was not valid JSON or lacked a root JSON object.
    InvalidJson(String),
    /// Root JSON object lacked a valid `header` object or `format_version` field.
    MissingHeader(String),
    /// Header validation failed (`format_version == 0`, future version, or kind mismatch).
    Header(UiAssetHeaderError),
    /// A v1 `UiElement` block failed deserialization during `v1 -> v2` migration.
    MalformedV1Element(String),
}

impl fmt::Display for UiAssetMigrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(msg) => write!(f, "Invalid UI asset JSON: {msg}"),
            Self::MissingHeader(msg) => write!(f, "Missing or invalid UI asset header: {msg}"),
            Self::Header(err) => err.fmt(f),
            Self::MalformedV1Element(msg) => write!(f, "Malformed v1 UiElement payload: {msg}"),
        }
    }
}

impl std::error::Error for UiAssetMigrationError {}

impl From<UiAssetHeaderError> for UiAssetMigrationError {
    fn from(err: UiAssetHeaderError) -> Self {
        Self::Header(err)
    }
}

/// Validates [`UiAssetHeader`] envelopes and upgrades canonical v1 JSON UI assets in place to v2.
pub struct UiAssetMigrator;

impl UiAssetMigrator {
    /// Reads a JSON UI asset from `path`, validates its [`UiAssetHeader`] when present, and
    /// upgrades v1 payloads in place on disk to [`CURRENT_UI_ASSET_FORMAT_VERSION`].
    pub fn validate_and_upgrade_file_if_header_present(
        path: &std::path::Path,
        expected_kind: Option<UiAssetKind>,
    ) -> Result<bool, UiAssetMigrationError> {
        let raw = std::fs::read_to_string(path)
            .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))?;
        let val: Value = serde_json::from_str(&raw)
            .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))?;
        if val.get("header").is_none() {
            return Ok(false);
        }
        let was_v1 = val
            .get("header")
            .and_then(|h| h.get("format_version"))
            .and_then(Value::as_u64)
            == Some(1);
        let migrated = Self::migrate_json_str(&raw, expected_kind)?;
        if was_v1 {
            let text = serde_json::to_string_pretty(&migrated)
                .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))?;
            std::fs::write(path, text)
                .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))?;
        }
        Ok(was_v1)
    }

    /// Validates and upgrades `raw_json` in memory when a `"header"` object is present,
    /// passing headerless legacy documents through unchanged as raw JSON strings.
    pub fn upgrade_json_str_if_header_present(
        raw_json: &str,
        expected_kind: Option<UiAssetKind>,
    ) -> Result<String, UiAssetMigrationError> {
        let mut doc: Value = serde_json::from_str(raw_json)
            .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))?;
        let has_header = doc
            .as_object()
            .is_some_and(|obj| obj.contains_key("header"));
        if !has_header {
            return Ok(raw_json.to_owned());
        }
        Self::migrate_value(&mut doc, expected_kind)?;
        serde_json::to_string(&doc)
            .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))
    }

    /// Parses `raw_json`, validates its [`UiAssetHeader`] (optionally enforcing `expected_kind`),
    /// upgrades `v1` payloads (`UiElementV1` -> `UiElement` v2) and stamps `format_version = 2`.
    pub fn migrate_json_str(
        raw_json: &str,
        expected_kind: Option<UiAssetKind>,
    ) -> Result<Value, UiAssetMigrationError> {
        let mut doc: Value = serde_json::from_str(raw_json)
            .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))?;
        Self::migrate_value(&mut doc, expected_kind)?;
        Ok(doc)
    }

    /// Validates and migrates a parsed mutable JSON [`Value`] document in place.
    pub fn migrate_value(
        doc: &mut Value,
        expected_kind: Option<UiAssetKind>,
    ) -> Result<UiAssetHeader, UiAssetMigrationError> {
        let root = doc.as_object_mut().ok_or_else(|| {
            UiAssetMigrationError::InvalidJson("root value must be a JSON object".to_string())
        })?;
        let header_val = root.get("header").ok_or_else(|| {
            UiAssetMigrationError::MissingHeader("missing `header` object".to_string())
        })?;
        let mut header: UiAssetHeader = serde_json::from_value(header_val.clone())
            .map_err(|err| UiAssetMigrationError::MissingHeader(err.to_string()))?;
        header.validate(expected_kind)?;

        if header.format_version == 1 {
            upgrade_root_object_v1_to_v2(root)?;
            header.format_version = CURRENT_UI_ASSET_FORMAT_VERSION;
            root.insert(
                "header".to_string(),
                serde_json::to_value(header)
                    .map_err(|err| UiAssetMigrationError::InvalidJson(err.to_string()))?,
            );
        }

        Ok(header)
    }
}

fn upgrade_root_object_v1_to_v2(
    root: &mut Map<String, Value>,
) -> Result<(), UiAssetMigrationError> {
    for array_key in ["entities", "nodes"] {
        if let Some(items) = root.get_mut(array_key).and_then(Value::as_array_mut) {
            for item in items {
                upgrade_entity_value_v1_to_v2(item)?;
            }
        }
    }
    upgrade_inline_ui_element_key(root, "ui_element")?;
    upgrade_inline_ui_element_key(root, "UiElement")?;
    Ok(())
}

fn upgrade_entity_value_v1_to_v2(entity: &mut Value) -> Result<(), UiAssetMigrationError> {
    let Some(obj) = entity.as_object_mut() else {
        return Ok(());
    };
    upgrade_inline_ui_element_key(obj, "ui_element")?;
    upgrade_inline_ui_element_key(obj, "UiElement")?;
    if let Some(comps) = obj.get_mut("components").and_then(Value::as_object_mut) {
        upgrade_inline_ui_element_key(comps, "UiElement")?;
    }
    Ok(())
}

fn upgrade_inline_ui_element_key(
    map: &mut Map<String, Value>,
    key: &str,
) -> Result<(), UiAssetMigrationError> {
    let Some(raw_elem) = map.get(key) else {
        return Ok(());
    };
    let v1: UiElementV1 = serde_json::from_value(raw_elem.clone())
        .map_err(|err| UiAssetMigrationError::MalformedV1Element(err.to_string()))?;
    let v2 = UiElement::from(v1);
    let encoded = serde_json::to_value(v2)
        .map_err(|err| UiAssetMigrationError::MalformedV1Element(err.to_string()))?;
    map.insert(key.to_string(), encoded);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{UiAnchor, UiAssetHeaderError};

    #[test]
    fn migrates_v1_tree_header_and_rejects_invalid_headers() {
        let v1_json = r#"{
            "header": { "format_version": 1, "asset_kind": "Tree" },
            "entities": [{
                "name": "Badge",
                "components": {
                    "UiElement": {
                        "anchor": "TopRight",
                        "offset": [-24.0, 16.0],
                        "size": [180.0, 40.0],
                        "pivot": [1.0, 0.0],
                        "z_index": 5,
                        "alpha": 0.9,
                        "visible": true
                    }
                }
            }]
        }"#;
        let upgraded =
            UiAssetMigrator::upgrade_json_str_if_header_present(v1_json, Some(UiAssetKind::Tree))
                .expect("v1 upgrades cleanly");
        let parsed: Value = serde_json::from_str(&upgraded).expect("valid json");
        assert_eq!(
            parsed["header"]["format_version"],
            CURRENT_UI_ASSET_FORMAT_VERSION
        );
        let elem: UiElement =
            serde_json::from_value(parsed["entities"][0]["components"]["UiElement"].clone())
                .expect("v2 element");
        assert_eq!(elem.anchor_preset_exact(), Some(UiAnchor::TopRight));
        assert_eq!(
            UiAssetMigrator::migrate_json_str(
                r#"{"header":{"format_version":0,"asset_kind":"Tree"}}"#,
                None
            ),
            Err(UiAssetMigrationError::Header(
                UiAssetHeaderError::InvalidVersionZero
            ))
        );
    }
}
