// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless unit tests for responsive breakpoint presets, SafeArea / hinge geometry,
//! hinge geometry, `<Slot>` + `ExposedProp` + Variant override preservation, Mock ViewModel
//! substitution, and WCAG 2.1 contrast / touch-target auditing.

use crate::breakpoints::{UiBreakpointPreset, resolve_active_canvas_size};
use crate::preview::preview_overrides::{MockViewModelPreview, inspect_template_instance_preview};
use crate::types::CanvasAspectRatio;
use crate::wcag::{
    DEFAULT_CANVAS_BACKDROP_RGB, UiA11yIssueKind, WcagLevel, audit_ui_accessibility,
    classify_contrast, contrast_ratio, relative_luminance,
};
use ae_ecs::World;
use ae_plugin_api::{
    AssetGuid, EntityGuid, Parent, UiButton, UiElement, UiExposedPropKind, UiExposedPropOverride,
    UiPanel, UiPrefabInstanceLink, UiRect, UiSlot, UiText,
};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::template::compute_property_override_diff;
use ae_ui_reactive::template::{
    UiExposedPropBindingTarget, UiExposedPropDef, UiExposedPropValue, UiTemplateAsset,
    UiTemplateNodeSnapshot, UiVariantAxis, UiVariantPatchOp, UiVariantRule,
};

#[test]
fn test_breakpoints_cover_all_presets_safe_areas_and_foldable_hinge() {
    for (idx, preset) in UiBreakpointPreset::ALL.iter().copied().enumerate() {
        assert_eq!(preset.index(), idx);
        assert_eq!(UiBreakpointPreset::from_index(idx), preset);
        let [w, h] = preset.resolution();
        assert!(w.is_finite() && w > 0.0);
        assert!(h.is_finite() && h > 0.0);
        let safe = preset.safe_area_rect();
        assert!(safe.min_x >= 0.0 && safe.min_y >= 0.0);
        assert!(safe.max_x <= w && safe.max_y <= h);
        assert!(safe.width() > 0.0 && safe.height() > 0.0);
    }

    // Out-of-range index clamps cleanly to final preset.
    assert_eq!(
        UiBreakpointPreset::from_index(999),
        UiBreakpointPreset::FoldableDual
    );

    // TV 10-foot enforces exact 5% overscan margins on 1920x1080.
    let tv_safe = UiBreakpointPreset::TV10Foot.safe_area_rect();
    assert!((tv_safe.min_x - 96.0).abs() < 1e-4);
    assert!((tv_safe.min_y - 54.0).abs() < 1e-4);
    assert!((tv_safe.max_x - 1824.0).abs() < 1e-4);
    assert!((tv_safe.max_y - 1026.0).abs() < 1e-4);

    // FoldableDual exposes a centered vertical hinge rect; non-foldables return None.
    let hinge = UiBreakpointPreset::FoldableDual
        .hinge_rect()
        .expect("foldable must define hinge");
    assert!((hinge.min_x - 1084.0).abs() < 1e-4);
    assert!((hinge.max_x - 1124.0).abs() < 1e-4);
    assert_eq!(hinge.min_y, 0.0);
    assert_eq!(hinge.max_y, 1840.0);
    assert!(UiBreakpointPreset::Desktop1080p.hinge_rect().is_none());

    // Canvas size resolver falls back to aspect ratio when breakpoint is None.
    assert_eq!(
        resolve_active_canvas_size(CanvasAspectRatio::Ratio4x3, None),
        [1440.0, 1080.0]
    );
    assert_eq!(
        resolve_active_canvas_size(
            CanvasAspectRatio::Ratio16x9,
            Some(UiBreakpointPreset::PhonePortrait)
        ),
        [390.0, 844.0]
    );
}

