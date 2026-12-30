// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Moving Platform Component Inspector Card
//!
//! Provides a declarative inspector card for waypoint-driven moving platforms.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Renders the declarative Moving Platform component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates speed scrubber and target waypoint position 3D vector inside a collapsible Inspector
/// section.
pub fn draw_moving_platform_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::MovingPlatform>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "MovingPlatformCard",
            "MovingPlatform",
            "Moving Platform",
            "🚡",
            Color::rgba(0.70, 0.50, 1.0, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_PLATFORM),
        action_bus,
        |card, plat| {
            fields::prop_f32(card, "Speed (m/s)", &mut plat.speed, 0.0..=100.0, 0.1);
            fields::prop_vec3(card, "Target Pos", &mut plat.target_position, 0.1, None);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_moving_platform_render_tag() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::MovingPlatform::default(),));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_moving_platform_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("MovingPlatform"))
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(section_menu_tag("MovingPlatform"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_moving_platform_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("MovingPlatform"))
            );
        }

        let has_speed = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("NumBox_Target Pos_X"));
        assert!(has_speed, "MovingPlatform must render target pos X box");
    }

    #[test]
    fn test_draw_moving_platform_card_direct_structure() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::MovingPlatform::default(),));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_moving_platform_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.has_node_named("MovingPlatformCard"),
            "MovingPlatformCard container must be rendered"
        );
        assert!(
            tree.has_node_named("NumBox_Target Pos_X"),
            "NumBox_Target Pos_X must be present"
        );
    }

    #[test]
    fn test_draw_moving_platform_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_moving_platform_card(&mut scope, &world, entity, &mut bus);

        assert_eq!(
            tree.len(),
            1,
            "MovingPlatform card must safely do nothing when component missing"
        );
    }
}
