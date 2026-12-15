// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Planar 2D viewport handle population, picking, snapping drag mutation, and Undo capture
//! for `Collider2D` vertices and `Joint2D` anchor points.

use super::selection::create_ray;
use crate::editor_state::EditorState;
use ae_2d_physics::{
    PlanarTransform2D, joint_world_anchors, resolve_entity_planar_transform,
    update_joint_anchor_a_from_world, update_joint_anchor_b_from_world,
};
use ae_gizmos::{Physics2DGizmoTool, Physics2DHandleKind};
use ae_plugin_api::{Collider2D, ColliderShape2D, EntityGuid, Joint2D};

/// Intersects the viewport screen ray at `(mx, my)` with the `Z = 0` 2D world plane.
#[must_use]
pub fn screen_to_world_2d_z0(
    camera: &ae_camera::Camera,
    window_size: (u32, u32),
    mx: f32,
    my: f32,
) -> Option<[f32; 2]> {
    let ray = create_ray(camera, window_size, mx, my)?;
    let dz = ray.direction.z;
    if !dz.is_finite() || dz.abs() <= 1e-6 {
        return None;
    }
    let t = -ray.origin.z / dz;
    if !t.is_finite() {
        return None;
    }
    let wx = ray.origin.x + ray.direction.x * t;
    let wy = ray.origin.y + ray.direction.y * t;
    (wx.is_finite() && wy.is_finite()).then_some([wx, wy])
}

/// Computes a zoom-adaptive world-space handle half-size / pick radius in 2D viewports.
#[must_use]
pub fn ortho_handle_half_size(camera: &ae_camera::Camera, viewport_height_px: f32) -> f32 {
    let span_y = match camera.mode {
        ae_camera::ProjectionMode::Orthographic => camera.ortho_scale.abs().max(0.1),
        ae_camera::ProjectionMode::Perspective => {
            let dist = camera.position.z.abs().max(1.0);
            2.0 * dist * (camera.fovy.to_radians() * 0.5).tan()
        }
    };
    let h = viewport_height_px.max(64.0);
    (span_y * (10.0 / h)).clamp(0.03, 1.5)
}

fn collider_pose_params(col: &Collider2D, tf: PlanarTransform2D) -> ([f32; 2], f32, [f32; 2]) {
    let sx = if tf.scale.x.is_finite() {
        tf.scale.x
    } else {
        1.0
    };
    let sy = if tf.scale.y.is_finite() {
        tf.scale.y
    } else {
        1.0
    };
    let mirror = if sx * sy < 0.0 { -1.0 } else { 1.0 };
    let ox = if col.offset[0].is_finite() {
        col.offset[0] * sx
    } else {
        0.0
    };
    let oy = if col.offset[1].is_finite() {
        col.offset[1] * sy
    } else {
        0.0
    };
    let (s, c) = tf.angle_rad.sin_cos();
    let center = [
        tf.position.x + c * ox - s * oy,
        tf.position.y + s * ox + c * oy,
    ];
    let rot_off = if col.rotation_offset_rad.is_finite() {
        mirror * col.rotation_offset_rad
    } else {
        0.0
    };
    let world_angle = tf.angle_rad + rot_off;
    (center, world_angle, [sx, sy])
}

#[inline]
fn collider_local_to_world(
    local: [f32; 2],
    center: [f32; 2],
    angle: f32,
    scale: [f32; 2],
) -> [f32; 2] {
    let lx = local[0] * scale[0];
    let ly = local[1] * scale[1];
    let (s, c) = angle.sin_cos();
    [center[0] + c * lx - s * ly, center[1] + s * lx + c * ly]
}

#[inline]
fn collider_world_to_local(
    world: [f32; 2],
    center: [f32; 2],
    angle: f32,
    scale: [f32; 2],
) -> [f32; 2] {
    let dx = world[0] - center[0];
    let dy = world[1] - center[1];
    let (s, c) = angle.sin_cos();
    let unrot_x = c * dx + s * dy;
    let unrot_y = -s * dx + c * dy;
    let inv_sx = if scale[0].abs() > 1e-5 {
        1.0 / scale[0]
    } else {
        1.0
    };
    let inv_sy = if scale[1].abs() > 1e-5 {
        1.0 / scale[1]
    } else {
        1.0
    };
    [unrot_x * inv_sx, unrot_y * inv_sy]
}

