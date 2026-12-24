// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Composite [`UiColorPicker`] implementation (`impl UiWidget + semantics()`), internal
//! `.aeuitemplate` composition builder, real ECS sub-node spawner, and bidirectional
//! `HSV <-> RGB <-> Alpha <-> Hex` child sync.
//!
//! Designed so stylesheet selectors (`.color-picker > .cp-preview`, `.cp-channel-h`,
//! `.cp-channel-r`, `.cp-hex-input`) and `AccessKit` accessibility projections flow uniformly
//! through child atomic widgets (`UiPanel`, `UiSlider`, `UiTextInput`).

use crate::registry_builtin::BuiltinWidget;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    AssetGuid, EntityGuid, Parent, UiAnchor, UiColorPicker, UiColorPickerMode, UiDirtyFlags,
    UiElement, UiExposedPropKind, UiLayoutGroup, UiLayoutType, UiPanel, UiSlider, UiTextInput,
};
use ae_ui_core::contract::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use ae_ui_core::contract::style_resolved::UiResolvedWidgetStyle;
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};
use ae_ui_reactive::style::UiStyleRef;
use ae_ui_reactive::template::{
    UiExposedPropBindingTarget, UiExposedPropDef, UiExposedPropValue, UiTemplateAsset,
    UiTemplateNodeSnapshot,
};
use serde::{Deserialize, Serialize};

const PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

const COLOR_PICKER_MODE_VARIANTS: &[&str] = &["Hsv", "Rgb"];

const COLOR_PICKER_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("rgba", UiPropertyKind::Color).with_category("Value"),
    UiPropertyDescriptor::new("hex", UiPropertyKind::Text).with_category("Value"),
    UiPropertyDescriptor::new("show_alpha", UiPropertyKind::Bool)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("show_hex", UiPropertyKind::Bool)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("mode", UiPropertyKind::Enum)
        .with_category("Behavior")
        .with_enum_variants(COLOR_PICKER_MODE_VARIANTS),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const COLOR_PICKER_ACCESSORS: &[UiPropertyAccessor<UiColorPicker>] = &[
    UiPropertyAccessor {
        name: "label",
        getter: |w| UiPropertyValue::Text(w.label.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.label = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "rgba",
        getter: |w| UiPropertyValue::Color(w.rgba),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                let _ = w.set_rgba_clamped(*c);
            }
        },
    },
    UiPropertyAccessor {
        name: "hex",
        getter: |w| UiPropertyValue::Text(w.to_hex()),
        setter: |_, _| {},
    },
    UiPropertyAccessor {
        name: "show_alpha",
        getter: |w| UiPropertyValue::Bool(w.show_alpha),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.show_alpha = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "show_hex",
        getter: |w| UiPropertyValue::Bool(w.show_hex),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.show_hex = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "mode",
        getter: |w| mode_to_prop(w.mode),
        setter: |w, val| {
            if let Some(m) = prop_to_mode(val) {
                w.mode = m;
            }
        },
    },
    UiPropertyAccessor {
        name: "is_enabled",
        getter: |w| UiPropertyValue::Bool(w.is_enabled),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_enabled = *b;
            }
        },
    },
];

impl UiWidgetAdapter<UiColorPicker> for BuiltinWidget<UiColorPicker> {
    fn static_type_name() -> &'static str {
        "UiColorPicker"
    }

    fn semantics(widget: &UiColorPicker, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::ColorPicker)
            .with_label(&widget.label)
            .with_value(widget.to_hex())
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiColorPicker, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        COLOR_PICKER_PROPS
    }

    fn get_prop(widget: &UiColorPicker, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(
            Self::static_type_name(),
            widget,
            COLOR_PICKER_ACCESSORS,
            name,
        )
    }

    fn set_prop(
        widget: &mut UiColorPicker,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        if name == "hex" {
            let UiPropertyValue::Text(raw_hex) = value else {
                return Err(UiReflectionError::TypeMismatch {
                    property: "hex".to_string(),
                    expected: UiPropertyKind::Text,
                    found: value.kind(),
                });
            };
            let changed = widget.set_from_hex(&raw_hex).map_err(|err| {
                UiReflectionError::InvalidValueFormat {
                    property: "hex".to_string(),
                    detail: err.to_string(),
                }
            })?;
            return Ok(if changed {
                UiPropWriteOutcome::Changed {
                    dirty_flags: PAINT_FLAGS,
                    dirty_reason: DirtyReason::StyleChanged,
                }
            } else {
                UiPropWriteOutcome::Unchanged
            });
        }
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            COLOR_PICKER_PROPS,
            COLOR_PICKER_ACCESSORS,
            name,
            value,
        )
    }
}

