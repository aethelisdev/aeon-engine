// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests verifying `.aeuitemplate` serialization, 8-kind `ExposedProp` support, compound
//! `Size x State` Variant Set resolution, non-destructive master update propagation preserving
//! instance overrides, and negative validation guards.

use ae_ecs::World;
use ae_plugin_api::{
    AssetGuid, EntityGuid, UiAssetHeader, UiAssetHeaderError, UiAssetKind, UiDirtyFlags,
    UiExposedPropKind, UiExposedPropOverride, UiPrefabInstanceLink, UiSlot,
};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, UiWidgetRegistry, get_prop_from_table, set_prop_in_table,
};
use ae_ui_reactive::template::{
    UiExposedPropBindingTarget, UiExposedPropDef, UiExposedPropValue, UiTemplateAsset,
    UiTemplateError, UiTemplateNodeSnapshot, UiVariantAxis, UiVariantPatchOp, UiVariantRule,
    apply_template_to_world, compute_property_override_diff, resolve_template_instance,
};
use ae_ui_widgets::{
    UiResolvedWidgetStyle, UiSemanticRole, UiSemantics, UiWidget, UiWidgetContext,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const TONES: &[&str] = &["Primary", "Secondary", "Danger"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MockTemplateButton {
    label: String,
    background_color: [f32; 4],
    corner_radius: f32,
    font_size: f32,
    icon_asset: AssetGuid,
    badge_count: i64,
    interactive: bool,
    tone_idx: u32,
}

impl Default for MockTemplateButton {
    fn default() -> Self {
        Self {
            label: "Button".to_string(),
            background_color: [0.2, 0.4, 0.9, 1.0],
            corner_radius: 4.0,
            font_size: 14.0,
            icon_asset: AssetGuid(0),
            badge_count: 0,
            interactive: true,
            tone_idx: 0,
        }
    }
}

const BTN_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_dirty(
        UiDirtyFlags {
            layout_dirty: true,
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::TextChanged,
    ),
    UiPropertyDescriptor::new("background_color", UiPropertyKind::Color),
    UiPropertyDescriptor::new("corner_radius", UiPropertyKind::Float),
    UiPropertyDescriptor::new("font_size", UiPropertyKind::Float),
    UiPropertyDescriptor::new("icon_asset", UiPropertyKind::AssetGuid),
    UiPropertyDescriptor::new("badge_count", UiPropertyKind::Int),
    UiPropertyDescriptor::new("interactive", UiPropertyKind::Bool),
    UiPropertyDescriptor::new("tone", UiPropertyKind::Enum).with_enum_variants(TONES),
];

const BTN_ACCESSORS: &[UiPropertyAccessor<MockTemplateButton>] = &[
    UiPropertyAccessor {
        name: "label",
        getter: |w| UiPropertyValue::Text(w.label.clone()),
        setter: |w, v| {
            if let UiPropertyValue::Text(s) = v {
                w.label = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "background_color",
        getter: |w| UiPropertyValue::Color(w.background_color),
        setter: |w, v| {
            if let UiPropertyValue::Color(c) = v {
                w.background_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "corner_radius",
        getter: |w| UiPropertyValue::Float(w.corner_radius),
        setter: |w, v| {
            if let UiPropertyValue::Float(f) = v {
                w.corner_radius = *f;
            }
        },
    },
    UiPropertyAccessor {
        name: "font_size",
        getter: |w| UiPropertyValue::Float(w.font_size),
        setter: |w, v| {
            if let UiPropertyValue::Float(f) = v {
                w.font_size = *f;
            }
        },
    },
    UiPropertyAccessor {
        name: "icon_asset",
        getter: |w| UiPropertyValue::AssetGuid(w.icon_asset),
        setter: |w, v| {
            if let UiPropertyValue::AssetGuid(a) = v {
                w.icon_asset = *a;
            }
        },
    },
    UiPropertyAccessor {
        name: "badge_count",
        getter: |w| UiPropertyValue::Int(w.badge_count),
        setter: |w, v| {
            if let UiPropertyValue::Int(i) = v {
                w.badge_count = *i;
            }
        },
    },
    UiPropertyAccessor {
        name: "interactive",
        getter: |w| UiPropertyValue::Bool(w.interactive),
        setter: |w, v| {
            if let UiPropertyValue::Bool(b) = v {
                w.interactive = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "tone",
        getter: |w| UiPropertyValue::Enum {
            index: w.tone_idx,
            name: TONES
                .get(w.tone_idx as usize)
                .copied()
                .unwrap_or("Primary")
                .to_string(),
        },
        setter: |w, v| {
            if let UiPropertyValue::Enum { index, .. } = v {
                w.tone_idx = *index;
            }
        },
    },
];

impl UiWidget for MockTemplateButton {
    fn static_type_name() -> &'static str {
        "MockTemplateButton"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Button)
            .with_label(&self.label)
            .with_disabled(!self.interactive || !ctx.interactable)
    }

    fn apply_style(&mut self, _resolved: &UiResolvedWidgetStyle) {}

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        BTN_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, BTN_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            BTN_PROPS,
            BTN_ACCESSORS,
            name,
            value,
        )
    }
}

fn build_button_template() -> (UiTemplateAsset, EntityGuid, EntityGuid) {
    let root_guid = EntityGuid(100);
    let slot_guid = EntityGuid(101);
    let mut tpl = UiTemplateAsset::new(AssetGuid(555), "ActionButton", root_guid, "ButtonRoot");
    tpl.nodes[0].set_component_prop(
        "MockTemplateButton",
        "corner_radius",
        UiPropertyValue::Float(6.0),
    );
    tpl.nodes[0].set_component_prop(
        "MockTemplateButton",
        "background_color",
        UiPropertyValue::Color([0.1, 0.3, 0.8, 1.0]),
    );

    let mut slot_node = UiTemplateNodeSnapshot::new(slot_guid, Some(root_guid), "IconSlot");
    slot_node.slot = Some(UiSlot {
        slot_name: "icon".to_string(),
        default_empty_visible: false,
    });
    tpl.nodes.push(slot_node);

    // Expose all 8 typed parameters across the template boundary.
    tpl.exposed_props = vec![
        UiExposedPropDef {
            name: "title".to_string(),
            display_name: "Title".to_string(),
            kind: UiExposedPropKind::Text,
            default_value: UiExposedPropValue::Text("Submit".to_string()),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "label".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "interactive".to_string(),
            display_name: "Interactive".to_string(),
            kind: UiExposedPropKind::Bool,
            default_value: UiExposedPropValue::Bool(true),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "interactive".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "badge_count".to_string(),
            display_name: "Badge Count".to_string(),
            kind: UiExposedPropKind::Int,
            default_value: UiExposedPropValue::Int(0),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "badge_count".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "corner_radius".to_string(),
            display_name: "Corner Radius".to_string(),
            kind: UiExposedPropKind::Float,
            default_value: UiExposedPropValue::Float(6.0),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "corner_radius".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "accent_color".to_string(),
            display_name: "Accent Color".to_string(),
            kind: UiExposedPropKind::Color,
            default_value: UiExposedPropValue::Color([0.1, 0.3, 0.8, 1.0]),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "background_color".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "tone".to_string(),
            display_name: "Tone".to_string(),
            kind: UiExposedPropKind::Enum,
            default_value: UiExposedPropValue::Enum("Primary".to_string()),
            enum_variants: vec!["Primary".into(), "Secondary".into(), "Danger".into()],
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "tone".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "icon_asset".to_string(),
            display_name: "Icon Asset".to_string(),
            kind: UiExposedPropKind::Asset,
            default_value: UiExposedPropValue::Asset(AssetGuid(7)),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "icon_asset".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "icon_slot".to_string(),
            display_name: "Icon Slot".to_string(),
            kind: UiExposedPropKind::Slot,
            default_value: UiExposedPropValue::Slot(None),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: slot_guid,
                component_name: String::new(),
                property_name: String::new(),
                slot_name: Some("icon".to_string()),
            }],
        },
    ];

    // Variant Matrix: Size x State
    tpl.variant_set.axes = vec![
        UiVariantAxis::new("Size", vec!["Small".into(), "Large".into()], "Small"),
        UiVariantAxis::new("State", vec!["Normal".into(), "Hover".into()], "Normal"),
    ];
    tpl.variant_set.rules = vec![
        // Single-axis rule: Size = Large sets font_size = 18
        UiVariantRule {
            conditions: BTreeMap::from([("Size".to_string(), "Large".to_string())]),
            priority: 0,
            patches: vec![UiVariantPatchOp::SetNodeProperty {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "font_size".to_string(),
                value: UiPropertyValue::Float(18.0),
            }],
        },
        // Single-axis rule: State = Hover brightens background_color
        UiVariantRule {
            conditions: BTreeMap::from([("State".to_string(), "Hover".to_string())]),
            priority: 0,
            patches: vec![UiVariantPatchOp::SetNodeProperty {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "background_color".to_string(),
                value: UiPropertyValue::Color([0.3, 0.5, 1.0, 1.0]),
            }],
        },
        // Compound matrix cell: Size=Large x State=Hover boosts font_size to 20.0 (specificity = 2 > 1)
        UiVariantRule {
            conditions: BTreeMap::from([
                ("Size".to_string(), "Large".to_string()),
                ("State".to_string(), "Hover".to_string()),
            ]),
            priority: 0,
            patches: vec![UiVariantPatchOp::SetNodeProperty {
                target_node_guid: root_guid,
                component_name: "MockTemplateButton".to_string(),
                property_name: "font_size".to_string(),
                value: UiPropertyValue::Float(20.0),
            }],
        },
    ];

    (tpl, root_guid, slot_guid)
}

#[test]
fn test_master_template_update_propagates_to_unoverridden_fields_while_preserving_overrides() {
    let (mut tpl, root_guid, slot_guid) = build_button_template();
    let json = tpl.to_pretty_json().expect("valid template serializes");
    let decoded = UiTemplateAsset::from_json_str(&json).expect("round-trip deserializes cleanly");
    assert_eq!(tpl, decoded);

    let mut registry = UiWidgetRegistry::new();
    registry.register::<MockTemplateButton>(1);

    let mut world = World::new();
    let btn_entity = world.spawn((MockTemplateButton::default(), UiDirtyFlags::clean()));
    let mut node_map = BTreeMap::new();
    node_map.insert(root_guid, btn_entity);

    // Instance overrides `title` (ExposedProp) and `background_color` (node-level diff),
    // binds a child entity into `"icon"` slot, and selects Size=Large, State=Hover.
    let mut link = UiPrefabInstanceLink::new(tpl.asset_guid);
    link.variant_key = Some("Size=Large,State=Hover".to_string());
    link.set_exposed_override(UiExposedPropOverride {
        prop_name: "title".to_string(),
        kind: UiExposedPropKind::Text,
        json_value: UiExposedPropValue::Text("Play Now".to_string())
            .to_json_string()
            .unwrap(),
    });
    let overrode_bg = compute_property_override_diff(
        &tpl,
        &mut link,
        root_guid,
        "MockTemplateButton",
        "background_color",
        &UiPropertyValue::Color([0.95, 0.75, 0.1, 1.0]),
    )
    .unwrap();
    assert!(overrode_bg);
    link.bind_slot("icon", EntityGuid(9001));

    let mut dirty = UiDirtyTracker::new();
    let report1 = apply_template_to_world(
        &tpl,
        &mut link,
        &node_map,
        &mut world,
        &registry,
        Some(&mut dirty),
    )
    .unwrap();
    assert_eq!(report1.overrides_preserved, 2);
    assert_eq!(report1.slots_bound, 1);
    assert_eq!(link.applied_template_revision, 1);

    // Compound cell Size=Large x State=Hover won font_size = 20.0; slot hidden->visible.
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "font_size")
            .unwrap(),
        UiPropertyValue::Float(20.0)
    );
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "label")
            .unwrap(),
        UiPropertyValue::Text("Play Now".to_string())
    );
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "background_color")
            .unwrap(),
        UiPropertyValue::Color([0.95, 0.75, 0.1, 1.0])
    );

    let resolved1 = resolve_template_instance(&tpl, &link).unwrap();
    assert_eq!(
        resolved1.nodes[&slot_guid].bound_slot_root,
        Some(EntityGuid(9001))
    );
    assert!(resolved1.nodes[&slot_guid].slot_visible);

    // --- EDIT MASTER TEMPLATE (revision 1 -> 2) ---
    // Change un-overridden `corner_radius` default (6 -> 12), un-overridden `badge_count` (0 -> 3),
    // compound `font_size` (20 -> 24), AND change defaults of overridden fields (`title`, `background_color`).
    tpl.revision = 2;
    tpl.exposed_props[0].default_value = UiExposedPropValue::Text("Master Edited".to_string());
    tpl.exposed_props[2].default_value = UiExposedPropValue::Int(3);
    tpl.exposed_props[3].default_value = UiExposedPropValue::Float(12.0);
    tpl.variant_set.rules[1].patches[0] = UiVariantPatchOp::SetNodeProperty {
        target_node_guid: root_guid,
        component_name: "MockTemplateButton".to_string(),
        property_name: "background_color".to_string(),
        value: UiPropertyValue::Color([0.0, 0.8, 0.2, 1.0]),
    };
    tpl.variant_set.rules[2].patches[0] = UiVariantPatchOp::SetNodeProperty {
        target_node_guid: root_guid,
        component_name: "MockTemplateButton".to_string(),
        property_name: "font_size".to_string(),
        value: UiPropertyValue::Float(24.0),
    };

    apply_template_to_world(
        &tpl,
        &mut link,
        &node_map,
        &mut world,
        &registry,
        Some(&mut dirty),
    )
    .unwrap();
    assert_eq!(link.applied_template_revision, 2);

    // Non-overridden fields propagated cleanly from master template v2!
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "corner_radius")
            .unwrap(),
        UiPropertyValue::Float(12.0)
    );
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "badge_count")
            .unwrap(),
        UiPropertyValue::Int(3)
    );
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "font_size")
            .unwrap(),
        UiPropertyValue::Float(24.0)
    );

    // Instance overrides were STRICTLY PRESERVED despite master edits!
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "label")
            .unwrap(),
        UiPropertyValue::Text("Play Now".to_string())
    );
    assert_eq!(
        registry
            .get_prop(&world, btn_entity, "MockTemplateButton", "background_color")
            .unwrap(),
        UiPropertyValue::Color([0.95, 0.75, 0.1, 1.0])
    );

    // Reverting `background_color` back to variant default automatically removes the override entry!
    let still_overridden = compute_property_override_diff(
        &tpl,
        &mut link,
        root_guid,
        "MockTemplateButton",
        "background_color",
        &UiPropertyValue::Color([0.0, 0.8, 0.2, 1.0]),
    )
    .unwrap();
    assert!(!still_overridden);
    assert!(!link.has_property_override(root_guid, "MockTemplateButton", "background_color"));
}

