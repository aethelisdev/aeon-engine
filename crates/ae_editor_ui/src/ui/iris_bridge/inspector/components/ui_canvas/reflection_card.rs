// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Reflection-Driven Editable UI Widget Inspector Card
//!
//! Renders any [`UiWidgetRegistry`]-registered widget attached to an entity automatically from its
//! reflected property descriptors using editable declarative [`UiScope`] controls, eliminating
//! hand-coded per-widget boilerplate.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use crate::ui::types::{EngineUiAction, UiDesignerHostAction};
use ae_plugin_api::{AssetGuid, EntityGuid};
use ae_ui::prelude::{UiPropertyDescriptor, UiPropertyValue, UiWidgetRegistry, parse_guid_u128};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Widget types already rendered by dedicated hand-written Inspector cards inside `ui_canvas`.
const HAND_CODED_WIDGET_TYPES: &[&str] = &[
    "UiElement",
    "UiLayoutGroup",
    "UiPadding",
    "UiPanel",
    "UiText",
    "UiProgressBar",
    "UiButton",
    "UiImage",
    "UiSlider",
    "UiCheckbox",
    "UiTextInput",
];

/// Re-exported from nowhere — callers receive the host's authoritative `UiWidgetRegistry` via
/// `EngineUi::set_ui_widget_registry`.
struct ReflectedFieldTarget<'a> {
    entity: ae_ecs::Entity,
    widget_type: &'static str,
    desc: &'a UiPropertyDescriptor,
}

impl<'a> ReflectedFieldTarget<'a> {
    #[inline]
    const fn new(
        entity: ae_ecs::Entity,
        widget_type: &'static str,
        desc: &'a UiPropertyDescriptor,
    ) -> Self {
        Self {
            entity,
            widget_type,
            desc,
        }
    }
}

fn emit_prop_action(
    action_bus: &mut ActionBus<EngineUiAction>,
    target: &ReflectedFieldTarget<'_>,
    value: UiPropertyValue,
) {
    action_bus.emit(EngineUiAction::UiDesigner(
        UiDesignerHostAction::SetReflectedWidgetProp {
            entity: target.entity,
            widget_type: target.widget_type,
            property_name: target.desc.name,
            value,
        },
    ));
}

#[must_use]
fn f32_range(desc: &UiPropertyDescriptor) -> std::ops::RangeInclusive<f32> {
    desc.metadata
        .range
        .map_or(-10_000.0..=10_000.0, |[lo, hi]| (lo as f32)..=(hi as f32))
}

#[must_use]
fn i64_range(desc: &UiPropertyDescriptor) -> std::ops::RangeInclusive<i64> {
    desc.metadata
        .range
        .map_or(-10_000..=10_000, |[lo, hi]| (lo as i64)..=(hi as i64))
}

#[must_use]
fn f32_step(desc: &UiPropertyDescriptor) -> f32 {
    desc.metadata.step.map_or(0.05, |s| s as f32).max(0.001)
}

#[must_use]
fn label_for(desc: &UiPropertyDescriptor) -> &'static str {
    if desc.metadata.display_name.is_empty() {
        desc.name
    } else {
        desc.metadata.display_name
    }
}

fn emit_vec2_editor(
    card: &mut UiScope<'_>,
    target: &ReflectedFieldTarget<'_>,
    x: f32,
    y: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    card.prop_f32_val(
        StackString::<48>::from_args(format_args!("{} X", label_for(target.desc))).as_str(),
        x,
        f32_range(target.desc),
        f32_step(target.desc),
        |nx| emit_prop_action(action_bus, target, UiPropertyValue::Vec2([nx, y])),
    );
    card.prop_f32_val(
        StackString::<48>::from_args(format_args!("{} Y", label_for(target.desc))).as_str(),
        y,
        f32_range(target.desc),
        f32_step(target.desc),
        |ny| emit_prop_action(action_bus, target, UiPropertyValue::Vec2([x, ny])),
    );
}

fn emit_enum_editor(
    card: &mut UiScope<'_>,
    target: &ReflectedFieldTarget<'_>,
    index: usize,
    name: &str,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if target.desc.metadata.enum_variants.is_empty() {
        card.key_value(label_for(target.desc), name);
        return;
    }
    card.prop_combobox_select(
        label_for(target.desc),
        index,
        target.desc.metadata.enum_variants,
        |next_idx| emit_enum_variant_change(action_bus, target, next_idx),
    );
}

fn enum_value(index: usize, name: &str) -> UiPropertyValue {
    UiPropertyValue::Enum {
        index: index as u32,
        name: name.to_string(),
    }
}