/// Companion component attached to a [`UiColorPicker`] host tracking its spawned child atomic
/// template nodes (`preview`, `H/S/V`, `R/G/B/A`, `Hex`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiColorPickerSubtree {
    /// Preview color swatch holding `UiPanel` + class `"cp-preview"`.
    pub swatch_entity: Entity,
    /// Hue (`0..360`) channel `UiSlider` + class `"cp-channel-h"`.
    pub hue_slider: Entity,
    /// Saturation (`0..1`) channel `UiSlider` + class `"cp-channel-s"`.
    pub saturation_slider: Entity,
    /// Value/brightness (`0..1`) channel `UiSlider` + class `"cp-channel-v"`.
    pub value_slider: Entity,
    /// Red (`0..1`) channel `UiSlider` + class `"cp-channel-r"`.
    pub red_slider: Entity,
    /// Green (`0..1`) channel `UiSlider` + class `"cp-channel-g"`.
    pub green_slider: Entity,
    /// Blue (`0..1`) channel `UiSlider` + class `"cp-channel-b"`.
    pub blue_slider: Entity,
    /// Alpha (`0..1`) channel `UiSlider` + class `"cp-channel-a"`.
    pub alpha_slider: Entity,
    /// Hex color field holding `UiTextInput` + class `"cp-hex-input"`.
    pub hex_input: Entity,
}

impl UiColorPickerSubtree {
    /// Returns all 9 spawned child entities in deterministic hierarchical order.
    #[must_use]
    pub const fn all_children(&self) -> [Entity; 9] {
        [
            self.swatch_entity,
            self.hue_slider,
            self.saturation_slider,
            self.value_slider,
            self.red_slider,
            self.green_slider,
            self.blue_slider,
            self.alpha_slider,
            self.hex_input,
        ]
    }
}

/// Constructs the built-in `.aeuitemplate` composition blueprint for `UiColorPicker` with exposed
/// properties (`rgba`, `show_alpha`, `show_hex`) and styled child selectors.
#[must_use]
pub fn build_color_picker_template() -> UiTemplateAsset {
    let root_guid = EntityGuid(9_100);
    let swatch_guid = EntityGuid(9_101);
    let hue_guid = EntityGuid(9_102);
    let sat_guid = EntityGuid(9_103);
    let val_guid = EntityGuid(9_104);
    let red_guid = EntityGuid(9_105);
    let green_guid = EntityGuid(9_106);
    let blue_guid = EntityGuid(9_107);
    let alpha_guid = EntityGuid(9_108);
    let hex_guid = EntityGuid(9_109);

    let mut tpl = UiTemplateAsset::new(
        AssetGuid(9_000),
        "BuiltinColorPicker",
        root_guid,
        "ColorPickerRoot",
    );
    tpl.nodes = vec![
        UiTemplateNodeSnapshot::new(root_guid, None, "ColorPickerRoot"),
        child_snapshot(swatch_guid, root_guid, "cp-preview", "UiPanel"),
        child_snapshot(hue_guid, root_guid, "cp-channel-h", "UiSlider"),
        child_snapshot(sat_guid, root_guid, "cp-channel-s", "UiSlider"),
        child_snapshot(val_guid, root_guid, "cp-channel-v", "UiSlider"),
        child_snapshot(red_guid, root_guid, "cp-channel-r", "UiSlider"),
        child_snapshot(green_guid, root_guid, "cp-channel-g", "UiSlider"),
        child_snapshot(blue_guid, root_guid, "cp-channel-b", "UiSlider"),
        child_snapshot(alpha_guid, root_guid, "cp-channel-a", "UiSlider"),
        child_snapshot(hex_guid, root_guid, "cp-hex-input", "UiTextInput"),
    ];

    tpl.exposed_props = vec![
        UiExposedPropDef {
            name: "rgba".to_string(),
            display_name: "Color".to_string(),
            kind: UiExposedPropKind::Color,
            default_value: UiExposedPropValue::Color([1.0, 1.0, 1.0, 1.0]),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: BuiltinWidget::<UiColorPicker>::static_type_name().to_string(),
                property_name: "rgba".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "show_alpha".to_string(),
            display_name: "Show Alpha".to_string(),
            kind: UiExposedPropKind::Bool,
            default_value: UiExposedPropValue::Bool(true),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: BuiltinWidget::<UiColorPicker>::static_type_name().to_string(),
                property_name: "show_alpha".to_string(),
                slot_name: None,
            }],
        },
        UiExposedPropDef {
            name: "show_hex".to_string(),
            display_name: "Show Hex".to_string(),
            kind: UiExposedPropKind::Bool,
            default_value: UiExposedPropValue::Bool(true),
            enum_variants: Vec::new(),
            targets: vec![UiExposedPropBindingTarget {
                target_node_guid: root_guid,
                component_name: BuiltinWidget::<UiColorPicker>::static_type_name().to_string(),
                property_name: "show_hex".to_string(),
                slot_name: None,
            }],
        },
    ];

    tpl
}

