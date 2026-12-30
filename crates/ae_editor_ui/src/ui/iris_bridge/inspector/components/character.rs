// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Character and Player Component Inspector Cards
//!
//! Provides handlers for `🚶 Kinematic Character Controller` and `🎮 PlayerTag`.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::{SectionDesc, draw_readonly_component_section};
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[inline]
const fn grounded_label(is_grounded: bool) -> &'static str {
    if is_grounded { "Grounded" } else { "In Air" }
}

#[inline]
fn grounded_color(theme: Theme, is_grounded: bool) -> Color {
    if is_grounded {
        theme.success
    } else {
        theme.warning
    }
}

#[inline]
const fn movement_mode_to_index(mode: ae_plugin_api::CharacterMovementMode) -> usize {
    match mode {
        ae_plugin_api::CharacterMovementMode::CameraRelative3D => 0,
        ae_plugin_api::CharacterMovementMode::Planar2D => 1,
        ae_plugin_api::CharacterMovementMode::SideScroller2D => 2,
        ae_plugin_api::CharacterMovementMode::Manual => 3,
    }
}

#[inline]
const fn index_to_movement_mode(index: usize) -> ae_plugin_api::CharacterMovementMode {
    match index {
        1 => ae_plugin_api::CharacterMovementMode::Planar2D,
        2 => ae_plugin_api::CharacterMovementMode::SideScroller2D,
        3 => ae_plugin_api::CharacterMovementMode::Manual,
        _ => ae_plugin_api::CharacterMovementMode::CameraRelative3D,
    }
}

fn draw_kcc_locomotion(scope: &mut UiScope<'_>, c: &mut ae_plugin_api::CharacterController) {
    fields::prop_f32(
        scope,
        "Max Slope Angle",
        &mut c.max_slope_climb_angle,
        0.0..=89.9,
        0.5,
    );
    fields::prop_f32(scope, "Step Height", &mut c.step_height, 0.0..=100.0, 0.02);
    fields::prop_f32(scope, "Walk Speed", &mut c.walk_speed, 0.0..=500.0, 0.1);
    fields::prop_f32(scope, "Sprint Speed", &mut c.sprint_speed, 0.0..=500.0, 0.1);
    fields::prop_f32(scope, "Jump Speed", &mut c.jump_speed, 0.0..=500.0, 0.1);
    fields::prop_f32(scope, "Gravity", &mut c.gravity, 0.0..=500.0, 0.25);
    fields::prop_bool(scope, "Rotate To Move", &mut c.rotate_to_movement);
}

fn draw_character_controller_body(
    card: &mut UiScope<'_>,
    c: &mut ae_plugin_api::CharacterController,
) {
    fields::prop_combobox(
        card,
        "Mode",
        movement_mode_to_index(c.movement_mode),
        &[
            "3D Camera Relative",
            "2D Planar",
            "2D Side Scroller",
            "Manual (Script)",
        ],
        &mut c.movement_mode,
        index_to_movement_mode,
    );
    fields::prop_f32(card, "Height", &mut c.height, 0.05..=1_000.0, 0.05);
    fields::prop_f32(card, "Radius", &mut c.radius, 0.01..=500.0, 0.02);
    fields::prop_f32(card, "Center Y", &mut c.center_y, -1_000.0..=1_000.0, 0.05);
    fields::sub_foldout(card, "kcc3d_loco", "Locomotion & Slopes", true, |loco| {
        draw_kcc_locomotion(loco, c);
    });
    card.status_pill(
        "GroundedStatusPill",
        "GroundedStatusText",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SHIELD)),
        grounded_label(c.is_grounded),
        grounded_color(card.theme(), c.is_grounded),
    );
}

/// Renders the declarative Kinematic Character Controller component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates capsule dimensions, movement mode, collapsible locomotion/slope settings,
/// and grounded status indicator with aligned field columns.
pub fn draw_character_controller_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::CharacterController>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "CharacterControllerCard",
            "CharacterController",
            "Kinematic Character Controller",
            "🚶",
            Color::rgba(0.96, 0.30, 0.65, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_RUNNER),
        action_bus,
        draw_character_controller_body,
    );
}

