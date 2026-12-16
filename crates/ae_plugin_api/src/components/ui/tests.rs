// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for universal UI component schemas, RectTransform geometry, hit-test padding,
//! and versioned UI asset header validation.

use super::*;

#[test]
fn test_ui_element_v1_migrates_preserving_screen_rect_exactly() {
    let v1 = UiElementV1 {
        anchor: UiAnchor::CenterRight,
        offset: [-32.0, 18.0],
        size: [140.0, 44.0],
        pivot: [0.5, 0.5],
        z_index: 7,
        alpha: 0.75,
        visible: false,
    };

    let migrated = UiElement::from(v1);
    assert_eq!(migrated.anchor_preset_exact(), Some(UiAnchor::CenterRight));
    assert_eq!(migrated.anchored_position, [-32.0, 18.0]);
    assert_eq!(migrated.size_delta, [140.0, 44.0]);
    assert_eq!(migrated.z_index, 7);
    assert_eq!(migrated.alpha, 0.75);
    assert!(!migrated.visible);
    assert!(migrated.raycast_target);
    assert_eq!(migrated.hit_test_padding, [0.0; 4]);
    assert!(!migrated.ignore_layout);

    // Rect geometry in a 1920x1080 container matches golden coordinates:
    // center_x = 1920 - 32 = 1888; center_y = 540 + 18 = 558; half = (70, 22)
    let rect = migrated.compute_rect(1920.0, 1080.0);
    assert_eq!(rect, UiRect::new(1818.0, 536.0, 1958.0, 580.0));
}

#[test]
fn test_ui_element_stretched_and_hit_test_padding_negative_safety() {
    let elem = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [10.0, 20.0], [30.0, 40.0]);
    let parent = UiRect::new(0.0, 0.0, 1000.0, 500.0);
    let rect = elem.compute_rect_in_parent(parent);
    assert_eq!(rect, UiRect::new(10.0, 20.0, 970.0, 460.0));

    let mut padded = elem;
    padded.hit_test_padding = [12.0, 8.0, 12.0, 8.0];
    assert_eq!(
        padded.hit_test_rect(parent),
        UiRect::new(-2.0, 12.0, 982.0, 468.0)
    );

    // Negative boundary: extreme negative padding or NaN inputs must never collapse max < min or NaN.
    let mut bad = UiElement::from_anchor(UiAnchor::TopLeft, [f32::NAN, 0.0], [20.0, 20.0]);
    bad.hit_test_padding = [-500.0, -500.0, f32::NAN, -500.0];
    let hit = bad.hit_test_rect(UiRect::new(0.0, 0.0, f32::NAN, 100.0));
    assert!(hit.min_x.is_finite() && hit.max_x >= hit.min_x);
    assert!(hit.min_y.is_finite() && hit.max_y >= hit.min_y);
}

#[test]
fn test_ui_asset_header_validation_and_negative_versions() {
    let valid = UiAssetHeader::new(UiAssetKind::Template);
    assert_eq!(valid.format_version, CURRENT_UI_ASSET_FORMAT_VERSION);
    assert!(valid.validate(Some(UiAssetKind::Template)).is_ok());
    assert_eq!(
        valid.validate(Some(UiAssetKind::Tree)),
        Err(UiAssetHeaderError::KindMismatch {
            expected: UiAssetKind::Tree,
            found: UiAssetKind::Template,
        })
    );

    let zero = UiAssetHeader::with_version(0, UiAssetKind::Tree);
    assert_eq!(
        zero.validate(None),
        Err(UiAssetHeaderError::InvalidVersionZero)
    );

    let future = UiAssetHeader::with_version(999, UiAssetKind::Style);
    assert_eq!(
        future.validate(None),
        Err(UiAssetHeaderError::UnsupportedFutureVersion {
            found: 999,
            max_supported: CURRENT_UI_ASSET_FORMAT_VERSION,
        })
    );
}

