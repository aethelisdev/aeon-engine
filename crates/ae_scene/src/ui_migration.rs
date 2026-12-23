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
    ///
    /// # Errors
    /// Returns [`UiAssetMigrationError`] on I/O, JSON, header, or v1 payload failures.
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

    /// Parses `raw_json`, validates its [`UiAssetHeader`] (optionally enforcing `expected_kind`),
    /// upgrades `v1` payloads (`UiElementV1` -> `UiElement` v2) and stamps `format_version = 2`.
    ///
    /// # Errors
    /// Returns [`UiAssetMigrationError`] on malformed JSON, missing headers, version `0` / `> 2`,
    /// kind mismatches, or invalid v1 element data.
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
    ///
    /// # Errors
    /// Returns [`UiAssetMigrationError`] on invalid headers, versions, or v1 payloads.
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
    if let Some(entities) = root.get_mut("entities").and_then(Value::as_array_mut) {
        for entity in entities {
            upgrade_entity_value_v1_to_v2(entity)?;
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
    use ae_plugin_api::{UiAnchor, UiAssetHeaderError, engine_component_registry};

    #[test]
    fn test_ui_asset_migrator_v1_to_v2_roundtrip_and_idempotence() {
        let v1_json = r#"{
            "header": { "format_version": 1, "asset_kind": "Tree" },
            "entities": [
                {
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
                }
            ]
        }"#;

        let migrated = UiAssetMigrator::migrate_json_str(v1_json, Some(UiAssetKind::Tree))
            .expect("v1 UI tree must migrate to v2");
        assert_eq!(
            migrated["header"]["format_version"],
            CURRENT_UI_ASSET_FORMAT_VERSION
        );

        let elem: UiElement =
            serde_json::from_value(migrated["entities"][0]["components"]["UiElement"].clone())
                .expect("migrated UiElement must deserialize cleanly");
        assert_eq!(elem.anchor_preset_exact(), Some(UiAnchor::TopRight));
        assert_eq!(elem.anchored_position, [-24.0, 16.0]);
        assert_eq!(elem.size_delta, [180.0, 40.0]);
        assert_eq!(elem.pivot, [1.0, 0.0]);
        assert_eq!(elem.z_index, 5);
        assert_eq!(elem.alpha, 0.9);
        assert!(elem.visible);
        assert!(elem.raycast_target);

        // Re-migrating an already v2 serialized JSON asset preserves exact equality (round-trip).
        let serialized_v2 = serde_json::to_string_pretty(&migrated).expect("serialize v2");
        let second_pass =
            UiAssetMigrator::migrate_json_str(&serialized_v2, Some(UiAssetKind::Tree))
                .expect("v2 pass-through must succeed");
        assert_eq!(second_pass, migrated);

        // ComponentRegistry binary serialization round-trip of migrated v2 component.
        let handler = engine_component_registry()
            .get_by_name("UiElement")
            .expect("UiElement handler");
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((elem,));
        let bin = handler.capture(&world, ent).expect("capture v2 UiElement");
        let mut dst = ae_ecs::World::new();
        let dst_ent = dst.spawn(());
        handler
            .apply(&mut dst, dst_ent, &bin)
            .expect("apply v2 UiElement");
        assert_eq!(dst.get_copied::<UiElement>(dst_ent).expect("get"), elem);
    }

    #[test]
    fn test_ui_asset_migrator_rejects_corrupt_and_unsupported_versions() {
        let zero_ver = r#"{"header":{"format_version":0,"asset_kind":"Tree"}}"#;
        assert_eq!(
            UiAssetMigrator::migrate_json_str(zero_ver, None),
            Err(UiAssetMigrationError::Header(
                UiAssetHeaderError::InvalidVersionZero
            ))
        );

        let future_ver = r#"{"header":{"format_version":42,"asset_kind":"Template"}}"#;
        assert_eq!(
            UiAssetMigrator::migrate_json_str(future_ver, None),
            Err(UiAssetMigrationError::Header(
                UiAssetHeaderError::UnsupportedFutureVersion {
                    found: 42,
                    max_supported: CURRENT_UI_ASSET_FORMAT_VERSION,
                }
            ))
        );

        let wrong_kind = r#"{"header":{"format_version":2,"asset_kind":"Style"}}"#;
        assert_eq!(
            UiAssetMigrator::migrate_json_str(wrong_kind, Some(UiAssetKind::Flow)),
            Err(UiAssetMigrationError::Header(
                UiAssetHeaderError::KindMismatch {
                    expected: UiAssetKind::Flow,
                    found: UiAssetKind::Style,
                }
            ))
        );

        let missing_header = r#"{"entities":[]}"#;
        assert!(matches!(
            UiAssetMigrator::migrate_json_str(missing_header, None),
            Err(UiAssetMigrationError::MissingHeader(_))
        ));

        assert!(matches!(
            UiAssetMigrator::migrate_json_str("not valid json", None),
            Err(UiAssetMigrationError::InvalidJson(_))
        ));
    }
}
