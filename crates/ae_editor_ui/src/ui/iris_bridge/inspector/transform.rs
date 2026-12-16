// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Transform Component Inspector Card Builder
//!
//! Renders the 3D Position, Rotation Euler, and Scale axes using high-level
//! declarative [`UiScope`] cards and property row primitives.

use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Intermediate 2D-only Transform draft binding planar `Position`, Z-axis rotation angle, and `Scale`.
///
/// Preserves existing `Position.z` and `Scale.z` when applying edits back onto 3D ECS components.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Transform2DDraft {
    pos: [f32; 2],
    angle_deg: f32,
    scale: [f32; 2],
}

#[inline]
fn quat_to_z_deg(rot: &ae_plugin_api::Rotation) -> f32 {
    if rot.z.is_finite() && rot.w.is_finite() {
        (2.0 * rot.z.atan2(rot.w)).to_degrees()
    } else {
        0.0
    }
}

#[inline]
fn z_deg_to_quat(angle_deg: f32) -> ae_plugin_api::Rotation {
    ae_plugin_api::Rotation {
        x: 0.0,
        y: 0.0,
        z: ((if angle_deg.is_finite() {
            angle_deg
        } else {
            0.0
        })
        .to_radians()
            * 0.5)
            .sin(),
        w: ((if angle_deg.is_finite() {
            angle_deg
        } else {
            0.0
        })
        .to_radians()
            * 0.5)
            .cos(),
    }
}

impl Transform2DDraft {
    #[inline]
    fn from_ecs(
        pos: &ae_plugin_api::Position,
        rot: &ae_plugin_api::Rotation,
        scale: &ae_plugin_api::Scale,
    ) -> Self {
        Self {
            pos: [pos.x, pos.y],
            angle_deg: quat_to_z_deg(rot),
            scale: [scale.x, scale.y],
        }
    }

    #[inline]
    fn to_position(self, z: f32) -> ae_plugin_api::Position {
        ae_plugin_api::Position::new(self.pos[0], self.pos[1], z)
    }

    #[inline]
    fn to_rotation(self) -> ae_plugin_api::Rotation {
        z_deg_to_quat(self.angle_deg)
    }

    #[inline]
    fn to_scale(self, z: f32) -> ae_plugin_api::Scale {
        ae_plugin_api::Scale::new(self.scale[0], self.scale[1], z)
    }
}

fn draw_transform_2d_fields(scope: &mut UiScope<'_>, draft: &mut Transform2DDraft) {
    super::fields::prop_vec2_xy(scope, "Position", &mut draft.pos, 0.1);
    super::fields::prop_f32(
        scope,
        "Rotation (deg)",
        &mut draft.angle_deg,
        -3600.0..=3600.0,
        0.5,
    );
    super::fields::prop_vec2_xy(scope, "Scale", &mut draft.scale, 0.01);
}

fn draw_transform_3d_fields(
    scope: &mut UiScope<'_>,
    pos: &mut ae_plugin_api::Position,
    rot: &mut ae_plugin_api::Rotation,
    scale: &mut ae_plugin_api::Scale,
) {
    scope.prop_vec3_xyz(
        "Position",
        (&mut pos.x, &mut pos.y, &mut pos.z),
        0.1,
        Some([0.0, 0.0, 0.0]),
    );
    scope.prop_vec3_euler_quat(
        "Rotation",
        (&mut rot.x, &mut rot.y, &mut rot.z, &mut rot.w),
        0.5,
        Some([0.0, 0.0, 0.0]),
    );
    scope.prop_vec3_xyz(
        "Scale",
        (&mut scale.x, &mut scale.y, &mut scale.z),
        0.01,
        Some([1.0, 1.0, 1.0]),
    );
}