/// Renders the declarative PlayerTag component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Indicates active player designation for gameplay logic and camera tracking.
pub fn draw_player_tag_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    _action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_readonly_component_section::<ae_plugin_api::PlayerTag>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "PlayerTagCard",
            "PlayerTag",
            "PlayerTag",
            "",
            Color::rgba(0.96, 0.62, 0.15, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_USER),
        |card, _tag| {
            card.label_desc(
                "PlayerTagDesc",
                "Designates this entity as the active Player target.",
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_player_tag_declarative_render() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::PlayerTag,));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_player_tag_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("PlayerTag")),
            "PlayerTag card must tag its section options menu"
        );
        tree.set_popup_tag_active(section_menu_tag("PlayerTag"), true);
        let mut menu_scope = UiScope::new(&mut tree, root);
        draw_player_tag_card(&mut menu_scope, &world, entity, &mut bus);

        let del_tag = UiScope::action_tag("PlayerTag");
        assert!(
            tree.iter().any(|(_, n)| n.tag == del_tag),
            "PlayerTag card must tag Remove Component inside options menu"
        );
    }

    #[test]
    fn test_draw_player_tag_card_direct_structure() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::PlayerTag,));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_player_tag_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.has_node_named("PlayerTagCard"),
            "PlayerTagCard container must be rendered"
        );
        assert!(
            tree.has_node_named("PlayerTagDesc"),
            "PlayerTagDesc label must be present"
        );
    }

    #[test]
    fn test_draw_player_tag_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn(());
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_player_tag_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree.has_node_named("PlayerTagCard"),
            "PlayerTagCard must not be rendered when entity lacks PlayerTag"
        );
    }

    #[test]
    fn test_character_controller_declarative_render_and_grounded_status() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::CharacterController {
            height: 2.0,
            radius: 0.5,
            center_y: 0.1,
            max_slope_climb_angle: 40.0,
            step_height: 0.25,
            is_grounded: true,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_character_controller_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("CharacterController")),
            "CharacterController card must tag its section options menu"
        );
        tree.set_popup_tag_active(section_menu_tag("CharacterController"), true);
        let mut menu_scope = UiScope::new(&mut tree, root);
        draw_character_controller_card(&mut menu_scope, &world, entity, &mut bus);

        let del_tag = UiScope::action_tag("CharacterController");
        assert!(
            tree.iter().any(|(_, n)| n.tag == del_tag),
            "CharacterController card must tag Remove Component inside options menu"
        );

        let has_grounded_text = tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("Grounded"));
        assert!(
            has_grounded_text,
            "CharacterController must display 'Grounded' text when is_grounded is true"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.texture_uv == Some(crate::ui::iris_bridge::icons::ICON_SHIELD)),
            "CharacterController grounded pill must render ICON_SHIELD"
        );

        // Verify initial state
        {
            let c = world
                .get_copied::<ae_plugin_api::CharacterController>(entity)
                .unwrap();
            assert_eq!(c.height, 2.0);
            assert_eq!(c.radius, 0.5);
            assert_eq!(c.center_y, 0.1);
            assert_eq!(c.max_slope_climb_angle, 40.0);
            assert_eq!(c.step_height, 0.25);
            assert!(c.is_grounded);
        }

        // Test in-place mutation of fields
        {
            let c = world
                .get_mut::<ae_plugin_api::CharacterController>(entity)
                .unwrap();
            c.height = 1.75;
            c.radius = 0.35;
            c.center_y = -0.05;
            c.max_slope_climb_angle = 50.0;
            c.step_height = 0.40;
            c.is_grounded = false;
        }

        // Verify mutation reflected in ECS world
        {
            let c = world
                .get_copied::<ae_plugin_api::CharacterController>(entity)
                .unwrap();
            assert_eq!(c.height, 1.75);
            assert_eq!(c.radius, 0.35);
            assert_eq!(c.center_y, -0.05);
            assert_eq!(c.max_slope_climb_angle, 50.0);
            assert_eq!(c.step_height, 0.40);
            assert!(!c.is_grounded);
        }
    }

    #[test]
    fn test_draw_character_controller_card_in_air_state() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::CharacterController {
            height: 1.80,
            radius: 0.40,
            center_y: 0.0,
            max_slope_climb_angle: 45.0,
            step_height: 0.30,
            is_grounded: false,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_character_controller_card(&mut scope, &world, entity, &mut bus);

        let has_in_air = tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("In Air"));
        assert!(
            has_in_air,
            "draw_character_controller_card must render 'In Air' when is_grounded is false"
        );

        let has_card = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("CharacterControllerCard"));
        assert!(has_card, "CharacterControllerCard must be rendered");
    }

    #[test]
    fn test_draw_character_controller_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn(());
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_character_controller_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree.has_node_named("CharacterControllerCard"),
            "CharacterControllerCard must not be rendered when entity lacks component"
        );
    }
}