/// Populates editable vertex (`Collider2D`) and anchor (`Joint2D`) gizmo handles for `entity`.
pub fn populate_entity_2d_handles(
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    tool: &mut Physics2DGizmoTool,
) {
    tool.begin_populate();
    let entity_bits = entity.to_bits().get();
    let Some(tf) = resolve_entity_planar_transform(world, entity) else {
        tool.clear_handles();
        return;
    };

    if let Ok(col) = world.inspect::<Collider2D, _>(entity, Clone::clone) {
        let (center, angle, scale) = collider_pose_params(&col, tf);
        push_shape_handles(&col.shape, None, entity_bits, center, angle, scale, tool);
    }

    if let Ok(joint) = world.inspect::<Joint2D, _>(entity, Clone::clone) {
        let target_tf = joint
            .connected_entity
            .and_then(|guid| find_entity_by_guid(world, guid))
            .and_then(|target_ent| resolve_entity_planar_transform(world, target_ent));
        let (wa, wb) = joint_world_anchors(&joint, tf, target_tf);
        if let Some(a) = wa {
            tool.push_handle(Physics2DHandleKind::JointAnchorA { entity_bits }, a);
        }
        if let Some(b) = wb {
            tool.push_handle(Physics2DHandleKind::JointAnchorB { entity_bits }, b);
        }
    }
}

fn push_shape_handles(
    shape: &ColliderShape2D,
    part_index: Option<usize>,
    entity_bits: u64,
    center: [f32; 2],
    angle: f32,
    scale: [f32; 2],
    tool: &mut Physics2DGizmoTool,
) {
    match shape {
        ColliderShape2D::Polygon { points, .. } | ColliderShape2D::ConvexPolygon { points, .. } => {
            for (idx, &pt) in points.iter().enumerate() {
                let wp = collider_local_to_world(pt, center, angle, scale);
                tool.push_handle(
                    Physics2DHandleKind::ColliderVertex {
                        entity_bits,
                        part_index,
                        vertex_index: idx,
                    },
                    wp,
                );
            }
        }
        ColliderShape2D::Polyline { vertices, .. } => {
            for (idx, &pt) in vertices.iter().enumerate() {
                let wp = collider_local_to_world(pt, center, angle, scale);
                tool.push_handle(
                    Physics2DHandleKind::ColliderVertex {
                        entity_bits,
                        part_index,
                        vertex_index: idx,
                    },
                    wp,
                );
            }
        }
        ColliderShape2D::Segment { a, b, .. } => {
            for (idx, pt) in [*a, *b].into_iter().enumerate() {
                let wp = collider_local_to_world(pt, center, angle, scale);
                tool.push_handle(
                    Physics2DHandleKind::ColliderVertex {
                        entity_bits,
                        part_index,
                        vertex_index: idx,
                    },
                    wp,
                );
            }
        }
        ColliderShape2D::Triangle { a, b, c, .. } => {
            for (idx, pt) in [*a, *b, *c].into_iter().enumerate() {
                let wp = collider_local_to_world(pt, center, angle, scale);
                tool.push_handle(
                    Physics2DHandleKind::ColliderVertex {
                        entity_bits,
                        part_index,
                        vertex_index: idx,
                    },
                    wp,
                );
            }
        }
        ColliderShape2D::Compound { parts } => {
            let (s, c) = angle.sin_cos();
            for (p_idx, part) in parts.iter().enumerate() {
                let px = part.position[0] * scale[0];
                let py = part.position[1] * scale[1];
                let part_center = [center[0] + c * px - s * py, center[1] + s * px + c * py];
                let mirror = if scale[0] * scale[1] < 0.0 { -1.0 } else { 1.0 };
                let part_angle = angle + mirror * part.rotation_rad;
                push_shape_handles(
                    &part.shape,
                    Some(p_idx),
                    entity_bits,
                    part_center,
                    part_angle,
                    scale,
                    tool,
                );
            }
        }
        _ => {}
    }
}

