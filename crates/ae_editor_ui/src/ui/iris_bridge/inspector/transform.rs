// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Transform Component Inspector Card Builder
//!
//! Renders the 3D Position, Rotation Euler, and Scale axes using high-level
//! declarative [`UiScope`] cards and property row primitives.

use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Renders the `📐 Transform` card declaratively by mutating `Position`, `Rotation`, and `Scale` in-place
/// without intermediate `let` variables or heap allocations.
pub fn draw_transform_card(
    scope: &mut UiScope<'_>,
    pos: &mut ae_plugin_api::Position,
    rot: &mut ae_plugin_api::Rotation,
    scale: &mut ae_plugin_api::Scale,
) {
    scope.card_named("TransformCard", "📐 Transform", |card| {
        card.prop_vec3_xyz(
            "Position",
            (&mut pos.x, &mut pos.y, &mut pos.z),
            0.1,
            Some([0.0, 0.0, 0.0]),
        );

        card.prop_vec3_euler_quat(
            "Rotation",
            (&mut rot.x, &mut rot.y, &mut rot.z, &mut rot.w),
            0.5,
            Some([0.0, 0.0, 0.0]),
        );

        card.prop_vec3_xyz(
            "Scale",
            (&mut scale.x, &mut scale.y, &mut scale.z),
            0.01,
            Some([1.0, 1.0, 1.0]),
        );
    });
}