/// Spawns the inner atomic composition children (`cp-preview`, `cp-channel-h/s/v/r/g/b/a`,
/// `cp-hex-input`) beneath `picker_entity`, attaches [`UiColorPickerSubtree`], and performs the
/// initial downward state sync.
pub fn spawn_color_picker_subtree(
    world: &mut World,
    picker_entity: Entity,
) -> Option<UiColorPickerSubtree> {
    if !world.has::<UiColorPicker>(picker_entity) {
        return None;
    }

    if !world.has::<UiLayoutGroup>(picker_entity) {
        let _ = world.insert_one(
            picker_entity,
            UiLayoutGroup {
                layout_type: UiLayoutType::Vertical,
                spacing: 6.0,
                padding: [8.0, 8.0, 8.0, 8.0],
            },
        );
    }
    if !world.has::<UiStyleRef>(picker_entity) {
        let _ = world.insert_one(
            picker_entity,
            UiStyleRef::new("UiColorPicker").with_class("color-picker"),
        );
    }

    let base_guid = u128::from(picker_entity.to_bits().get()).saturating_mul(16);
    let swatch_entity = spawn_swatch_child(world, picker_entity, EntityGuid(base_guid + 1));
    let hue_slider = spawn_slider_child(
        world,
        picker_entity,
        EntityGuid(base_guid + 2),
        "cp-channel-h",
        360.0,
    );
    let saturation_slider = spawn_slider_child(
        world,
        picker_entity,
        EntityGuid(base_guid + 3),
        "cp-channel-s",
        1.0,
    );
    let value_slider = spawn_slider_child(
        world,
        picker_entity,
        EntityGuid(base_guid + 4),
        "cp-channel-v",
        1.0,
    );
    let red_slider = spawn_slider_child(
        world,
        picker_entity,
        EntityGuid(base_guid + 5),
        "cp-channel-r",
        1.0,
    );
    let green_slider = spawn_slider_child(
        world,
        picker_entity,
        EntityGuid(base_guid + 6),
        "cp-channel-g",
        1.0,
    );
    let blue_slider = spawn_slider_child(
        world,
        picker_entity,
        EntityGuid(base_guid + 7),
        "cp-channel-b",
        1.0,
    );
    let alpha_slider = spawn_slider_child(
        world,
        picker_entity,
        EntityGuid(base_guid + 8),
        "cp-channel-a",
        1.0,
    );
    let hex_input = spawn_hex_child(world, picker_entity, EntityGuid(base_guid + 9));

    let subtree = UiColorPickerSubtree {
        swatch_entity,
        hue_slider,
        saturation_slider,
        value_slider,
        red_slider,
        green_slider,
        blue_slider,
        alpha_slider,
        hex_input,
    };
    let _ = world.insert_one(picker_entity, subtree);
    let _ = sync_color_picker_to_subtree(world, picker_entity, None);
    Some(subtree)
}

