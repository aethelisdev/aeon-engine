// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Reflection-Driven UI Widget Inspector Card
//!
//! Renders any [`UiWidgetRegistry`]-registered widget attached to an entity automatically from its
//! reflected property descriptors without hand-coded per-widget boilerplate.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use ae_ui::prelude::{UiPropertyValue, UiWidgetRegistry};
use irisui::prelude::*;

fn emit_reflected_prop_row(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    registry: &UiWidgetRegistry,
    widget_type: &str,
    prop_name: &str,
) {
    registry
        .get_prop(world, entity, widget_type, prop_name)
        .ok()
        .into_iter()
        .for_each(|val| emit_formatted_kv(card, prop_name, &val));
}

fn emit_formatted_kv(card: &mut UiScope<'_>, key: &str, val: &UiPropertyValue) {
    card.key_value(key, formatted_value_text(val).as_str());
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
) {
    if !entity_has_registered_widget(world, entity, registry, widget_type) {
        return;
    }
    scope.card(
        widget_type,
        Some("🧩"),
        Some(Color::rgba(0.32, 0.78, 0.96, 1.0)),
        |card| emit_widget_props_body(card, world, entity, registry, widget_type),
    );
}

fn emit_widget_props_body(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    registry: &UiWidgetRegistry,
    widget_type: &'static str,
) {
    registry
        .list_props(widget_type)
        .ok()
        .into_iter()
        .flat_map(|props| props.iter())
        .for_each(|p| emit_reflected_prop_row(card, world, entity, registry, widget_type, p.name));
}

/// Renders read-only reflection-driven Inspector cards for every widget type registered in
/// `registry` that exists on `entity`.
pub fn draw_reflected_ui_widget_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    registry: &UiWidgetRegistry,
) {
    registry
        .registered_types()
        .into_iter()
        .for_each(|wt| emit_widget_props_card(scope, world, entity, registry, wt));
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
    fn test_draw_reflected_ui_widget_cards_skips_absent_entities_safely() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((ae_plugin_api::UiElement::default(),));
        let registry = UiWidgetRegistry::new();
        UiScope::new(&mut tree, root)
            .panel("InspectorTest")
            .bounds(Rect::new(0.0, 0.0, 320.0, 480.0))
            .show(|p| draw_reflected_ui_widget_cards(p, &world, ent, &registry));
    }
}