/// Applies the active vertex or joint-anchor drag position (`target_world_xy`) onto ECS components.
///
/// Honors `editor.snapping` when active and rejects non-finite positions cleanly.
pub fn apply_2d_handle_drag(
    world: &mut ae_ecs::World,
    editor: &EditorState,
    tool: &Physics2DGizmoTool,
    target_world_xy: [f32; 2],
) -> bool {
    if !target_world_xy[0].is_finite() || !target_world_xy[1].is_finite() {
        return false;
    }
    let Some(kind) = tool.active_target() else {
        return false;
    };

    let snapped = if editor.snapping.current_enabled {
        let v = crate::snapping::translate::snap_translation(
            cgmath::Vector3::new(target_world_xy[0], target_world_xy[1], 0.0),
            editor.snapping.grid_size,
        );
        [v.x, v.y]
    } else {
        target_world_xy
    };

    match kind {
        Physics2DHandleKind::ColliderVertex {
            entity_bits,
            part_index,
            vertex_index,
        } => {
            let Some(entity) = ae_ecs::Entity::from_bits(entity_bits) else {
                return false;
            };
            let Some(tf) = resolve_entity_planar_transform(world, entity) else {
                return false;
            };
            world
                .mutate::<Collider2D, _>(entity, |col| {
                    let (center, angle, scale) = collider_pose_params(col, tf);
                    mutate_shape_vertex(
                        &mut col.shape,
                        part_index,
                        vertex_index,
                        snapped,
                        center,
                        angle,
                        scale,
                    )
                })
                .unwrap_or(false)
        }
        Physics2DHandleKind::JointAnchorA { entity_bits } => {
            let Some(entity) = ae_ecs::Entity::from_bits(entity_bits) else {
                return false;
            };
            let Some(tf) = resolve_entity_planar_transform(world, entity) else {
                return false;
            };
            world
                .mutate::<Joint2D, _>(entity, |joint| {
                    update_joint_anchor_a_from_world(joint, tf, snapped)
                })
                .unwrap_or(false)
        }
        Physics2DHandleKind::JointAnchorB { entity_bits } => {
            let Some(entity) = ae_ecs::Entity::from_bits(entity_bits) else {
                return false;
            };
            let target_guid = world
                .inspect::<Joint2D, _>(entity, |j| j.connected_entity)
                .ok()
                .flatten();
            let target_tf = target_guid
                .and_then(|guid| find_entity_by_guid(world, guid))
                .and_then(|target_ent| resolve_entity_planar_transform(world, target_ent));
            world
                .mutate::<Joint2D, _>(entity, |joint| {
                    update_joint_anchor_b_from_world(joint, target_tf, snapped)
                })
                .unwrap_or(false)
        }
    }
}

