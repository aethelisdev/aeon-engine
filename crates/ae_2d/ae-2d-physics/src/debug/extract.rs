// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Extracts [`Physics2DDebugSnapshot`] strictly from Rapier's authoritative `curr_isometry` sets.

use rapier2d::parry::shape::TypedShape;
use rapier2d::prelude::{Collider, Pose, RigidBody, RigidBodyType, Shape};

use crate::debug::types::{
    Physics2DBodySleepState, Physics2DDebugBodyMetrics, Physics2DDebugCollider,
    Physics2DDebugContact, Physics2DDebugJoint, Physics2DDebugOptions, Physics2DDebugShape,
    Physics2DDebugSnapshot, Physics2DDebugStats,
};
use crate::world::Physics2DWorld;

/// Extracts colliders, AABBs, contacts, live joint links, velocities, query rays, and solver stats
/// into `out` directly from Rapier's authoritative `curr_isometry` transforms (`Collider::position()`).
///
/// Reuses vector capacities inside `out` to avoid redundant reallocations across frames.
pub fn extract_debug_snapshot_2d(
    world: &Physics2DWorld,
    options: &Physics2DDebugOptions,
    out: &mut Physics2DDebugSnapshot,
) {
    out.clear();

    let mut stats = Physics2DDebugStats {
        body_count: world.rigid_body_set.len(),
        collider_count: world.collider_set.len(),
        active_joints: world.ecs_sync.joints.active_joints.len(),
        last_step_ms: world.last_step_ms,
        teleport_count: world.ecs_sync.teleport_count,
        ..Physics2DDebugStats::default()
    };

    for (rb_handle, rb) in world.rigid_body_set.iter() {
        let sleep_state = classify_body_sleep_state(rb, true);
        if rb.is_dynamic() && rb.is_enabled() {
            if rb.is_sleeping() {
                stats.sleeping_bodies += 1;
            } else {
                stats.awake_bodies += 1;
            }
        }
        if options.show_velocities || options.show_centers_of_mass {
            let entity_bits = world
                .ecs_sync
                .body_to_entity
                .get(&rb_handle.into_raw_parts())
                .copied()
                .unwrap_or(0);
            if entity_bits == 0 && Some(rb_handle) == world.ecs_sync.joints.sentinel_anchor_body {
                continue;
            }
            let com = rb.center_of_mass();
            let vel = rb.linvel();
            out.bodies.push(Physics2DDebugBodyMetrics {
                entity_bits,
                world_com: [com.x, com.y],
                linear_velocity: [vel.x, vel.y],
                sleep_state,
            });
        }
    }

    if options.show_colliders || options.show_aabbs {
        for (col_handle, col) in world.collider_set.iter() {
            let entity_bits = world
                .ecs_sync
                .collider_to_entity
                .get(&col_handle.into_raw_parts())
                .copied()
                .or_else(|| {
                    col.parent().and_then(|rb_h| {
                        world
                            .ecs_sync
                            .body_to_entity
                            .get(&rb_h.into_raw_parts())
                            .copied()
                    })
                })
                .unwrap_or(0);
            let is_selected = options.selected_entities.contains(&entity_bits);
            if !options.show_all_colliders && !is_selected {
                continue;
            }

            let sleep_state = collider_sleep_state(world, col);
            let aabb_r = col.compute_aabb();
            let aabb = [
                [aabb_r.mins.x, aabb_r.mins.y],
                [aabb_r.maxs.x, aabb_r.maxs.y],
            ];
            let mut shapes = Vec::new();
            if options.show_colliders {
                push_typed_shape_world(*col.position(), col.shape(), &mut shapes);
            }

            out.colliders.push(Physics2DDebugCollider {
                entity_bits,
                sleep_state,
                is_sensor: col.is_sensor(),
                is_selected,
                aabb,
                shapes,
            });
        }
    }

    for pair in world.narrow_phase.contact_pairs() {
        let is_sensor = world
            .collider_set
            .get(pair.collider1)
            .is_some_and(Collider::is_sensor)
            || world
                .collider_set
                .get(pair.collider2)
                .is_some_and(Collider::is_sensor);
        if pair.has_any_active_contact() {
            stats.active_contact_pairs += 1;
        }
        if !options.show_contacts {
            continue;
        }
        let Some(col1) = world.collider_set.get(pair.collider1) else {
            continue;
        };
        let pose1 = *col1.position();
        for manifold in pair.manifolds() {
            let world_normal = pose1.rotation * manifold.local_n1;
            for pt in &manifold.points {
                if pt.dist > 0.05 && pt.data.impulse <= 0.0 {
                    continue;
                }
                let world_pt = col1.position() * pt.local_p1;
                out.contacts.push(Physics2DDebugContact {
                    point: [world_pt.x, world_pt.y],
                    normal: [world_normal.x, world_normal.y],
                    normal_impulse: pt.data.impulse,
                    tangent_impulse: pt.data.tangent_impulse[0],
                    is_sensor,
                });
            }
        }
    }

    if options.show_joints {
        for (&entity_bits, rec) in &world.ecs_sync.joints.active_joints {
            let Some(joint) = world.impulse_joint_set.get(rec.joint_handle) else {
                continue;
            };
            let (Some(rb1), Some(rb2)) = (
                world.rigid_body_set.get(rec.body1),
                world.rigid_body_set.get(rec.body2),
            ) else {
                continue;
            };
            let a_world = *rb1.position() * joint.data.local_anchor1();
            let b_world = *rb2.position() * joint.data.local_anchor2();
            out.joints.push(Physics2DDebugJoint {
                entity_bits,
                anchor_a_world: [a_world.x, a_world.y],
                anchor_b_world: [b_world.x, b_world.y],
                broken: false,
                is_selected: options.selected_entities.contains(&entity_bits),
            });
        }
    }

    if options.show_query_rays {
        out.rays.extend(world.debug_rays.iter().copied());
    }
    out.stats = stats;
}