/// Pushes canonical [`UiColorPicker`] state down to its spawned [`UiColorPickerSubtree`] children
/// (`swatch`, `HSV`, `RGB`, `Alpha`, `Hex`, and channel visibility).
pub fn sync_color_picker_to_subtree(
    world: &mut World,
    picker_entity: Entity,
    mut dirty_tracker: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(picker) = world.get_cloned::<UiColorPicker>(picker_entity) else {
        return false;
    };
    let Ok(subtree) = world.get_copied::<UiColorPickerSubtree>(picker_entity) else {
        return false;
    };

    let hsva = picker.to_hsva();
    let hex_str = picker.to_hex();

    if let Ok(panel) = world.get_mut::<UiPanel>(subtree.swatch_entity) {
        panel.background_color = picker.rgba;
    }

    let sliders = [
        (
            subtree.hue_slider,
            hsva[0],
            picker.mode == UiColorPickerMode::Hsv,
        ),
        (
            subtree.saturation_slider,
            hsva[1],
            picker.mode == UiColorPickerMode::Hsv,
        ),
        (
            subtree.value_slider,
            hsva[2],
            picker.mode == UiColorPickerMode::Hsv,
        ),
        (
            subtree.red_slider,
            picker.rgba[0],
            picker.mode == UiColorPickerMode::Rgb,
        ),
        (
            subtree.green_slider,
            picker.rgba[1],
            picker.mode == UiColorPickerMode::Rgb,
        ),
        (
            subtree.blue_slider,
            picker.rgba[2],
            picker.mode == UiColorPickerMode::Rgb,
        ),
        (subtree.alpha_slider, picker.rgba[3], picker.show_alpha),
    ];

    for (ent, val, vis) in sliders {
        if let Ok(slider) = world.get_mut::<UiSlider>(ent) {
            slider.value = val;
        }
        set_child_visibility(world, ent, vis, dirty_tracker.as_deref_mut());
    }

    if let Ok(hex) = world.get_mut::<UiTextInput>(subtree.hex_input) {
        hex.text = hex_str;
        hex.is_enabled = picker.is_enabled;
    }
    set_child_visibility(
        world,
        subtree.hex_input,
        picker.show_hex,
        dirty_tracker.as_deref_mut(),
    );

    if let Some(tracker) = dirty_tracker {
        for child in subtree.all_children() {
            let _ = tracker.mark_dirty(world, child, PAINT_FLAGS, DirtyReason::StyleChanged);
        }
    }
    true
}

/// Synchronizes a parent [`UiColorPicker`] after one of its child sliders (`H`/`S`/`V`/`R`/`G`/`B`/`A`)
/// or its `Hex` [`UiTextInput`] mutated, cascading refreshed values back across all sibling nodes.
pub fn sync_color_picker_from_child(
    world: &mut World,
    child_entity: Entity,
    dirty_tracker: Option<&mut UiDirtyTracker>,
    action_events: &mut Vec<UiActionEvent>,
) -> bool {
    let Ok(parent_ent) = world.inspect::<Parent, _>(child_entity, |p| p.0) else {
        return false;
    };
    let Ok(subtree) = world.get_copied::<UiColorPickerSubtree>(parent_ent) else {
        return false;
    };
    let Ok(mut picker) = world.get_cloned::<UiColorPicker>(parent_ent) else {
        return false;
    };

    let changed = if child_entity == subtree.hue_slider
        || child_entity == subtree.saturation_slider
        || child_entity == subtree.value_slider
    {
        let h = slider_val(world, subtree.hue_slider);
        let s = slider_val(world, subtree.saturation_slider);
        let v = slider_val(world, subtree.value_slider);
        picker.set_hsva([h, s, v, picker.rgba[3]])
    } else if child_entity == subtree.red_slider
        || child_entity == subtree.green_slider
        || child_entity == subtree.blue_slider
        || child_entity == subtree.alpha_slider
    {
        let r = slider_val(world, subtree.red_slider);
        let g = slider_val(world, subtree.green_slider);
        let b = slider_val(world, subtree.blue_slider);
        let a = slider_val(world, subtree.alpha_slider);
        picker.set_rgba_clamped([r, g, b, a])
    } else if child_entity == subtree.hex_input {
        let Ok(raw_hex) = world.inspect::<UiTextInput, _>(child_entity, |i| i.text.clone()) else {
            return false;
        };
        picker.set_from_hex(&raw_hex).unwrap_or(false)
    } else {
        return false;
    };

    if !changed {
        return false;
    }

    if let Ok(dst) = world.get_mut::<UiColorPicker>(parent_ent) {
        *dst = picker;
    }
    let _ = sync_color_picker_to_subtree(world, parent_ent, dirty_tracker);

    let picker_guid = world.get_copied::<EntityGuid>(parent_ent).ok();
    action_events.push(UiActionEvent::new(
        picker_guid,
        UiActionTrigger::ValueChanged {
            widget_type: BuiltinWidget::<UiColorPicker>::static_type_name().to_string(),
            property: "rgba".to_string(),
        },
    ));
    true
}