#[test]
fn test_template_validation_and_resolution_rejects_bad_headers_variants_and_nans() {
    let (mut tpl, root_guid, _) = build_button_template();

    // Corrupt header kind or version must fail validation cleanly.
    tpl.header = UiAssetHeader::new(UiAssetKind::Tree);
    assert!(matches!(
        tpl.validate(),
        Err(UiTemplateError::InvalidHeader(
            UiAssetHeaderError::KindMismatch { .. }
        ))
    ));
    tpl.header = UiAssetHeader::with_version(999, UiAssetKind::Template);
    assert!(matches!(
        tpl.validate(),
        Err(UiTemplateError::InvalidHeader(
            UiAssetHeaderError::UnsupportedFutureVersion { .. }
        ))
    ));
    tpl.header = UiAssetHeader::new(UiAssetKind::Template);

    // Non-finite float override rejected cleanly.
    let mut link = UiPrefabInstanceLink::new(tpl.asset_guid);
    assert!(matches!(
        compute_property_override_diff(
            &tpl,
            &mut link,
            root_guid,
            "MockTemplateButton",
            "corner_radius",
            &UiPropertyValue::Float(f32::NAN),
        ),
        Err(UiTemplateError::NonFiniteValue { .. })
    ));

    // Invalid variant selection rejected cleanly.
    link.set_variant_axis("Size", "Colossal");
    assert!(matches!(
        resolve_template_instance(&tpl, &link),
        Err(UiTemplateError::InvalidVariantSelection { .. })
    ));

    // Exposed prop kind mismatch rejected cleanly.
    link.variant_axes.clear();
    link.set_exposed_override(UiExposedPropOverride {
        prop_name: "badge_count".to_string(),
        kind: UiExposedPropKind::Bool,
        json_value: UiExposedPropValue::Bool(true).to_json_string().unwrap(),
    });
    assert!(matches!(
        resolve_template_instance(&tpl, &link),
        Err(UiTemplateError::ExposedPropKindMismatch { .. })
    ));
}