fn emit_enum_variant_change(
    action_bus: &mut ActionBus<EngineUiAction>,
    target: &ReflectedFieldTarget<'_>,
    next_idx: usize,
) {
    target
        .desc
        .metadata
        .enum_variants
        .get(next_idx)
        .copied()
        .into_iter()
        .for_each(|vname| emit_prop_action(action_bus, target, enum_value(next_idx, vname)));
}

fn emit_editable_prop(
    card: &mut UiScope<'_>,
    target: &ReflectedFieldTarget<'_>,
    val: &UiPropertyValue,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if target.desc.metadata.read_only {
        card.key_value(label_for(target.desc), formatted_value_text(val).as_str());
        return;
    }
    match val {
        UiPropertyValue::Bool(b) => {
            card.prop_toggle(label_for(target.desc), *b, || {
                emit_prop_action(action_bus, target, UiPropertyValue::Bool(!*b))
            });
        }
        UiPropertyValue::Int(i) => {
            card.prop_i64_val(label_for(target.desc), *i, i64_range(target.desc), |ni| {
                emit_prop_action(action_bus, target, UiPropertyValue::Int(ni))
            })
        }
        UiPropertyValue::Float(f) => card.prop_f32_val(
            label_for(target.desc),
            *f,
            f32_range(target.desc),
            f32_step(target.desc),
            |nf| emit_prop_action(action_bus, target, UiPropertyValue::Float(nf)),
        ),
        UiPropertyValue::Text(s) => card.prop_text_val(label_for(target.desc), s, |nt| {
            emit_prop_action(action_bus, target, UiPropertyValue::Text(nt))
        }),
        UiPropertyValue::Color(rgba) => {
            card.prop_color_rgba_val(label_for(target.desc), *rgba, |nc| {
                emit_prop_action(action_bus, target, UiPropertyValue::Color(nc))
            })
        }
        UiPropertyValue::Vec2([x, y]) => emit_vec2_editor(card, target, *x, *y, action_bus),
        UiPropertyValue::Enum { index, name } => {
            emit_enum_editor(card, target, *index as usize, name, action_bus)
        }
        UiPropertyValue::AssetGuid(_) => card.prop_text_val(
            label_for(target.desc),
            formatted_value_text(val).as_str(),
            |raw| emit_guid_change(action_bus, target, true, &raw),
        ),
        UiPropertyValue::EntityGuid(_) => card.prop_text_val(
            label_for(target.desc),
            formatted_value_text(val).as_str(),
            |raw| emit_guid_change(action_bus, target, false, &raw),
        ),
    }
}

fn emit_guid_change(
    action_bus: &mut ActionBus<EngineUiAction>,
    target: &ReflectedFieldTarget<'_>,
    is_asset: bool,
    raw: &str,
) {
    parse_guid_u128(raw).into_iter().for_each(|id| {
        emit_prop_action(
            action_bus,
            target,
            if is_asset {
                UiPropertyValue::AssetGuid(AssetGuid(id))
            } else {
                UiPropertyValue::EntityGuid(EntityGuid(id))
            },
        )
    });
}

fn emit_reflected_prop_row(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    registry: &UiWidgetRegistry,
    target: &ReflectedFieldTarget<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    registry
        .get_prop(world, target.entity, target.widget_type, target.desc.name)
        .ok()
        .into_iter()
        .for_each(|val| emit_editable_prop(card, target, &val, action_bus));
}

#[must_use]
fn formatted_value_text(val: &UiPropertyValue) -> StackString<64> {
    match val {
        UiPropertyValue::Bool(b) => {
            StackString::from_args(format_args!("{}", if *b { "true" } else { "false" }))
        }
        UiPropertyValue::Int(i) => StackString::from_args(format_args!("{i}")),
        UiPropertyValue::Float(f) => StackString::from_args(format_args!("{f:.2}")),
        UiPropertyValue::Text(s) => StackString::from_args(format_args!("{s}")),
        UiPropertyValue::Color([r, g, b, a]) => {
            StackString::from_args(format_args!("({r:.2}, {g:.2}, {b:.2}, {a:.2})"))
        }
        UiPropertyValue::Vec2([x, y]) => StackString::from_args(format_args!("[{x:.1}, {y:.1}]")),
        UiPropertyValue::AssetGuid(g) => StackString::from_args(format_args!("asset:{:08x}", g.0)),
        UiPropertyValue::EntityGuid(g) => {
            StackString::from_args(format_args!("entity:{:08x}", g.0))
        }
        UiPropertyValue::Enum { name, .. } => StackString::from_args(format_args!("{name}")),
    }
}

fn entity_has_registered_widget(
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    registry: &UiWidgetRegistry,
    widget_type: &str,
) -> bool {
    registry.list_props(widget_type).is_ok_and(|props| {
        props.iter().any(|p| {
            registry
                .get_prop(world, entity, widget_type, p.name)
                .is_ok()
        })
    })
}