#[test]
fn test_ui_prefab_instance_link_override_and_slot_crud() {
    use crate::identity::{AssetGuid, EntityGuid};
    let template_id = AssetGuid(10);
    let node_id = EntityGuid(20);
    let slot_child = EntityGuid(30);

    let mut link = UiPrefabInstanceLink::new(template_id);
    link.set_variant_axis("Size", "Large");
    link.set_exposed_override(UiExposedPropOverride {
        prop_name: "title".to_string(),
        kind: UiExposedPropKind::Text,
        json_value: "\"Play\"".to_string(),
    });
    assert!(link.has_exposed_override("title"));
    assert!(link.clear_exposed_override("title"));
    assert!(!link.has_exposed_override("title"));

    link.set_property_override(UiPropertyOverride {
        target_node_guid: node_id,
        component_name: "UiButton".to_string(),
        field_path: "text".to_string(),
        json_value: "\"Start\"".to_string(),
    });
    assert!(link.has_property_override(node_id, "UiButton", "text"));
    assert!(link.clear_property_override(node_id, "UiButton", "text"));
    assert!(!link.has_property_override(node_id, "UiButton", "text"));

    link.bind_slot("icon", slot_child);
    assert_eq!(link.slot_bindings, vec![("icon".to_string(), slot_child)]);
    assert!(link.unbind_slot("icon"));
    assert!(link.slot_bindings.is_empty());
}

#[test]
fn test_atomic_spinbox_and_radio_toggle_schemas_enforce_bounds_and_serde() {
    let mut spin = UiSpinBox::new(10.0, 20.0, 12.0, 2.5);
    spin.decimal_places = 1;
    spin.prefix = "$".to_string();
    spin.suffix = " USD".to_string();
    assert_eq!(spin.formatted_value(), "$12.0 USD");
    assert!(spin.step_by(2));
    assert!((spin.value - 17.0).abs() < 1e-4);
    // Rejects NaN and clamps upper bound safely
    assert!(!spin.set_value_clamped(f32::NAN));
    assert!(spin.set_value_clamped(999.0));
    assert!((spin.value - 20.0).abs() < 1e-4);

    // Inverted bounds + negative step normalize deterministically
    let mut wrapped = UiSpinBox::new(5.0, 1.0, 1.0, -2.0);
    wrapped.wrap = true;
    assert!((wrapped.min - 1.0).abs() < 1e-4);
    assert!((wrapped.max - 5.0).abs() < 1e-4);
    assert!(wrapped.step_by(-1));

    let group = UiToggleGroup::radio("Difficulty");
    assert!(!group.allow_switch_off);
    assert!(!group.multi_select);
    let opt = UiRadioOption::new("Hard", "hard")
        .with_group(crate::EntityGuid(99))
        .selected(true);
    let encoded = serde_json::to_string(&opt).expect("serialize option");
    let decoded: UiRadioOption = serde_json::from_str(&encoded).expect("deserialize option");
    assert_eq!(decoded, opt);
}

#[test]
fn test_color_picker_hsv_rgb_hex_roundtrip_and_invalid_hex_rejection() {
    let mut picker = UiColorPicker::new("Tint", [1.0, 0.5, 0.0, 0.8]);
    let hsva = picker.to_hsva();
    assert!((hsva[0] - 30.0).abs() < 1e-2);
    assert!((hsva[1] - 1.0).abs() < 1e-4);
    assert!((hsva[2] - 1.0).abs() < 1e-4);
    assert!((hsva[3] - 0.8).abs() < 1e-4);

    assert_eq!(picker.to_hex(), "#FF8000CC");
    picker.show_alpha = false;
    assert_eq!(picker.to_hex(), "#FF8000");

    assert!(picker.set_from_hex("#3366CCFF").expect("valid hex"));
    assert!((picker.rgba[0] - (51.0 / 255.0)).abs() < 1e-4);
    assert!(picker.set_hsva([240.0, 1.0, 0.5, 1.0]));
    assert!((picker.rgba[2] - 0.5).abs() < 1e-4);

    assert!(matches!(
        picker.set_from_hex("#ZZZZZZ"),
        Err(UiColorParseError::InvalidHexDigit)
    ));
    assert!(matches!(
        picker.set_from_hex("#12345"),
        Err(UiColorParseError::InvalidLength(5))
    ));
    assert!(!picker.set_rgba_clamped([f32::NAN, 0.0, 0.0, 1.0]));
}

