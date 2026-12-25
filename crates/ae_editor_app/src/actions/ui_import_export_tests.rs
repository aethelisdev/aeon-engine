// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for UI asset import/export and sidecar generation helpers.

use super::ui_import_export::{
    export_locale_exchange, import_locale_exchange, locale_format_ext, scan_ui_asset_summary_under,
    spawn_ui_tree_into_world,
};
use ae_assets::{LocaleExchangeFormat, UiTreeAsset};
use ae_ecs::World;
use ae_plugin_api::{EntityGuid, Parent, UiElement, UiMask};
#[cfg(test)]
mod tests {
    use super::*;
    use ae_uidesign::UiDesignerState;

    #[test]
    fn test_locale_exchange_csv_po_xliff_round_trip() {
        let dir = std::env::temp_dir().join("aeon_uidesign_loc_exchange_test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut src = UiDesignerState::default();
        src.theme_loc_editor.set_locale_entry("menu.play", "Play");
        src.theme_loc_editor.set_locale_entry("menu.quit", "Quit");

        for fmt in [
            LocaleExchangeFormat::Csv,
            LocaleExchangeFormat::Po,
            LocaleExchangeFormat::Xliff,
        ] {
            let path = dir.join(format!("strings.{}", locale_format_ext(fmt)));
            assert!(export_locale_exchange(&src, fmt, &path).is_ok());
            let mut dst = UiDesignerState::default();
            let count = import_locale_exchange(&mut dst, fmt, &path).expect("import ok");
            assert_eq!(count, 2);
            assert_eq!(
                dst.theme_loc_editor.resolve_locale_pattern("menu.play", ""),
                "Play"
            );
        }

        // Negative case: missing file fails gracefully without clearing existing entries.
        let mut keep = src.clone();
        assert!(
            import_locale_exchange(
                &mut keep,
                LocaleExchangeFormat::Csv,
                &dir.join("missing.csv")
            )
            .is_err()
        );
        assert_eq!(keep.theme_loc_editor.locale.entries.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_scan_ui_asset_summary_under_detects_docs_and_orphans() {
        let dir = std::env::temp_dir().join("aeon_uidesign_usage_scan_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("main.aeuitree"), "{\"ref\":\"btn.aeuitemplate\"}")
            .expect("write tree");
        std::fs::write(dir.join("btn.aeuitemplate"), "{}").expect("write tpl");

        let summary = scan_ui_asset_summary_under(&dir);
        assert_eq!(summary.doc_count, 2);
        assert!(summary.orphan_count <= 2);
        assert_eq!(summary.edges.len(), summary.edge_count);
        assert_eq!(summary.orphans.len(), summary.orphan_count);

        // Negative case: nonexistent folder yields empty summary safely.
        let empty = scan_ui_asset_summary_under(&dir.join("does_not_exist"));
        assert_eq!(empty.doc_count, 0);
        assert!(empty.edges.is_empty());
        assert!(empty.orphans.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_spawn_ui_tree_into_world_preserves_hierarchy_and_props() {
        use ae_plugin_api::{
            AssetGuid, UiLayoutGroup, UiLayoutType, UiMaskShape, UiPadding, UiText,
        };
        use ae_ui::core::reflection::UiPropertyValue;
        use ae_ui::reactive::template::UiTemplateNodeSnapshot;

        let root_guid = EntityGuid(0x101);
        let child_guid = EntityGuid(0x102);
        let mut root_node = UiTemplateNodeSnapshot::new(root_guid, None, "RootPanel");
        root_node.set_component_prop(
            "UiElement",
            "size_delta",
            UiPropertyValue::Vec2([400.0, 240.0]),
        );
        root_node.set_component_prop(
            "UiElement",
            "anchored_position",
            UiPropertyValue::Vec2([16.0, 24.0]),
        );
        root_node.set_component_prop(
            "UiLayoutGroup",
            "layout_type",
            UiPropertyValue::Enum {
                index: 0,
                name: "Horizontal".to_owned(),
            },
        );
        root_node.set_component_prop("UiPadding", "left", UiPropertyValue::Float(10.0));
        root_node.set_component_prop(
            "UiMask",
            "shape",
            UiPropertyValue::Enum {
                index: 1,
                name: "RoundedRect".to_owned(),
            },
        );
        let mut child_node = UiTemplateNodeSnapshot::new(child_guid, Some(root_guid), "Title");
        child_node.set_component_prop(
            "UiText",
            "text",
            UiPropertyValue::Text("Imported".to_owned()),
        );
        let tree = UiTreeAsset::new(
            AssetGuid(0x909),
            "hud",
            root_guid,
            vec![root_node, child_node],
        );

        let mut world = World::new();
        let spawned = spawn_ui_tree_into_world(&mut world, &tree);
        assert_eq!(spawned.len(), 2);
        let root_ent = spawned[0];
        let child_ent = spawned[1];
        // Imported root without UiCanvas is attached under a single UiCanvas root so Play renders it.
        let canvases: Vec<_> = world
            .query::<(ae_ecs::Entity, &ae_plugin_api::UiCanvas)>()
            .iter()
            .map(|(e, _)| e)
            .collect();
        assert_eq!(canvases.len(), 1);
        assert_eq!(
            world
                .get_copied::<ae_plugin_api::Parent>(root_ent)
                .expect("root attached to UiCanvas")
                .0,
            canvases[0]
        );
        assert_eq!(
            world
                .get_copied::<ae_plugin_api::Parent>(child_ent)
                .expect("child stays parented to root")
                .0,
            root_ent
        );
        assert!(ae_ui::world_has_ui_canvas(&world));
        let root_el = world.get_copied::<UiElement>(root_ent).expect("UiElement");
        assert_eq!(root_el.size_delta, [400.0, 240.0]);
        assert_eq!(root_el.anchored_position, [16.0, 24.0]);
        assert_eq!(
            world
                .get_copied::<UiLayoutGroup>(root_ent)
                .expect("UiLayoutGroup")
                .layout_type,
            UiLayoutType::Horizontal
        );
        assert!(
            (world
                .get_copied::<UiPadding>(root_ent)
                .expect("UiPadding")
                .left
                - 10.0)
                .abs()
                < 1e-5
        );
        assert_eq!(
            world.get_copied::<UiMask>(root_ent).expect("UiMask").shape,
            UiMaskShape::RoundedRect
        );
        assert_eq!(
            world.get_copied::<Parent>(child_ent).expect("Parent").0,
            root_ent
        );
        assert_eq!(
            world.get_cloned::<UiText>(child_ent).expect("UiText").text,
            "Imported"
        );
    }
}
