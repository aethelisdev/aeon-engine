// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure planar `Vec2` 2D gizmo viewport interaction: zoom-invariant sizing, hover picking,
//! snapping drag mutation (`W`/`E`/`R`), and multi-selection Undo/Redo capture.

use super::physics_2d_handles::screen_to_world_2d_z0;
use crate::editor_state::EditorState;
use ae_gizmos::{ActiveAxis2D, Gizmo2D, Gizmo2DDelta, Gizmo2DScreenMetrics};
use ae_plugin_api::{Position, Rotation, Scale};
use cgmath::{Quaternion, Rad, Rotation3, SquareMatrix, Vector3, Vector4};

/// Resolves zoom-adaptive [`Gizmo2DScreenMetrics`] for the primary selected entity.
#[must_use]
pub fn metrics_for_primary_entity(
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    camera: &ae_camera::Camera,
    viewport_height_px: f32,
) -> Option<Gizmo2DScreenMetrics> {
    let pos = ae_transform::world_translation_for_entity(world, entity)?;
    Some(Gizmo2DScreenMetrics::from_viewport(
        [pos.x, pos.y],
        camera.ortho_scale,
        viewport_height_px,
    ))
}

#[inline]
fn entity_z_angle_rad(world: &ae_ecs::World, entity: ae_ecs::Entity) -> f32 {
    world
        .inspect::<Rotation, _>(entity, |r| {
            if r.z.is_finite() && r.w.is_finite() {
                2.0 * r.z.atan2(r.w)
            } else {
                0.0
            }
        })
        .unwrap_or(0.0)
}

/// Captures pre-drag ECS snapshots and initial transforms for all currently selected entities.
pub(super) fn capture_selected_start_transforms(editor: &mut EditorState, world: &ae_ecs::World) {
    editor.current_edit_snapshots.clear();
    editor.multi_start_positions.clear();
    editor.multi_start_scales.clear();
    editor.multi_start_rotations.clear();

    for &ent in &editor.selected_entities {
        editor.current_edit_snapshots.insert(
            ent,
            crate::undo_redo::EntitySnapshot::capture_with_registry(
                world,
                ent,
                editor.component_registry,
            ),
        );
        if let Ok(p) = world.get_copied::<Position>(ent) {
            editor
                .multi_start_positions
                .insert(ent, Vector3::new(p.x, p.y, p.z));
        }
        if let Ok(r) = world.get_copied::<Rotation>(ent) {
            editor
                .multi_start_rotations
                .insert(ent, Quaternion::new(r.w, r.x, r.y, r.z));
        }
        if let Ok(s) = world.get_copied::<Scale>(ent) {
            editor
                .multi_start_scales
                .insert(ent, Vector3::new(s.x, s.y, s.z));
        }
    }
}

/// Updates hovered 2D gizmo handle under `(local_mx, local_my)`.
pub fn update_gizmo_2d_hover(
    editor: &EditorState,
    camera: &ae_camera::Camera,
    gizmo_2d: &mut Gizmo2D,
    world: &ae_ecs::World,
    viewport_size: (u32, u32),
    cursor_local: (f32, f32),
) {
    let Some(sel) = editor.selected_entities.first().copied() else {
        gizmo_2d.hovered_axis = ActiveAxis2D::None;
        return;
    };
    let angle = entity_z_angle_rad(world, sel);
    gizmo_2d.sync_config(editor.gizmo_mode, editor.gizmo_space, angle);
    if !gizmo_2d.shows_handles() {
        gizmo_2d.hovered_axis = ActiveAxis2D::None;
        return;
    }
    let Some(metrics) = metrics_for_primary_entity(world, sel, camera, viewport_size.1 as f32)
    else {
        gizmo_2d.hovered_axis = ActiveAxis2D::None;
        return;
    };
    let Some(world_xy) =
        screen_to_world_2d_z0(camera, viewport_size, cursor_local.0, cursor_local.1)
    else {
        gizmo_2d.hovered_axis = ActiveAxis2D::None;
        return;
    };
    gizmo_2d.update_hover(world_xy, &metrics);
}