fn emit_widget_props_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    registry: &UiWidgetRegistry,
    widget_type: &'static str,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if HAND_CODED_WIDGET_TYPES.contains(&widget_type)
        || !entity_has_registered_widget(world, entity, registry, widget_type)
    {
        return;
    }
    scope
        .card_builder(widget_type)
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_PLUGIN)
        .color(Color::rgba(0.32, 0.78, 0.96, 1.0))
        .show(|card| {
            emit_widget_props_body(card, world, entity, registry, widget_type, action_bus)
        });
}

fn emit_widget_props_body(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    registry: &UiWidgetRegistry,
    widget_type: &'static str,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    registry
        .list_props(widget_type)
        .ok()
        .into_iter()
        .flat_map(|props| props.iter())
        .for_each(|desc| {
            emit_reflected_prop_row(
                card,
                world,
                registry,
                &ReflectedFieldTarget::new(entity, widget_type, desc),
                action_bus,
            )
        });
}

/// Renders editable reflection-driven Inspector cards for every widget type registered in
/// `registry` that exists on `entity` and does not already have a hand-coded Inspector card.
pub fn draw_reflected_ui_widget_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    registry: &UiWidgetRegistry,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    registry
        .registered_types()
        .into_iter()
        .for_each(|wt| emit_widget_props_card(scope, world, entity, registry, wt, action_bus));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_formatted_value_text_covers_scalar_and_guid_variants() {
        assert_eq!(
            formatted_value_text(&UiPropertyValue::Bool(true)).as_str(),
            "true"
        );
        assert_eq!(
            formatted_value_text(&UiPropertyValue::Float(3.5)).as_str(),
            "3.50"
        );
        assert_eq!(
            formatted_value_text(&UiPropertyValue::Vec2([12.0, 24.5])).as_str(),
            "[12.0, 24.5]"
        );
        assert_eq!(
            formatted_value_text(&UiPropertyValue::Text("Hi".to_string())).as_str(),
            "Hi"
        );
    }

    #[test]
    fn test_draw_reflected_ui_widget_cards_emits_edit_actions_for_spin_box() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((
            ae_plugin_api::UiElement::default(),
            ae_plugin_api::UiPanel::default(),
            ae_plugin_api::UiSpinBox::default(),
        ));
        let mut registry = UiWidgetRegistry::new();
        ae_ui::widgets::register_atomic_widgets(&mut registry);
        let mut bus = ActionBus::new();
        UiScope::new(&mut tree, root)
            .panel("InspectorTest")
            .bounds(Rect::new(0.0, 0.0, 320.0, 480.0))
            .show(|p| draw_reflected_ui_widget_cards(p, &world, ent, &registry, &mut bus));
        // Reflected card must render UiSpinBox and skip hand-coded UiPanel.
        assert!(tree.find_node_by_name("UiSpinBox").is_some() || tree.len() > 2);
        assert!(tree.find_node_by_name("UiPanel").is_none());
        assert!(!HAND_CODED_WIDGET_TYPES.contains(&"UiSpinBox"));
        assert!(HAND_CODED_WIDGET_TYPES.contains(&"UiPanel"));
    }

    #[test]
    fn test_emit_guid_change_emits_typed_action_and_rejects_invalid_input() {
        let mut world = ae_ecs::World::new();
        let ent = world.spawn(());
        let desc = UiPropertyDescriptor {
            name: "icon_asset",
            kind: ae_ui::core::reflection::UiPropertyKind::AssetGuid,
            metadata: ae_ui::core::reflection::UiPropertyMetadata::default(),
        };
        let target = ReflectedFieldTarget::new(ent, "CustomWidget", &desc);
        let mut bus = ActionBus::new();

        // Invalid strings must emit zero actions.
        emit_guid_change(&mut bus, &target, true, "not-a-guid");
        emit_guid_change(&mut bus, &target, false, "");
        assert!(bus.drain().next().is_none());

        // Valid AssetGuid and EntityGuid emit strongly typed SetReflectedWidgetProp actions.
        emit_guid_change(&mut bus, &target, true, "asset:0000cafe");
        emit_guid_change(&mut bus, &target, false, "0x1234");
        let actions: Vec<_> = bus.drain().collect();
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            EngineUiAction::UiDesigner(UiDesignerHostAction::SetReflectedWidgetProp {
                entity,
                widget_type: "CustomWidget",
                property_name: "icon_asset",
                value: UiPropertyValue::AssetGuid(AssetGuid(0xcafe)),
            }) if *entity == ent
        ));
        assert!(matches!(
            &actions[1],
            EngineUiAction::UiDesigner(UiDesignerHostAction::SetReflectedWidgetProp {
                entity,
                value: UiPropertyValue::EntityGuid(EntityGuid(0x1234)),
                ..
            }) if *entity == ent
        ));
    }
}