fn mutate_shape_vertex(
    shape: &mut ColliderShape2D,
    part_index: Option<usize>,
    vertex_index: usize,
    world_xy: [f32; 2],
    center: [f32; 2],
    angle: f32,
    scale: [f32; 2],
) -> bool {
    if let Some(p_idx) = part_index {
        let ColliderShape2D::Compound { parts } = shape else {
            return false;
        };
        let Some(part) = parts.get_mut(p_idx) else {
            return false;
        };
        let (s, c) = angle.sin_cos();
        let px = part.position[0] * scale[0];
        let py = part.position[1] * scale[1];
        let part_center = [center[0] + c * px - s * py, center[1] + s * px + c * py];
        let mirror = if scale[0] * scale[1] < 0.0 { -1.0 } else { 1.0 };
        let part_angle = angle + mirror * part.rotation_rad;
        return mutate_shape_vertex(
            &mut part.shape,
            None,
            vertex_index,
            world_xy,
            part_center,
            part_angle,
            scale,
        );
    }

    let local = collider_world_to_local(world_xy, center, angle, scale);
    match shape {
        ColliderShape2D::Polygon { points, .. } | ColliderShape2D::ConvexPolygon { points, .. } => {
            if let Some(slot) = points.get_mut(vertex_index) {
                *slot = local;
                return true;
            }
            false
        }
        ColliderShape2D::Polyline { vertices, .. } => {
            if let Some(slot) = vertices.get_mut(vertex_index) {
                *slot = local;
                return true;
            }
            false
        }
        ColliderShape2D::Segment { a, b, .. } => match vertex_index {
            0 => {
                *a = local;
                true
            }
            1 => {
                *b = local;
                true
            }
            _ => false,
        },
        ColliderShape2D::Triangle { a, b, c, .. } => match vertex_index {
            0 => {
                *a = local;
                true
            }
            1 => {
                *b = local;
                true
            }
            2 => {
                *c = local;
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// Finds the active ECS entity owning persistent [`EntityGuid`], if present.
#[must_use]
pub fn find_entity_by_guid(world: &ae_ecs::World, target: EntityGuid) -> Option<ae_ecs::Entity> {
    for (ent, guid) in world.query::<(ae_ecs::Entity, &EntityGuid)>().iter() {
        if *guid == target {
            return Some(ent);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history;
    use ae_plugin_api::{JointKind2D, Position};

    #[test]
    fn test_vertex_and_joint_anchor_drag_roundtrip_with_undo_and_nan_guard() {
        let mut world = ae_ecs::World::new();
        let mut editor = EditorState {
            is_2d: true,
            ..Default::default()
        };

        let guid_anchor = EntityGuid(42);
        let _partner = world.spawn((
            guid_anchor,
            Position {
                x: 4.0,
                y: 0.0,
                z: 0.0,
            },
        ));
        let poly_ent = world.spawn((
            Position {
                x: 1.0,
                y: 2.0,
                z: 0.0,
            },
            Collider2D {
                shape: ColliderShape2D::Polygon {
                    points: vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
                    edge_radius: 0.0,
                },
                ..Default::default()
            },
            Joint2D {
                connected_entity: Some(guid_anchor),
                kind: JointKind2D::Distance {
                    local_anchor_a: [0.0, 0.0],
                    local_anchor_b: [0.0, 0.0],
                    min_distance: 1.0,
                    max_distance: 1.0,
                    is_rope: false,
                    auto_configure_distance: false,
                },
                ..Default::default()
            },
        ));

        let mut tool = Physics2DGizmoTool::new();
        populate_entity_2d_handles(&world, poly_ent, &mut tool);
        // 3 polygon vertices + 2 joint anchors = 5 handles.
        assert_eq!(tool.handles.len(), 5);

        // Drag vertex 1 from world (2.0, 2.0) to (3.5, 4.0) with snapshot capture & commit.
        editor.current_edit_snapshots.insert(
            poly_ent,
            crate::undo_redo::EntitySnapshot::capture_with_registry(
                &world,
                poly_ent,
                editor.component_registry,
            ),
        );
        let dragged = tool.begin_drag([2.0, 2.0], 0.2).expect("hit vertex 1");
        assert!(matches!(
            dragged.kind,
            Physics2DHandleKind::ColliderVertex {
                vertex_index: 1,
                ..
            }
        ));
        assert!(apply_2d_handle_drag(&mut world, &editor, &tool, [3.5, 4.0]));
        // Negative case: NaN target must not corrupt collider points.
        assert!(!apply_2d_handle_drag(
            &mut world,
            &editor,
            &tool,
            [f32::NAN, 0.0]
        ));

        let col_after = world.get_cloned::<Collider2D>(poly_ent).unwrap();
        let ColliderShape2D::Polygon { points, .. } = &col_after.shape else {
            panic!("polygon expected");
        };
        assert!((points[1][0] - 2.5).abs() < 1e-5 && (points[1][1] - 2.0).abs() < 1e-5);

        history::commit_undo_history(&mut editor, &world, poly_ent);
        tool.end_drag();
        assert!(!editor.undo_stack.is_empty());

        history::undo(&mut editor, &mut world);
        let col_undone = world.get_cloned::<Collider2D>(poly_ent).unwrap();
        let ColliderShape2D::Polygon { points: p_u, .. } = &col_undone.shape else {
            panic!("polygon expected");
        };
        assert!((p_u[1][0] - 1.0).abs() < 1e-5 && p_u[1][1].abs() < 1e-5);

        // Drag joint anchor B from partner world (4.0, 0.0) to (5.0, 1.5) -> local [1.0, 1.5].
        populate_entity_2d_handles(&world, poly_ent, &mut tool);
        let hit_b = tool.begin_drag([4.0, 0.0], 0.2).expect("hit anchor B");
        assert!(matches!(
            hit_b.kind,
            Physics2DHandleKind::JointAnchorB { .. }
        ));
        assert!(apply_2d_handle_drag(&mut world, &editor, &tool, [5.0, 1.5]));
        let j_after = world.get_cloned::<Joint2D>(poly_ent).unwrap();
        let JointKind2D::Distance { local_anchor_b, .. } = j_after.kind else {
            panic!("distance expected");
        };
        assert!((local_anchor_b[0] - 1.0).abs() < 1e-5 && (local_anchor_b[1] - 1.5).abs() < 1e-5);
        assert!(!j_after.auto_configure_connected_anchor);
    }
}
