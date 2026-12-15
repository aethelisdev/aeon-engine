// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Translates authoritative [`Physics2DDebugSnapshot`] payloads into GPU-ready [`DebugLineVertex`] lines.

use ae_2d_physics::{
    Physics2DBodySleepState, Physics2DDebugCollider, Physics2DDebugOptions, Physics2DDebugShape,
    Physics2DDebugSnapshot,
};
use ae_gizmos::{DebugLineVertex, DebugShapes2D};

const CIRCLE_SEGMENTS: usize = 24;

/// Appends authoritative `curr_isometry` 2D colliders, AABBs, contacts, joints, velocities, COMs,
/// and spatial query rays from `snapshot` into `out_vertices` at depth `z_plane`.
pub fn emit_physics_2d_debug_lines(
    snapshot: &Physics2DDebugSnapshot,
    options: &Physics2DDebugOptions,
    z_plane: f32,
    out_vertices: &mut Vec<DebugLineVertex>,
) {
    if !z_plane.is_finite() {
        return;
    }

    for col in &snapshot.colliders {
        let color = collider_debug_color(col, options.color_by_sleep_state);
        if options.show_colliders {
            for shape in &col.shapes {
                emit_debug_shape(shape, color, z_plane, out_vertices);
            }
        }
        if options.show_aabbs {
            DebugShapes2D::generate_aabb(
                out_vertices,
                col.aabb[0],
                col.aabb[1],
                z_plane,
                [0.95, 0.68, 0.15],
            );
        }
    }

    if options.show_contacts {
        for c in &snapshot.contacts {
            let color = if c.is_sensor {
                [0.95, 0.35, 0.85]
            } else {
                [1.0, 0.25, 0.15]
            };
            DebugShapes2D::generate_crosshair(out_vertices, c.point, 0.06, z_plane, color);
            let impulse_len = if c.normal_impulse.is_finite() && c.normal_impulse > 0.0 {
                (0.15 + c.normal_impulse * 0.03).clamp(0.15, 1.5)
            } else {
                0.22
            };
            DebugShapes2D::generate_arrow(
                out_vertices,
                c.point,
                [c.normal[0] * impulse_len, c.normal[1] * impulse_len],
                0.06,
                z_plane,
                color,
            );
        }
    }

    if options.show_joints {
        for j in &snapshot.joints {
            let color = if j.broken {
                [0.95, 0.2, 0.2]
            } else if j.is_selected {
                [0.35, 0.9, 1.0]
            } else {
                [0.25, 0.55, 0.78]
            };
            DebugShapes2D::push_line(
                out_vertices,
                j.anchor_a_world,
                j.anchor_b_world,
                z_plane,
                color,
            );
            DebugShapes2D::generate_crosshair(
                out_vertices,
                j.anchor_a_world,
                0.055,
                z_plane,
                [0.35, 1.0, 0.45],
            );
            DebugShapes2D::generate_crosshair(
                out_vertices,
                j.anchor_b_world,
                0.055,
                z_plane,
                [1.0, 0.4, 0.75],
            );
        }
    }

    if options.show_velocities || options.show_centers_of_mass {
        for body in &snapshot.bodies {
            if options.show_centers_of_mass {
                DebugShapes2D::generate_crosshair(
                    out_vertices,
                    body.world_com,
                    0.07,
                    z_plane,
                    [1.0, 0.45, 0.15],
                );
            }
            if options.show_velocities {
                let scaled = [body.linear_velocity[0] * 0.2, body.linear_velocity[1] * 0.2];
                DebugShapes2D::generate_arrow(
                    out_vertices,
                    body.world_com,
                    scaled,
                    0.08,
                    z_plane,
                    [0.95, 0.92, 0.2],
                );
            }
        }
    }

    if options.show_query_rays {
        for ray in &snapshot.rays {
            let ray_color = if ray.hit_point.is_some() {
                [1.0, 0.25, 0.25]
            } else {
                [0.35, 0.9, 0.45]
            };
            DebugShapes2D::push_line(out_vertices, ray.origin, ray.end, z_plane, ray_color);
            if let Some(hit) = ray.hit_point {
                DebugShapes2D::generate_crosshair(
                    out_vertices,
                    hit,
                    0.06,
                    z_plane,
                    [1.0, 0.85, 0.2],
                );
                if let Some(n) = ray.hit_normal {
                    DebugShapes2D::generate_arrow(
                        out_vertices,
                        hit,
                        [n[0] * 0.25, n[1] * 0.25],
                        0.06,
                        z_plane,
                        [1.0, 0.85, 0.2],
                    );
                }
            }
        }
    }
}