#[test]
fn test_composite_menu_and_container_schemas_math_and_guards() {
    let mut radial = UiRadialMenu::default();
    assert_eq!(radial.select_from_delta([5.0, 5.0]), None); // Inside 24px deadzone
    assert_eq!(radial.select_from_delta([0.0, -50.0]), Some(0)); // North (12-o'clock)
    assert_eq!(radial.select_from_delta([50.0, 0.0]), Some(1)); // East (3-o'clock)
    assert_eq!(radial.select_from_delta([f32::NAN, 10.0]), None);

    let mut tip = UiTooltip::new("Save file");
    tip.delay_sec = 0.5;
    assert!(!tip.step_hover(true, 0.25));
    assert!(!tip.is_visible);
    assert!(tip.step_hover(true, 0.25));
    assert!(tip.is_visible);
    assert!(tip.step_hover(false, 0.016));
    assert!(!tip.is_visible);

    let mut scroll = UiScrollView::new([200.0, 100.0], [200.0, 500.0]);
    assert_eq!(scroll.max_scroll_offset(), [0.0, 400.0]);
    assert!(scroll.scroll_by([50.0, 120.0]));
    assert_eq!(scroll.scroll_offset, [0.0, 120.0]); // X clamped to max 0
    scroll.velocity = [0.0, 100.0];
    assert!(scroll.step_inertia(0.1));
    assert!(scroll.scroll_offset[1] > 120.0);

    let mut splitter = UiSplitter::new(UiSplitterOrientation::Horizontal, 0.5);
    splitter.handle_thickness_px = 10.0;
    splitter.min_first_px = 80.0;
    splitter.min_second_px = 80.0;
    assert_eq!(splitter.resolve_pane_extents(210.0), (100.0, 100.0));
    assert!(splitter.apply_pointer_delta_px(999.0, 210.0));
    let (first, second) = splitter.resolve_pane_extents(210.0);
    assert!((first - 120.0).abs() < 1e-3);
    assert!((second - 80.0).abs() < 1e-3);

    let mut toast = UiToast::new("Saved", "World saved.", UiToastSeverity::Success);
    toast.duration_sec = 2.0;
    assert!(!toast.tick(1.0));
    assert!(toast.tick(1.0));
    assert!(!toast.is_visible);
}

#[test]
fn test_data_and_device_widget_schemas_sorting_cycles_and_deadzone() {
    // TreeView guards against cycles without infinite recursion
    let mut cyclic = UiTreeView::new(
        "Cyclic",
        vec![
            UiTreeNode {
                id: 1,
                parent_id: None,
                label: "Root".to_string(),
                expanded: true,
                is_enabled: true,
            },
            UiTreeNode {
                id: 2,
                parent_id: Some(1),
                label: "Child".to_string(),
                expanded: true,
                is_enabled: true,
            },
            UiTreeNode {
                id: 1,
                parent_id: Some(2),
                label: "BackEdge".to_string(),
                expanded: true,
                is_enabled: true,
            },
        ],
    );
    let rows = cyclic.visible_rows();
    assert_eq!(rows.len(), 2);
    assert!(cyclic.toggle_expanded(1));
    assert_eq!(cyclic.visible_rows().len(), 1);

    // Table numeric + alpha sorting toggles Ascending <-> Descending deterministically
    let mut table = UiTable::new(
        "Scores",
        vec![
            UiTableColumn::new("name", "Player", 120.0),
            UiTableColumn::new("score", "Score", 80.0),
        ],
        vec![
            UiTableRow {
                row_id: 1,
                cells: vec!["Zed".to_string(), "25".to_string()],
            },
            UiTableRow {
                row_id: 2,
                cells: vec!["Ada".to_string(), "100".to_string()],
            },
            UiTableRow {
                row_id: 3,
                cells: vec!["Kai".to_string(), "9".to_string()],
            },
        ],
    );
    assert!(table.sort_by_column(1));
    assert_eq!(
        table.rows.iter().map(|r| r.row_id).collect::<Vec<_>>(),
        vec![3, 1, 2]
    );
    assert!(table.sort_by_column(1));
    assert_eq!(
        table.rows.iter().map(|r| r.row_id).collect::<Vec<_>>(),
        vec![2, 1, 3]
    );

    // VirtualJoystick radial deadzone + clamping + NaN guard
    let mut stick = UiVirtualJoystick::new("Move", 100.0);
    assert!(!stick.update_from_delta([5.0, 5.0])); // Inside deadzone
    assert!(stick.update_from_delta([100.0, 0.0]));
    assert!((stick.normalized_axis[0] - 1.0).abs() < 1e-4);
    assert!(!stick.update_from_delta([f32::NAN, 0.0]));
    assert!(stick.release());
    assert_eq!(stick.normalized_axis, [0.0, 0.0]);

    // KeybindWidget rejects blank capture
    let mut kb = UiKeybindWidget::default();
    assert!(kb.begin_listening());
    assert!(!kb.apply_binding(false, "   "));
    assert!(kb.apply_binding(false, "F"));
    assert!(!kb.is_listening);
    assert_eq!(kb.bound_keyboard_label, "F");
}