/// Renders the `📐 Transform` card declaratively by mutating `Position`, `Rotation`, and `Scale` in-place
/// without intermediate `let` variables or heap allocations.
pub fn draw_transform_card(
    scope: &mut UiScope<'_>,
    pos: &mut ae_plugin_api::Position,
    rot: &mut ae_plugin_api::Rotation,
    scale: &mut ae_plugin_api::Scale,
) {
    super::section::draw_component_section(
        scope,
        super::section::SectionDesc::new(
            "TransformCard",
            "Transform",
            "Transform",
            "📐",
            Color::rgba(0.32, 0.85, 0.78, 1.0),
        )
        .removable(false)
        .resettable(false),
        |body| draw_transform_3d_fields(body, pos, rot, scale),
        noop_reset,
    );
}

#[inline]
const fn noop_reset() {}

/// Renders the `📐 Transform` card declaratively from read-only ECS inspection, emitting
/// [`EngineUiAction::ModifyComponent`] during continuous drags and
/// [`EngineUiAction::CommitComponentModify`] upon commit via [`super::component_edit`].
///
/// When `is_2d_mode` is `true`, exposes only planar 2D `Position (X/Y)`, Z-axis `Rotation (deg)`,
/// and planar `Scale (X/Y)` while leaving `Z` depth/scale values intact.
pub fn build_transform_card_for_mode(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if is_2d_mode {
        build_transform_2d_card(scope, world, entity, action_bus);
    } else {
        build_transform_card(scope, world, entity, action_bus);
    }
}

fn build_transform_2d_card(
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
                            super::section::draw_component_section_with(
                                scope,
                                action_bus,
                                super::section::SectionDesc::new(
                                    "TransformCard",
                                    "Transform",
                                    "Transform",
                                    "📐",
                                    Color::rgba(0.32, 0.85, 0.78, 1.0),
                                )
                                .removable(false),
                                |body, bus| {
                                    edit_transform_2d_snapshot(body, entity, p, r, s, bus);
                                },
                                |bus| emit_transform_reset(entity, p, r, s, true, bus),
                            );
                        })
                        .ok();
                })
                .ok();
        })
        .ok();
}

fn edit_transform_2d_snapshot(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    p: &ae_plugin_api::Position,
    r: &ae_plugin_api::Rotation,
    s: &ae_plugin_api::Scale,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.edit_snapshot_committed_with(
        action_bus,
        scope.tag_for("TransformCard") ^ entity.to_bits().get(),
        &(*p, *r, *s, Transform2DDraft::from_ecs(p, r, s)),
        |card_scope, _, (_, _, _, draft)| {
            draw_transform_2d_fields(card_scope, draft);
        },
        |bus, (op, _or, _os, orig_d), (_, _, os_ref, new_d)| {
            if new_d.pos != orig_d.pos {
                super::component_edit::emit_component_modify(
                    entity,
                    "Position",
                    &new_d.to_position(op.z),
                    bus,
                );
            }
            if (new_d.angle_deg - orig_d.angle_deg).abs() > 1e-4 {
                super::component_edit::emit_component_modify(
                    entity,
                    "Rotation",
                    &new_d.to_rotation(),
                    bus,
                );
            }
            if new_d.scale != orig_d.scale {
                super::component_edit::emit_component_modify(
                    entity,
                    "Scale",
                    &new_d.to_scale(os_ref.z),
                    bus,
                );
            }
        },
        |bus, (op, or, os, orig_d), (_, _, _, new_d)| {
            if new_d.pos != orig_d.pos {
                super::component_edit::emit_component_commit(
                    entity,
                    "Position",
                    &op,
                    &new_d.to_position(op.z),
                    bus,
                );
            }
            if (new_d.angle_deg - orig_d.angle_deg).abs() > 1e-4 {
                super::component_edit::emit_component_commit(
                    entity,
                    "Rotation",
                    &or,
                    &new_d.to_rotation(),
                    bus,
                );
            }
            if new_d.scale != orig_d.scale {
                super::component_edit::emit_component_commit(
                    entity,
                    "Scale",
                    &os,
                    &new_d.to_scale(os.z),
                    bus,
                );
            }
        },
    );
}

