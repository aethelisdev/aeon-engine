// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Re-export of the authoritative [`UiAssetMigrator`] from `ae_assets` paired with
//! `ComponentRegistry` round-trip verification in `ae_scene`.

pub use ae_assets::{UiAssetMigrationError, UiAssetMigrator};

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{
        CURRENT_UI_ASSET_FORMAT_VERSION, UiAnchor, UiAssetHeaderError, UiAssetKind, UiElement,
        engine_component_registry,
    };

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

        let serialized_v2 = serde_json::to_string_pretty(&migrated).expect("serialize v2");
        let second_pass =
            UiAssetMigrator::migrate_json_str(&serialized_v2, Some(UiAssetKind::Tree))
                .expect("v2 pass-through must succeed");
        assert_eq!(second_pass, migrated);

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
    }
}
