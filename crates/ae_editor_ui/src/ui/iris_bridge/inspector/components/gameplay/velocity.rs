// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Velocity Component Inspector Card
//!
//! Provides a declarative inspector card for 3D linear velocity components (`X`, `Y`, `Z`).

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Renders the declarative Velocity component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates 3D linear velocity coordinate vector scrubbers (X, Y, Z) inside a collapsible
/// Inspector section.
pub fn draw_velocity_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::Velocity>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "VelocityCard",
            "Velocity",
            "Velocity",
            "",
            Color::rgba(0.22, 0.74, 0.98, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_LIGHTNING),
        action_bus,
        |card, v| {
            card.prop_vec3_xyz(
                "Linear",
                (&mut v.x, &mut v.y, &mut v.z),
                0.05,
                Some([0.0, 0.0, 0.0]),
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_velocity_render_and_in_place_mutation() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Velocity {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_velocity_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("Velocity")),
            "Velocity card must tag its options menu"
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(section_menu_tag("Velocity"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_velocity_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("Velocity")),
                "Velocity Remove Component item must be tagged inside menu"
            );
        }

        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| {
                n.role == irisui::core::WidgetRole::NumericInput
                    && n.name
                        .as_deref()
                        .unwrap_or("")
                        .starts_with("NumBox_Linear_")
            })
            .count();
        assert_eq!(
            numeric_pills, 3,
            "Velocity card must create exactly 3 numeric inputs for X, Y, Z"
        );

        // Test in-place mutation
        {
            let v = world.get_mut::<ae_plugin_api::Velocity>(entity).unwrap();
            v.x = 5.5;
            v.y = -4.2;
            v.z = 10.0;
        }

        {
            let v = world.get_copied::<ae_plugin_api::Velocity>(entity).unwrap();
            assert_eq!(v.x, 5.5);
            assert_eq!(v.y, -4.2);
            assert_eq!(v.z, 10.0);
        }
    }

    #[test]
    fn test_draw_velocity_card_direct_structure() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::Velocity {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_velocity_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.has_node_named("VelocityCard"),
            "VelocityCard container must be rendered"
        );
        assert!(
            tree.has_node_named("NumBox_Linear_X"),
            "NumBox_Linear_X must be present"
        );
        assert!(
            tree.has_node_named("NumBox_Linear_Y"),
            "NumBox_Linear_Y must be present"
        );
        assert!(
            tree.has_node_named("NumBox_Linear_Z"),
            "NumBox_Linear_Z must be present"
        );
    }

    #[test]
    fn test_draw_velocity_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn(());
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_velocity_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree.has_node_named("VelocityCard"),
            "VelocityCard must not be rendered when entity lacks Velocity"
        );
    }
}