fn emit_transform_reset(
    entity: ae_ecs::Entity,
    p: &ae_plugin_api::Position,
    r: &ae_plugin_api::Rotation,
    s: &ae_plugin_api::Scale,
    preserve_z: bool,
    bus: &mut ActionBus<EngineUiAction>,
) {
    super::component_edit::emit_component_commit(
        entity,
        "Position",
        p,
        &ae_plugin_api::Position::new(0.0, 0.0, if preserve_z { p.z } else { 0.0 }),
        bus,
    );
    super::component_edit::emit_component_commit(
        entity,
        "Rotation",
        r,
        &ae_plugin_api::Rotation::identity(),
        bus,
    );
    super::component_edit::emit_component_commit(
        entity,
        "Scale",
        s,
        &ae_plugin_api::Scale::new(1.0, 1.0, if preserve_z { s.z } else { 1.0 }),
        bus,
    );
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
                            super::section::draw_component_section_with(
                                scope,
                                action_bus,
                                super::section::SectionDesc::new(
                                    "TransformCard",
                                    "Transform",
                                    "Transform",
                                    "📐",
                                    Color::rgba(0.32, 0.85, 0.78, 1.0),
                                )
                                .removable(false),
                                |body, bus| edit_transform_3d_snapshot(body, entity, p, r, s, bus),
                                |bus| emit_transform_reset(entity, p, r, s, false, bus),
                            );
                        })
                        .ok();
                })
                .ok();
        })
        .ok();
}

fn edit_transform_3d_snapshot(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    p: &ae_plugin_api::Position,
    r: &ae_plugin_api::Rotation,
    s: &ae_plugin_api::Scale,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.edit_snapshot_committed_with(
        action_bus,
        scope.tag_for("TransformCard") ^ entity.to_bits().get(),
        &(*p, *r, *s),
        |card_scope, _, (dp, dr, ds)| {
            draw_transform_3d_fields(card_scope, dp, dr, ds);
        },
        |bus, (op, or, os), (np, nr, ns)| {
            if np != *op {
                super::component_edit::emit_component_modify(entity, "Position", &np, bus);
            }
            if nr != *or {
                super::component_edit::emit_component_modify(entity, "Rotation", &nr, bus);
            }
            if ns != *os {
                super::component_edit::emit_component_modify(entity, "Scale", &ns, bus);
            }
        },
        |bus, (op, or, os), (np, nr, ns)| {
            if np != op {
                super::component_edit::emit_component_commit(entity, "Position", &op, &np, bus);
            }
            if nr != or {
                super::component_edit::emit_component_commit(entity, "Rotation", &or, &nr, bus);
            }
            if ns != os {
                super::component_edit::emit_component_commit(entity, "Scale", &os, &ns, bus);
            }
        },
    );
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

    #[test]
    fn test_build_transform_2d_card_renders_only_planar_axes_and_handles_nan_rot() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((
            Position::new(4.0, -2.0, -1.0),
            Rotation {
                x: 0.0,
                y: 0.0,
                z: f32::NAN,
                w: 1.0,
            },
            Scale::new(2.0, 3.0, 1.0),
        ));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        build_transform_card_for_mode(&mut scope, &world, entity, true, &mut bus);
        assert!(tree.has_node_named("TransformCard"));
        assert!(tree.has_node_named("NumBox_Position_X"));
        assert!(tree.has_node_named("NumBox_Position_Y"));
        assert!(!tree.has_node_named("NumBox_Position_Z"));
        assert!(!tree.has_node_named("NumBox_Rotation_X"));
        assert!(!tree.has_node_named("NumBox_Rotation_Y"));
        assert!(!tree.has_node_named("NumBox_Rotation_Z"));
        assert!(tree.has_node_named("NumBox_Scale_X"));
        assert!(tree.has_node_named("NumBox_Scale_Y"));
        assert!(!tree.has_node_named("NumBox_Scale_Z"));
    }
}