/// Attempts to capture and start dragging a 2D transform handle under `(local_mx, local_my)`.
pub fn begin_gizmo_2d_drag(
    editor: &mut EditorState,
    camera: &ae_camera::Camera,
    gizmo_2d: &mut Gizmo2D,
    world: &ae_ecs::World,
    viewport_size: (u32, u32),
    cursor_local: (f32, f32),
) -> bool {
    let Some(sel) = editor.selected_entities.first().copied() else {
        return false;
    };
    let angle = entity_z_angle_rad(world, sel);
    gizmo_2d.sync_config(editor.gizmo_mode, editor.gizmo_space, angle);
    if !gizmo_2d.shows_handles() {
        return false;
    }
    let Some(metrics) = metrics_for_primary_entity(world, sel, camera, viewport_size.1 as f32)
    else {
        return false;
    };
    let Some(world_xy) =
        screen_to_world_2d_z0(camera, viewport_size, cursor_local.0, cursor_local.1)
    else {
        return false;
    };
    if gizmo_2d.begin_drag(world_xy, &metrics) == ActiveAxis2D::None {
        return false;
    }
    editor.gizmo_dragging = true;
    capture_selected_start_transforms(editor, world);
    true
}

/// Applies incremental 2D gizmo drag transformations onto all selected ECS entities.
///
/// Preserves existing `Position.z` and `Scale.z` while marking modified entities dirty.
pub fn apply_gizmo_2d_drag(
    editor: &EditorState,
    camera: &ae_camera::Camera,
    gizmo_2d: &mut Gizmo2D,
    world: &mut ae_ecs::World,
    viewport_size: (u32, u32),
    cursor_local: (f32, f32),
) {
    let Some(sel) = editor.selected_entities.first().copied() else {
        return;
    };
    if !gizmo_2d.dragging || editor.current_edit_snapshots.is_empty() {
        return;
    }
    let Some(metrics) = metrics_for_primary_entity(world, sel, camera, viewport_size.1 as f32)
    else {
        return;
    };
    let Some(world_xy) =
        screen_to_world_2d_z0(camera, viewport_size, cursor_local.0, cursor_local.1)
    else {
        return;
    };
    let Some(delta) = gizmo_2d.update_drag(world_xy, &metrics) else {
        return;
    };

    let mut dirtied = Vec::new();
    match delta {
        Gizmo2DDelta::Translate(dxy) => {
            apply_2d_translate(editor, world, dxy, &mut dirtied);
        }
        Gizmo2DDelta::RotateRad(angle_rad) => {
            apply_2d_rotate(editor, world, angle_rad, &mut dirtied);
        }
        Gizmo2DDelta::Scale([fx, fy]) => {
            apply_2d_scale(editor, world, [fx, fy], &mut dirtied);
        }
    }
    for ent in dirtied {
        let _ = world.insert_one(ent, ae_plugin_api::TransformDirty);
    }
}

fn project_parent_local_xy(
    world: &ae_ecs::World,
    ent: ae_ecs::Entity,
    world_dx: f32,
    world_dy: f32,
) -> [f32; 2] {
    if let Ok(parent_ref) = world.get_copied::<ae_plugin_api::Parent>(ent)
        && let Ok(parent_gt) = world.get_copied::<ae_plugin_api::GlobalTransform>(parent_ref.0)
        && let Some(inv_parent) = parent_gt.0.invert()
    {
        let local = inv_parent * Vector4::new(world_dx, world_dy, 0.0, 0.0);
        if local.x.is_finite() && local.y.is_finite() {
            return [local.x, local.y];
        }
    }
    [world_dx, world_dy]
}

fn apply_2d_translate(
    editor: &EditorState,
    world: &mut ae_ecs::World,
    dxy: [f32; 2],
    dirtied: &mut Vec<ae_ecs::Entity>,
) {
    for &ent in &editor.selected_entities {
        let Some(start) = editor.multi_start_positions.get(&ent).copied() else {
            continue;
        };
        let [lx, ly] = project_parent_local_xy(world, ent, dxy[0], dxy[1]);
        let mut target = Vector3::new(start.x + lx, start.y + ly, start.z);
        if editor.snapping.current_enabled {
            target =
                crate::snapping::translate::snap_translation(target, editor.snapping.grid_size);
        }
        if let Ok(p) = world.get_mut::<Position>(ent) {
            p.x = target.x;
            p.y = target.y;
            dirtied.push(ent);
        }
    }
}