/// Renders the `📐 Transform` card declaratively from read-only ECS inspection, emitting
/// [`EngineUiAction::ModifyComponent`] during continuous drags and
/// [`EngineUiAction::CommitComponentModify`] upon commit via [`super::component_edit`].
pub fn build_transform_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    world
        .inspect::<ae_plugin_api::Position, _>(entity, |p| {
            world
                .inspect::<ae_plugin_api::Rotation, _>(entity, |r| {
                    world
                        .inspect::<ae_plugin_api::Scale, _>(entity, |s| {
                            scope.edit_snapshot_committed_with(
                                action_bus,
                                scope.tag_for("TransformCard") ^ entity.to_bits().get(),
                                &(*p, *r, *s),
                                |card_scope, _, (dp, dr, ds)| {
                                    draw_transform_card(card_scope, dp, dr, ds);
                                },
                                |bus, (op, or, os), (np, nr, ns)| {
                                    if np != *op {
                                        super::component_edit::emit_component_modify(
                                            entity, "Position", &np, bus,
                                        );
                                    }
                                    if nr != *or {
                                        super::component_edit::emit_component_modify(
                                            entity, "Rotation", &nr, bus,
                                        );
                                    }
                                    if ns != *os {
                                        super::component_edit::emit_component_modify(
                                            entity, "Scale", &ns, bus,
                                        );
                                    }
                                },
                                |bus, (op, or, os), (np, nr, ns)| {
                                    if np != op {
                                        super::component_edit::emit_component_commit(
                                            entity, "Position", &op, &np, bus,
                                        );
                                    }
                                    if nr != or {
                                        super::component_edit::emit_component_commit(
                                            entity, "Rotation", &or, &nr, bus,
                                        );
                                    }
                                    if ns != os {
                                        super::component_edit::emit_component_commit(
                                            entity, "Scale", &os, &ns, bus,
                                        );
                                    }
                                },
                            );
                        })
                        .ok();
                })
                .ok();
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{Name, Position, Rotation, Scale};
    use irisui::widgets::declarative::{property_vec3_axis_tag, property_vec3_reset_tag};

    #[test]
    fn test_declarative_transform_card_structure() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            Name("TestTransformEntity".to_string()),
            Position::new(1.0, 2.0, 3.0),
            Rotation::identity(),
            Scale::one(),
        ));

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        build_transform_card(&mut scope, &world, entity, &mut bus);
        scope.finish_layout(Rect::new(6.0, 10.0, 308.0, 300.0));
        assert!(bus.is_empty(), "Idle frame must emit zero actions");

        // Declarative assertions (zero imperative loop or let boilerplate)
        tree.assert_node_exists("TransformCard");
        assert_eq!(
            tree.assert_node_rect("TransformCard"),
            Rect::new(
                6.0,
                10.0,
                308.0,
                tree.assert_node_rect("TransformCard").height
            )
        );
        assert!(tree.assert_node_rect("TransformCard").height > 100.0);

        tree.assert_widgets(
            &[
                "NumBox_Position_X",
                "NumBox_Position_Y",
                "NumBox_Position_Z",
                "NumBox_Rotation_X",
                "NumBox_Rotation_Y",
                "NumBox_Rotation_Z",
                "NumBox_Scale_X",
                "NumBox_Scale_Y",
                "NumBox_Scale_Z",
            ],
            WidgetRole::NumericInput,
        );

        tree.assert_widgets(
            &["ResetBtn_Position", "ResetBtn_Rotation", "ResetBtn_Scale"],
            WidgetRole::Button,
        );
    }

    #[test]
    fn test_declarative_transform_left_aligned_across_resizes() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            Name("AlignEntity".to_string()),
            Position::new(1.0, 2.0, 3.0),
            Rotation::identity(),
            Scale::one(),
        ));

        // 1. Render in a standard narrow card (308px)
        let mut scope_narrow = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        build_transform_card(&mut scope_narrow, &world, entity, &mut bus);
        scope_narrow.finish_layout(Rect::new(6.0, 10.0, 308.0, 300.0));

        // Verify all 3 rows have identical X coordinates (column aligned) declaratively
        assert_eq!(
            tree.assert_node_rect("NumBox_Position_X").x,
            tree.assert_node_rect("NumBox_Rotation_X").x,
            "Position X and Rotation X must share horizontal start coordinate"
        );
        assert_eq!(
            tree.assert_node_rect("NumBox_Rotation_X").x,
            tree.assert_node_rect("NumBox_Scale_X").x,
            "Rotation X and Scale X must share horizontal start coordinate"
        );

        // Verify inputs are left-aligned
        assert!(
            tree.assert_node_rect("NumBox_Position_X").x < 100.0,
            "Inputs must be left-aligned, found X: {}",
            tree.assert_node_rect("NumBox_Position_X").x
        );

        // 2. Render in a wide card (600px)
        let mut tree_wide = UiTree::new();
        let root_wide = tree_wide.create_root().expect("Root must be created");
        let mut scope_wide = UiScope::new(&mut tree_wide, root_wide);
        build_transform_card(&mut scope_wide, &world, entity, &mut bus);
        scope_wide.finish_layout(Rect::new(6.0, 10.0, 600.0, 300.0));

        // In the wide card, the inputs must REMAIN at the exact same left-aligned X position
        assert_eq!(
            tree_wide.assert_node_rect("NumBox_Position_X").x,
            tree.assert_node_rect("NumBox_Position_X").x,
            "Inputs must not shift to the right when card is widened!"
        );
        assert_eq!(
            tree_wide.assert_node_rect("NumBox_Rotation_X").x,
            tree.assert_node_rect("NumBox_Rotation_X").x,
        );
        assert_eq!(
            tree_wide.assert_node_rect("NumBox_Scale_X").x,
            tree.assert_node_rect("NumBox_Scale_X").x,
        );
    }

    #[test]
    fn test_transform_card_rotation_euler_displays_angles_past_90_degrees() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut world = ae_ecs::World::new();

        let q = irisui::prelude::euler_deg_to_quat_xyzw(-34.0, 120.0, 0.0);
        let entity = world.spawn((
            Name("Dynamic Cube".to_string()),
            Position::new(0.0, 5.0, 0.0),
            Rotation {
                x: q[0],
                y: q[1],
                z: q[2],
                w: q[3],
            },
            Scale::one(),
        ));

        let euler = [-34.0, 120.0, 0.0];
        let rot_tag = {
            let scope = UiScope::new(&mut tree, root);
            scope.tag_for("Rotation")
        };
        tree.event_state.set_cached_euler(rot_tag, euler);

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        build_transform_card(&mut scope, &world, entity, &mut bus);

        tree.assert_node_text("NumText_Rotation_X", "X: -34.0");
        tree.assert_node_text("NumText_Rotation_Y", "Y: 120.0");
        tree.assert_node_text("NumText_Rotation_Z", "Z: 0.0");
    }

    #[test]
    fn test_transform_card_tags_encoded_correctly() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            Name("TagEntity".to_string()),
            Position::new(1.0, 2.0, 3.0),
            Rotation::identity(),
            Scale::one(),
        ));
        let mut scope = UiScope::new(&mut tree, root);
        let pos_base = scope.tag_for("Position");
        let rot_base = scope.tag_for("Rotation");
        let scale_base = scope.tag_for("Scale");
        let mut bus = ActionBus::new();
        build_transform_card(&mut scope, &world, entity, &mut bus);

        let pairs = [
            ("NumBox_Position_X", property_vec3_axis_tag(pos_base, 0)),
            ("NumBox_Position_Y", property_vec3_axis_tag(pos_base, 1)),
            ("NumBox_Position_Z", property_vec3_axis_tag(pos_base, 2)),
            ("NumBox_Rotation_X", property_vec3_axis_tag(rot_base, 0)),
            ("NumBox_Rotation_Y", property_vec3_axis_tag(rot_base, 1)),
            ("NumBox_Rotation_Z", property_vec3_axis_tag(rot_base, 2)),
            ("NumBox_Scale_X", property_vec3_axis_tag(scale_base, 0)),
            ("NumBox_Scale_Y", property_vec3_axis_tag(scale_base, 1)),
            ("NumBox_Scale_Z", property_vec3_axis_tag(scale_base, 2)),
        ];

        for (name, expected_tag) in pairs {
            let node = tree.assert_node(name, WidgetRole::NumericInput);
            assert_eq!(
                node.tag, expected_tag,
                "Tag for {} must match property_vec3_axis_tag",
                name
            );
        }

        assert_eq!(
            tree.assert_node("ResetBtn_Position", WidgetRole::Button)
                .tag,
            property_vec3_reset_tag(pos_base)
        );
        assert_eq!(
            tree.assert_node("ResetBtn_Rotation", WidgetRole::Button)
                .tag,
            property_vec3_reset_tag(rot_base)
        );
        assert_eq!(
            tree.assert_node("ResetBtn_Scale", WidgetRole::Button).tag,
            property_vec3_reset_tag(scale_base)
        );
    }

    #[test]
    fn test_transform_in_place_mutation_on_reset() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");

        let pos_base = {
            let scope = UiScope::new(&mut tree, root);
            scope.tag_for("Position")
        };
        tree.event_state.frame_clicked_tag = Some(property_vec3_reset_tag(pos_base));

        let mut pos = Position::new(5.0, 10.0, 15.0);
        let mut rot = Rotation::identity();
        let mut scale = Scale::one();

        let mut scope = UiScope::new(&mut tree, root);
        draw_transform_card(&mut scope, &mut pos, &mut rot, &mut scale);

        assert_eq!(pos, Position::new(0.0, 0.0, 0.0));
    }

    #[test]
    fn test_transform_rotation_and_scale_reset_in_place() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");

        let (rot_base, scale_base) = {
            let scope = UiScope::new(&mut tree, root);
            (scope.tag_for("Rotation"), scope.tag_for("Scale"))
        };

        let q = irisui::prelude::euler_deg_to_quat_xyzw(30.0, 45.0, 60.0);
        let mut pos = Position::zero();
        let mut rot = Rotation {
            x: q[0],
            y: q[1],
            z: q[2],
            w: q[3],
        };
        let mut scale = Scale::new(2.0, 3.0, 4.0);

        tree.event_state.frame_clicked_tag = Some(property_vec3_reset_tag(rot_base));
        draw_transform_card(
            &mut UiScope::new(&mut tree, root),
            &mut pos,
            &mut rot,
            &mut scale,
        );
        assert_eq!(rot, Rotation::identity());
        assert_eq!(tree.event_state.cached_euler, Some((rot_base, [0.0; 3])));

        tree.event_state.frame_clicked_tag = Some(property_vec3_reset_tag(scale_base));
        draw_transform_card(
            &mut UiScope::new(&mut tree, root),
            &mut pos,
            &mut rot,
            &mut scale,
        );
        assert_eq!(scale, Scale::one());
    }
}