#[test]
fn test_slot_and_exposed_prop_overrides_survive_master_template_update() {
    let asset_guid = AssetGuid(77);
    let root_guid = EntityGuid(100);
    let label_guid = EntityGuid(101);
    let slot_guid = EntityGuid(102);
    let injected_icon_guid = EntityGuid(999);

    let mut template = UiTemplateAsset::new(asset_guid, "ActionButton", root_guid, "Root");
    let mut label_node = UiTemplateNodeSnapshot::new(label_guid, Some(root_guid), "Caption");
    label_node.set_component_prop(
        "UiText",
        "text",
        UiPropertyValue::Text("Default".to_string()),
    );
    label_node.set_component_prop(
        "UiText",
        "color",
        UiPropertyValue::Color([1.0, 1.0, 1.0, 1.0]),
    );

    let mut slot_node = UiTemplateNodeSnapshot::new(slot_guid, Some(root_guid), "IconSlot");
    slot_node.slot = Some(UiSlot {
        slot_name: "icon".to_string(),
        default_empty_visible: false,
    });

    template.nodes.push(label_node);
    template.nodes.push(slot_node);
    template.exposed_props.push(UiExposedPropDef {
        name: "label".to_string(),
        display_name: "Label".to_string(),
        kind: UiExposedPropKind::Text,
        default_value: UiExposedPropValue::Text("Confirm".to_string()),
        enum_variants: Vec::new(),
        targets: vec![UiExposedPropBindingTarget {
            target_node_guid: label_guid,
            component_name: "UiText".to_string(),
            property_name: "text".to_string(),
            slot_name: None,
        }],
    });
    template.variant_set.axes.push(UiVariantAxis::new(
        "Size",
        vec!["Normal".to_string(), "Large".to_string()],
        "Normal",
    ));
    let mut cond = std::collections::BTreeMap::new();
    cond.insert("Size".to_string(), "Large".to_string());
    template.variant_set.rules.push(UiVariantRule {
        conditions: cond,
        priority: 0,
        patches: vec![UiVariantPatchOp::SetNodeProperty {
            target_node_guid: label_guid,
            component_name: "UiText".to_string(),
            property_name: "font_size".to_string(),
            value: UiPropertyValue::Float(22.0),
        }],
    });

    // Instance overrides exposed "label", selects variant Size=Large, and binds "<Slot name=icon>".
    let mut link = UiPrefabInstanceLink::new(asset_guid);
    link.set_variant_axis("Size", "Large");
    link.set_exposed_override(UiExposedPropOverride {
        prop_name: "label".to_string(),
        kind: UiExposedPropKind::Text,
        json_value: UiExposedPropValue::Text("Buy Now".to_string())
            .to_json_string()
            .expect("serialize override"),
    });
    link.bind_slot("icon", injected_icon_guid);

    // Master template v2 changes caption color & default label text.
    template.revision = 2;
    template.exposed_props[0].default_value =
        UiExposedPropValue::Text("UpdatedDefault".to_string());
    template.nodes[1].set_component_prop(
        "UiText",
        "color",
        UiPropertyValue::Color([0.9, 0.8, 0.2, 1.0]),
    );

    let snap = inspect_template_instance_preview(&template, &link).expect("preview resolves");
    let resolved_label = &snap.resolved.nodes[&label_guid];
    // Overridden "label" survives master update.
    assert_eq!(
        resolved_label.components["UiText"]["text"],
        UiPropertyValue::Text("Buy Now".to_string())
    );
    // Non-overridden color propagates cleanly from v2.
    assert_eq!(
        resolved_label.components["UiText"]["color"],
        UiPropertyValue::Color([0.9, 0.8, 0.2, 1.0])
    );
    // Variant Size=Large patch remains active.
    assert_eq!(
        resolved_label.components["UiText"]["font_size"],
        UiPropertyValue::Float(22.0)
    );
    // Named <Slot> binding stays intact.
    assert_eq!(
        snap.bound_slots,
        vec![("icon".to_string(), injected_icon_guid)]
    );
    assert_eq!(snap.overridden_prop_names, vec!["label".to_string()]);

    // Editing a node property creates a minimal override, and reverting to master clears it.
    let added = compute_property_override_diff(
        &template,
        &mut link,
        label_guid,
        "UiText",
        "color",
        &UiPropertyValue::Color([0.2, 0.9, 0.4, 1.0]),
    )
    .expect("diff ok");
    assert!(added);
    assert_eq!(link.overrides.len(), 1);

    let reverted = compute_property_override_diff(
        &template,
        &mut link,
        label_guid,
        "UiText",
        "color",
        &UiPropertyValue::Color([0.9, 0.8, 0.2, 1.0]),
    )
    .expect("diff ok");
    assert!(!reverted);
    assert!(link.overrides.is_empty());
}