fn slider_val(world: &World, entity: Entity) -> f32 {
    world
        .inspect::<UiSlider, _>(entity, |s| s.value)
        .unwrap_or(0.0)
}

fn set_child_visibility(
    world: &mut World,
    entity: Entity,
    visible: bool,
    dirty_tracker: Option<&mut UiDirtyTracker>,
) {
    let changed = if let Ok(el) = world.get_mut::<UiElement>(entity) {
        if el.visible == visible {
            false
        } else {
            el.visible = visible;
            true
        }
    } else {
        false
    };
    if changed && let Some(tracker) = dirty_tracker {
        let _ = tracker.mark_dirty(
            world,
            entity,
            LAYOUT_AND_PAINT_FLAGS,
            DirtyReason::HierarchyChanged,
        );
    }
}

fn spawn_swatch_child(world: &mut World, parent: Entity, guid: EntityGuid) -> Entity {
    world.spawn((
        Parent(parent),
        guid,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [244.0, 32.0])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("cp-preview"),
    ))
}

fn spawn_slider_child(
    world: &mut World,
    parent: Entity,
    guid: EntityGuid,
    css_class: &str,
    max: f32,
) -> Entity {
    world.spawn((
        Parent(parent),
        guid,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [244.0, 20.0])
        },
        UiSlider {
            min: 0.0,
            max,
            value: 0.0,
            ..Default::default()
        },
        UiStyleRef::new("UiSlider").with_class(css_class),
    ))
}

fn spawn_hex_child(world: &mut World, parent: Entity, guid: EntityGuid) -> Entity {
    world.spawn((
        Parent(parent),
        guid,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [244.0, 28.0])
        },
        UiTextInput {
            placeholder: "#RRGGBBAA".to_string(),
            max_length: Some(9),
            ..Default::default()
        },
        UiStyleRef::new("UiTextInput").with_class("cp-hex-input"),
    ))
}

fn child_snapshot(
    guid: EntityGuid,
    parent: EntityGuid,
    name: &str,
    component: &str,
) -> UiTemplateNodeSnapshot {
    let mut snap = UiTemplateNodeSnapshot::new(guid, Some(parent), name);
    snap.set_component_prop(component, "is_enabled", UiPropertyValue::Bool(true));
    snap
}

fn mode_to_prop(mode: UiColorPickerMode) -> UiPropertyValue {
    let (index, name) = match mode {
        UiColorPickerMode::Hsv => (0, "Hsv"),
        UiColorPickerMode::Rgb => (1, "Rgb"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_mode(val: &UiPropertyValue) -> Option<UiColorPickerMode> {
    let UiPropertyValue::Enum { name, .. } = val else {
        return None;
    };
    match name.as_str() {
        "Hsv" => Some(UiColorPickerMode::Hsv),
        "Rgb" => Some(UiColorPickerMode::Rgb),
        _ => None,
    }
}