fn apply_2d_rotate(
    editor: &EditorState,
    world: &mut ae_ecs::World,
    raw_angle: f32,
    dirtied: &mut Vec<ae_ecs::Entity>,
) {
    let angle = if editor.snapping.current_enabled {
        crate::snapping::rotate::snap_rotation(raw_angle, 15.0)
    } else {
        raw_angle
    };
    let q_delta = Quaternion::from_axis_angle(Vector3::unit_z(), Rad(angle));
    for &ent in &editor.selected_entities {
        let Some(start_rot) = editor.multi_start_rotations.get(&ent).copied() else {
            continue;
        };
        let q_new = q_delta * start_rot;
        if let Ok(r) = world.get_mut::<Rotation>(ent) {
            r.x = q_new.v.x;
            r.y = q_new.v.y;
            r.z = q_new.v.z;
            r.w = q_new.s;
            dirtied.push(ent);
        }
    }
}

fn apply_2d_scale(
    editor: &EditorState,
    world: &mut ae_ecs::World,
    [fx, fy]: [f32; 2],
    dirtied: &mut Vec<ae_ecs::Entity>,
) {
    for &ent in &editor.selected_entities {
        let Some(start) = editor.multi_start_scales.get(&ent).copied() else {
            continue;
        };
        let mut target = Vector3::new(start.x * fx, start.y * fy, start.z);
        if editor.snapping.current_enabled {
            target = crate::snapping::scale::snap_scale(target, 0.25);
        }
        let min = 1e-4;
        if let Ok(s) = world.get_mut::<Scale>(ent) {
            s.x = if target.x.abs() < min {
                f32::copysign(min, target.x)
            } else {
                target.x
            };
            s.y = if target.y.abs() < min {
                f32::copysign(min, target.y)
            } else {
                target.y
            };
            dirtied.push(ent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_camera::{Camera, ProjectionMode};
    use ae_gizmos::GizmoMode;
    use cgmath::Point3;

    fn test_ortho_camera() -> Camera {
        Camera {
            position: Point3::new(0.0, 0.0, 10.0),
            yaw: Rad(-std::f32::consts::FRAC_PI_2),
            pitch: Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ProjectionMode::Orthographic,
            ortho_scale: 10.0,
            target: Point3::new(0.0, 0.0, 0.0),
        }
    }

    #[test]
    fn test_2d_gizmo_translate_preserves_z_and_records_undo() {
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((
            Position::new(1.0, 2.0, -3.5),
            Rotation::identity(),
            Scale::new(1.0, 1.0, 2.0),
        ));
        let mut editor = EditorState {
            is_2d: true,
            gizmo_mode: GizmoMode::Translate,
            ..EditorState::default()
        };
        editor.selected_entities.push(ent);
        editor.selected_entities_set.insert(ent);

        let camera = test_ortho_camera();
        let mut gizmo_2d = Gizmo2D::new();
        let metrics = metrics_for_primary_entity(&world, ent, &camera, 720.0).expect("metrics");

        gizmo_2d.sync_config(GizmoMode::Translate, editor.gizmo_space, 0.0);
        // Simulate direct begin + drag in world XY converted back cleanly via apply helper:
        assert_eq!(
            gizmo_2d.begin_drag([1.0 + metrics.axis_len * 0.7, 2.0], &metrics),
            ActiveAxis2D::X
        );
        editor.gizmo_dragging = true;
        capture_selected_start_transforms(&mut editor, &world);

        // Apply delta along +X while attempting Y deviation -> Y must stay unchanged!
        let mut dirtied = Vec::new();
        if let Some(Gizmo2DDelta::Translate(dxy)) =
            gizmo_2d.update_drag([1.0 + metrics.axis_len * 0.7 + 2.5, 9.0], &metrics)
        {
            apply_2d_translate(&editor, &mut world, dxy, &mut dirtied);
        }
        assert_eq!(dirtied, vec![ent]);
        let pos = world.get_copied::<Position>(ent).expect("pos");
        assert!((pos.x - 3.5).abs() < 1e-4);
        assert!((pos.y - 2.0).abs() < 1e-4);
        assert_eq!(pos.z, -3.5);

        crate::history::commit_undo_history(&mut editor, &world, ent);
        assert_eq!(editor.undo_stack.len(), 1);
        crate::history::undo(&mut editor, &mut world);
        let undone = world.get_copied::<Position>(ent).expect("undone pos");
        assert!((undone.x - 1.0).abs() < 1e-4);
        assert_eq!(undone.z, -3.5);
    }
}