#[test]
fn test_mock_viewmodel_preview_substitutes_and_rejects_empty_keys() {
    let mut mock = MockViewModelPreview::default();
    assert!(!mock.set_value("   ", "ignored"));
    assert!(mock.set_value("player.name", "Ada"));

    // Disabled mock mode returns live fallback untouched.
    assert_eq!(
        mock.resolve_text("player.name", "DefaultName"),
        "DefaultName"
    );
    assert!(mock.to_view_model("HudVM").get("player.name").is_none());

    // Enabled mock mode substitutes values and materializes a real UiViewModel.
    mock.enabled = true;
    assert_eq!(mock.resolve_text("player.name", "DefaultName"), "Ada");
    assert_eq!(mock.resolve_text("missing.key", "Fallback"), "Fallback");
    let vm = mock.to_view_model("HudVM");
    assert_eq!(
        vm.get("player.name"),
        Some(&UiPropertyValue::Text("Ada".to_string()))
    );
}

#[test]
fn test_wcag_golden_ratios_non_finite_safety_and_world_audit() {
    // Golden WCAG 2.1 reference values.
    assert!((contrast_ratio([1.0, 1.0, 1.0], [0.0, 0.0, 0.0]) - 21.0).abs() < 1e-3);
    assert!((contrast_ratio([0.3, 0.5, 0.7], [0.3, 0.5, 0.7]) - 1.0).abs() < 1e-4);
    assert_eq!(classify_contrast(21.0), WcagLevel::Aaa);
    assert_eq!(classify_contrast(4.6), WcagLevel::Aa);
    assert_eq!(classify_contrast(3.1), WcagLevel::AaLarge);
    assert_eq!(classify_contrast(2.5), WcagLevel::Fail);

    // Non-finite channels sanitize cleanly to 0 luminance without panicking.
    assert_eq!(relative_luminance([f32::NAN, f32::INFINITY, -5.0]), 0.0);
    assert_eq!(classify_contrast(f32::NAN), WcagLevel::Fail);

    let mut world = World::new();
    let parent_rect = UiRect::new(0.0, 0.0, 1920.0, 1080.0);

    // White panel with low-contrast gray child text -> must flag LowContrastText.
    let card = world.spawn((
        UiElement {
            visible: true,
            size_delta: [300.0, 200.0],
            ..Default::default()
        },
        UiPanel {
            background_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    ));
    let bad_text = world.spawn((
        Parent(card),
        UiElement {
            visible: true,
            size_delta: [200.0, 30.0],
            ..Default::default()
        },
        UiText::new("Hard to read", 14.0).with_color([0.72, 0.72, 0.72, 1.0]),
    ));
    // Hidden bad text -> must be skipped.
    let _hidden = world.spawn((
        Parent(card),
        UiElement {
            visible: false,
            size_delta: [200.0, 30.0],
            ..Default::default()
        },
        UiText::new("Hidden", 14.0).with_color([0.99, 0.99, 0.99, 1.0]),
    ));
    // Tiny button with empty label -> flags both MissingButtonLabel and SmallTouchTarget.
    let tiny_btn = world.spawn((
        UiElement {
            visible: true,
            size_delta: [24.0, 24.0],
            ..Default::default()
        },
        UiButton::new("   "),
    ));
    // Visually small button whose hit_test_padding reaches 48x48 passes touch-target rule.
    let padded_btn = world.spawn((
        UiElement {
            visible: true,
            size_delta: [24.0, 24.0],
            hit_test_padding: [12.0, 12.0, 12.0, 12.0],
            ..Default::default()
        },
        UiButton {
            text: "OK".to_string(),
            normal_color: [0.05, 0.08, 0.14, 1.0],
            ..Default::default()
        },
    ));

    let issues = audit_ui_accessibility(&world, parent_rect, DEFAULT_CANVAS_BACKDROP_RGB);
    assert!(
        issues
            .iter()
            .any(|i| i.entity == bad_text && i.kind == UiA11yIssueKind::LowContrastText)
    );
    assert!(
        issues
            .iter()
            .any(|i| i.entity == tiny_btn && i.kind == UiA11yIssueKind::MissingButtonLabel)
    );
    assert!(
        issues
            .iter()
            .any(|i| i.entity == tiny_btn && i.kind == UiA11yIssueKind::SmallTouchTarget)
    );
    assert!(issues.iter().all(|i| i.entity != padded_btn));
}
