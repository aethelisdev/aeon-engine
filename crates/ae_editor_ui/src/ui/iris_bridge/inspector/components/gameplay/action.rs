// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Character Action Component Inspector Card
//!
//! Provides a declarative inspector card for configuring action speed, range, and cooldown times.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_with;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Renders the declarative Character Action component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates speed/range and cooldown numeric scrubbers with zero intermediate variable plumbing.
pub fn draw_character_action_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_with::<ae_plugin_api::CharacterAction>(
        scope,
        world,
        entity,
        "CharacterAction",
        action_bus,
        |s, a| {
            s.card_panel("CharacterActionCard", |card| {
                card.card_header_desc(UiScope::comp_card_desc(
                    "CharacterAction",
                    "CharacterAction",
                    "💨",
                    Color::rgba(0.68, 0.40, 0.96, 1.0),
                ));
                card.prop_f32("Projectile Speed:", &mut a.speed, 0.0..=10_000.0, 0.5);
                card.prop_f32("Cooldown:", &mut a.cooldown, 0.0..=3_600.0, 0.05);
                card.prop_f32("Max Range:", &mut a.max_range, 0.0..=10_000.0, 1.0);
                card.prop_f32("Damage:", &mut a.damage, 0.0..=10_000.0, 1.0);
                card.prop_f32("Impulse:", &mut a.impulse, 0.0..=1_000.0, 0.5);
                card.prop_vec3("Origin Offset:", &mut a.origin_offset, 0.05, None);
                card.prop_vec3("Local Axis:", &mut a.axis, 0.05, None);
                card.prop_checkbox("Use Camera Aim", &mut a.use_camera_aim);
                card.prop_checkbox("Spawn Projectile", &mut a.spawn_projectile);
                card.prop_f32("Proj Radius:", &mut a.projectile_radius, 0.01..=50.0, 0.02);
                card.prop_f32(
                    "Proj Lifetime:",
                    &mut a.projectile_lifetime,
                    0.05..=60.0,
                    0.1,
                );
                card.prop_f32(
                    "Proj Gravity:",
                    &mut a.projectile_gravity_scale,
                    -10.0..=10.0,
                    0.1,
                );
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_character_action_render_and_in_place_mutation() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::CharacterAction::new(),));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_character_action_card(&mut scope, &world, entity, &mut bus);

        let del_tag = UiScope::action_tag("CharacterAction");
        assert!(
            tree.iter().any(|(_, n)| n.tag == del_tag),
            "CharacterAction card must tag delete button with semantic delete tag"
        );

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