fn collider_sleep_state(world: &Physics2DWorld, col: &Collider) -> Physics2DBodySleepState {
    let Some(parent) = col.parent() else {
        return if col.is_enabled() {
            Physics2DBodySleepState::Fixed
        } else {
            Physics2DBodySleepState::Disabled
        };
    };
    world
        .rigid_body_set
        .get(parent)
        .map_or(Physics2DBodySleepState::Fixed, |rb| {
            classify_body_sleep_state(rb, col.is_enabled())
        })
}

fn classify_body_sleep_state(rb: &RigidBody, collider_enabled: bool) -> Physics2DBodySleepState {
    if !collider_enabled || !rb.is_enabled() {
        return Physics2DBodySleepState::Disabled;
    }
    match rb.body_type() {
        RigidBodyType::Fixed => Physics2DBodySleepState::Fixed,
        RigidBodyType::KinematicPositionBased | RigidBodyType::KinematicVelocityBased => {
            Physics2DBodySleepState::Kinematic
        }
        RigidBodyType::Dynamic | RigidBodyType::SoftFrame => {
            if rb.is_sleeping() {
                Physics2DBodySleepState::Sleeping
            } else {
                Physics2DBodySleepState::Awake
            }
        }
    }
}

fn push_typed_shape_world(pose: Pose, shape: &dyn Shape, out: &mut Vec<Physics2DDebugShape>) {
    match shape.as_typed_shape() {
        TypedShape::Cuboid(c) => out.push(Physics2DDebugShape::Box {
            center: [pose.translation.x, pose.translation.y],
            angle_rad: pose.rotation.angle(),
            half_extents: [c.half_extents.x, c.half_extents.y],
            edge_radius: 0.0,
        }),
        TypedShape::RoundCuboid(rc) => out.push(Physics2DDebugShape::Box {
            center: [pose.translation.x, pose.translation.y],
            angle_rad: pose.rotation.angle(),
            half_extents: [rc.inner_shape.half_extents.x, rc.inner_shape.half_extents.y],
            edge_radius: rc.border_radius,
        }),
        TypedShape::Ball(b) => out.push(Physics2DDebugShape::Circle {
            center: [pose.translation.x, pose.translation.y],
            radius: b.radius,
        }),
        TypedShape::Capsule(cap) => {
            let wa = pose * cap.segment.a;
            let wb = pose * cap.segment.b;
            out.push(Physics2DDebugShape::Capsule {
                a: [wa.x, wa.y],
                b: [wb.x, wb.y],
                radius: cap.radius,
            });
        }
        TypedShape::Segment(seg) => {
            let wa = pose * seg.a;
            let wb = pose * seg.b;
            out.push(Physics2DDebugShape::Segment {
                a: [wa.x, wa.y],
                b: [wb.x, wb.y],
                edge_radius: 0.0,
            });
        }
        TypedShape::Triangle(tri) => {
            let a = pose * tri.a;
            let b = pose * tri.b;
            let c = pose * tri.c;
            out.push(Physics2DDebugShape::Polygon {
                vertices: vec![[a.x, a.y], [b.x, b.y], [c.x, c.y]],
                edge_radius: 0.0,
            });
        }
        TypedShape::RoundTriangle(rt) => {
            let a = pose * rt.inner_shape.a;
            let b = pose * rt.inner_shape.b;
            let c = pose * rt.inner_shape.c;
            out.push(Physics2DDebugShape::Polygon {
                vertices: vec![[a.x, a.y], [b.x, b.y], [c.x, c.y]],
                edge_radius: rt.border_radius,
            });
        }
        TypedShape::ConvexPolygon(poly) => {
            let vertices = poly
                .points()
                .iter()
                .map(|p| {
                    let wp = pose * *p;
                    [wp.x, wp.y]
                })
                .collect();
            out.push(Physics2DDebugShape::Polygon {
                vertices,
                edge_radius: 0.0,
            });
        }
        TypedShape::RoundConvexPolygon(rp) => {
            let vertices = rp
                .inner_shape
                .points()
                .iter()
                .map(|p| {
                    let wp = pose * *p;
                    [wp.x, wp.y]
                })
                .collect();
            out.push(Physics2DDebugShape::Polygon {
                vertices,
                edge_radius: rp.border_radius,
            });
        }
        TypedShape::Polyline(pl) => {
            let pairs = pl
                .segments()
                .map(|seg| {
                    let a = pose * seg.a;
                    let b = pose * seg.b;
                    ([a.x, a.y], [b.x, b.y])
                })
                .collect();
            out.push(Physics2DDebugShape::Segments { pairs });
        }
        TypedShape::Compound(comp) => {
            for &(sub_iso, ref sub_shape) in comp.shapes() {
                push_typed_shape_world(pose * sub_iso, sub_shape.as_ref(), out);
            }
        }
        _ => {}
    }
}