fn collider_debug_color(col: &Physics2DDebugCollider, color_by_sleep: bool) -> [f32; 3] {
    if color_by_sleep {
        return match col.sleep_state {
            Physics2DBodySleepState::Awake => [0.18, 0.95, 0.35],
            Physics2DBodySleepState::Sleeping => [0.35, 0.55, 0.88],
            Physics2DBodySleepState::Fixed => [0.42, 0.72, 0.78],
            Physics2DBodySleepState::Kinematic => [0.95, 0.8, 0.2],
            Physics2DBodySleepState::Disabled => [0.45, 0.45, 0.45],
        };
    }
    if col.is_sensor {
        [0.15, 0.88, 0.95]
    } else if col.is_selected {
        [0.25, 1.0, 0.45]
    } else {
        [0.15, 0.65, 0.32]
    }
}

fn emit_debug_shape(
    shape: &Physics2DDebugShape,
    color: [f32; 3],
    z_plane: f32,
    out: &mut Vec<DebugLineVertex>,
) {
    match shape {
        Physics2DDebugShape::Box {
            center,
            angle_rad,
            half_extents,
            edge_radius,
        } => {
            DebugShapes2D::generate_oriented_box(
                out,
                *center,
                *angle_rad,
                *half_extents,
                *edge_radius,
                z_plane,
                color,
            );
        }
        Physics2DDebugShape::Circle { center, radius } => {
            DebugShapes2D::generate_circle(out, *center, *radius, CIRCLE_SEGMENTS, z_plane, color);
        }
        Physics2DDebugShape::Capsule { a, b, radius } => {
            DebugShapes2D::generate_capsule(out, *a, *b, *radius, CIRCLE_SEGMENTS, z_plane, color);
        }
        Physics2DDebugShape::Segment { a, b, .. } => {
            DebugShapes2D::push_line(out, *a, *b, z_plane, color);
        }
        Physics2DDebugShape::Polygon { vertices, .. } => {
            DebugShapes2D::generate_polygon(out, vertices, true, z_plane, color);
        }
        Physics2DDebugShape::Segments { pairs } => {
            for &(a, b) in pairs {
                DebugShapes2D::push_line(out, a, b, z_plane, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_2d_physics::{Physics2DDebugContact, Physics2DDebugJoint, Physics2DDebugRay};

    #[test]
    fn test_emit_physics_2d_debug_lines_emits_shapes_contacts_joints_and_guards_nan_z() {
        let mut snap = Physics2DDebugSnapshot::default();
        snap.colliders.push(Physics2DDebugCollider {
            entity_bits: 1,
            sleep_state: Physics2DBodySleepState::Sleeping,
            is_sensor: false,
            is_selected: true,
            aabb: [[-1.0, -1.0], [1.0, 1.0]],
            shapes: vec![Physics2DDebugShape::Box {
                center: [0.0, 0.0],
                angle_rad: 0.0,
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            }],
        });
        snap.contacts.push(Physics2DDebugContact {
            point: [0.0, -0.5],
            normal: [0.0, 1.0],
            normal_impulse: 2.0,
            tangent_impulse: 0.0,
            is_sensor: false,
        });
        snap.joints.push(Physics2DDebugJoint {
            entity_bits: 2,
            anchor_a_world: [0.0, 0.0],
            anchor_b_world: [1.0, 0.0],
            broken: false,
            is_selected: true,
        });
        snap.rays.push(Physics2DDebugRay {
            origin: [0.0, 2.0],
            end: [0.0, -0.5],
            hit_point: Some([0.0, -0.5]),
            hit_normal: Some([0.0, 1.0]),
            ttl_frames: 2,
        });

        let opts = Physics2DDebugOptions {
            show_colliders: true,
            show_all_colliders: true,
            show_aabbs: true,
            show_contacts: true,
            show_joints: true,
            show_query_rays: true,
            color_by_sleep_state: true,
            ..Default::default()
        };

        let mut verts = Vec::new();
        emit_physics_2d_debug_lines(&snap, &opts, f32::NAN, &mut verts);
        assert!(verts.is_empty());

        emit_physics_2d_debug_lines(&snap, &opts, 0.01, &mut verts);
        assert!(!verts.is_empty());
        assert_eq!(verts.len() % 2, 0);
        // Sleep-state blue should appear on box vertices.
        assert_eq!(verts[0].color, [0.35, 0.55, 0.88]);
    }
}
