// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Character Action Component Inspector Card
//!
//! Provides a declarative inspector card for configuring action speed, range, and cooldown times.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

fn draw_character_action_projectile_fields(
    card: &mut UiScope<'_>,
    a: &mut ae_plugin_api::CharacterAction,
) {
    fields::prop_bool(card, "Spawn Projectile", &mut a.spawn_projectile);
    fields::prop_f32(
        card,
        "Proj Radius",
        &mut a.projectile_radius,
        0.01..=50.0,
        0.02,
    );
    fields::prop_f32(
        card,
        "Proj Lifetime",
        &mut a.projectile_lifetime,
        0.05..=60.0,
        0.1,
    );
    fields::prop_f32(
        card,
        "Proj Gravity",
        &mut a.projectile_gravity_scale,
        -10.0..=10.0,
        0.1,
    );
}

fn draw_character_action_body(card: &mut UiScope<'_>, a: &mut ae_plugin_api::CharacterAction) {
    fields::prop_f32(card, "Projectile Speed", &mut a.speed, 0.0..=10_000.0, 0.5);
    fields::prop_f32(card, "Cooldown", &mut a.cooldown, 0.0..=3_600.0, 0.05);
    fields::prop_f32(card, "Max Range", &mut a.max_range, 0.0..=10_000.0, 1.0);
    fields::prop_f32(card, "Damage", &mut a.damage, 0.0..=10_000.0, 1.0);
    fields::prop_f32(card, "Impulse", &mut a.impulse, 0.0..=1_000.0, 0.5);
    fields::prop_vec3(card, "Origin Offset", &mut a.origin_offset, 0.05, None);
    fields::prop_vec3(card, "Local Axis", &mut a.axis, 0.05, None);
    fields::prop_bool(card, "Use Camera Aim", &mut a.use_camera_aim);
    fields::sub_foldout(
        card,
        "char_action_proj",
        "Projectile Settings",
        true,
        |proj| draw_character_action_projectile_fields(proj, a),
    );
}

/// Renders the declarative Character Action component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates speed/range, cooldown, and collapsible projectile settings inside an Inspector
/// section.
pub fn draw_character_action_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::CharacterAction>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "CharacterActionCard",
            "CharacterAction",
            "CharacterAction",
            "💨",
            Color::rgba(0.68, 0.40, 0.96, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_WIND),
        action_bus,
        draw_character_action_body,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_character_action_render_and_in_place_mutation() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::CharacterAction::new(),));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_character_action_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("CharacterAction")),
            "CharacterAction card must tag its options menu"
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(section_menu_tag("CharacterAction"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_character_action_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("CharacterAction")),
                "CharacterAction Remove Component item must be tagged inside menu"
            );
        }

        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 8,
            "CharacterAction card must emit 8 numeric pills"
        );

        // Test in-place mutation
        {
            let a = world
                .get_mut::<ae_plugin_api::CharacterAction>(entity)
                .unwrap();
            a.speed = 120.0;
            a.cooldown = 1.5;
        }

        {
            let a = world
                .get_copied::<ae_plugin_api::CharacterAction>(entity)
                .unwrap();
            assert_eq!(a.speed, 120.0);
            assert_eq!(a.cooldown, 1.5);
        }
    }

    #[test]
    fn test_draw_character_action_card_direct_structure() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::CharacterAction::default(),));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_character_action_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.has_node_named("CharacterActionCard"),
            "CharacterActionCard container must be rendered"
        );
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 8,
            "draw_character_action_card must render 8 NumericDrag widgets"
        );
    }

    #[test]
    fn test_draw_character_action_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_character_action_card(&mut scope, &world, entity, &mut bus);

        assert_eq!(
            tree.len(),
            1,
            "CharacterAction card must safely do nothing when component missing"
        );
    }
}
