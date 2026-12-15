// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Volume-based 2D physics effectors (`AreaForce`, `PointGravity`, `Buoyancy`) evaluated
//! over sensor collider overlaps using deterministic `libm` math and Sutherland–Hodgman clipping.

use std::collections::BTreeSet;

use ae_ecs::{Entity, World};
use ae_plugin_api::{Effector2D, EffectorKind2D, PointForceMode2D};
use glam::Vec2;
use rapier2d::parry::shape::{Ball, TypedShape};
use rapier2d::prelude::{Pose, RigidBody, RigidBodyHandle, Rot2};

use crate::determinism::{acos_f32, pow_f32, sin_f32, sincos_f32, sqrt_f32};
use crate::sync::scale_shear::resolve_entity_planar_transform;
use crate::world::Physics2DWorld;

const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;
const ROUNDED_SAMPLE_STEPS: usize = 24;

/// Evaluates all volume effectors (`AreaForce`, `PointGravity`, `Buoyancy`) against overlapping
/// dynamic rigid bodies in Rapier's retained intersection graph.
pub fn apply_volume_effectors(world: &mut Physics2DWorld, ecs: &World, dt: f32) {
    if !dt.is_finite() || dt <= 0.0 {
        return;
    }

    let mut effector_entities: Vec<(Entity, Effector2D)> = Vec::new();
    for (entity, eff) in ecs.query::<(Entity, &Effector2D)>().iter() {
        if eff.enabled && eff.requires_sensor_volume() && eff.force_scale.is_finite() {
            effector_entities.push((entity, *eff));
        }
    }
    effector_entities.sort_by_key(|(e, _)| e.to_bits().get());

    for (eff_entity, effector) in effector_entities {
        let eff_bits = eff_entity.to_bits().get();
        let Some(sensor_handle) = world.ecs_sync.collider_handle(eff_bits) else {
            continue;
        };
        let Some(sensor_col) = world.collider_set.get(sensor_handle) else {
            continue;
        };
        if !sensor_col.is_sensor() {
            continue;
        }
        let eff_pose = *sensor_col.position();
        let (eff_pos, eff_angle) =
            if let Some(tf) = resolve_entity_planar_transform(ecs, eff_entity) {
                (tf.position, tf.angle_rad)
            } else {
                (eff_pose.translation, eff_pose.rotation.angle())
            };

        let mut overlapping_bodies: BTreeSet<(u32, u32)> = BTreeSet::new();
        for (h1, h2, intersecting) in world.narrow_phase.intersection_pairs_with(sensor_handle) {
            if !intersecting {
                continue;
            }
            let other_col_handle = if h1 == sensor_handle { h2 } else { h1 };
            let other_raw = other_col_handle.into_raw_parts();
            let other_layer = world
                .hooks
                .collider_layers
                .get(&other_raw)
                .copied()
                .unwrap_or(0);
            if effector.use_collider_mask
                && (other_layer >= 32 || (effector.collider_mask & (1_u32 << other_layer)) == 0)
            {
                continue;
            }
            let Some(other_col) = world.collider_set.get(other_col_handle) else {
                continue;
            };
            if other_col.is_sensor() {
                continue;
            }
            if let Some(rb_handle) = other_col.parent() {
                overlapping_bodies.insert(rb_handle.into_raw_parts());
            }
        }

        for rb_raw in overlapping_bodies {
            apply_effector_to_body(world, rb_raw, &effector, eff_pos, eff_angle, dt);
        }
    }
}

fn find_live_body_handle(world: &Physics2DWorld, rb_raw: (u32, u32)) -> Option<RigidBodyHandle> {
    world
        .ecs_sync
        .body_to_entity
        .get(&rb_raw)
        .and_then(|bits| world.ecs_sync.entity_to_body.get(bits).copied())
        .or_else(|| {
            // Fallback for headless tests spawning rigid bodies directly without `sync_ecs`.
            world
                .rigid_body_set
                .iter()
                .find(|(h, _)| h.into_raw_parts() == rb_raw)
                .map(|(h, _)| h)
        })
}

fn apply_effector_to_body(
    world: &mut Physics2DWorld,
    rb_raw: (u32, u32),
    effector: &Effector2D,
    eff_pos: Vec2,
    eff_angle: f32,
    dt: f32,
) {
    let Some(rb_handle) = find_live_body_handle(world, rb_raw) else {
        return;
    };
    let Some(rb_ro) = world.rigid_body_set.get(rb_handle) else {
        return;
    };
    if !rb_ro.is_dynamic() || !rb_ro.is_enabled() {
        return;
    }

    match effector.kind {
        EffectorKind2D::AreaForce {
            direction,
            magnitude,
            force_angle_global,
            linear_drag,
            angular_drag,
        } => {
            let Some(rb) = world.rigid_body_set.get_mut(rb_handle) else {
                return;
            };
            apply_area_force(
                rb,
                eff_angle,
                effector.force_scale,
                AreaForceParams {
                    direction,
                    magnitude,
                    force_angle_global,
                    linear_drag,
                    angular_drag,
                },
                dt,
            );
        }
        EffectorKind2D::PointGravity {
            force_mode,
            distance_scale,
            force_magnitude,
            linear_drag,
            angular_drag,
        } => {
            let Some(rb) = world.rigid_body_set.get_mut(rb_handle) else {
                return;
            };
            apply_point_gravity(
                rb,
                eff_pos,
                effector.force_scale,
                PointGravityParams {
                    force_mode,
                    distance_scale,
                    force_magnitude,
                    linear_drag,
                    angular_drag,
                },
                dt,
            );
        }
        EffectorKind2D::Buoyancy {
            surface_level_y,
            density,
            linear_drag,
            angular_drag,
            flow_angle_deg,
            flow_magnitude,
        } => {
            apply_buoyancy(
                world,
                rb_handle,
                eff_pos,
                eff_angle,
                effector.force_scale,
                BuoyancyParams {
                    surface_level_y,
                    density,
                    linear_drag,
                    angular_drag,
                    flow_angle_deg,
                    flow_magnitude,
                },
                dt,
            );
        }
        EffectorKind2D::PlatformOneWay { .. } | EffectorKind2D::SurfaceConveyor { .. } => {}
    }
}

struct AreaForceParams {
    direction: [f32; 2],
    magnitude: f32,
    force_angle_global: bool,
    linear_drag: f32,
    angular_drag: f32,
}

fn apply_area_force(
    rb: &mut RigidBody,
    eff_angle: f32,
    force_scale: f32,
    params: AreaForceParams,
    dt: f32,
) {
    let raw = Vec2::new(
        if params.direction[0].is_finite() {
            params.direction[0]
        } else {
            0.0
        },
        if params.direction[1].is_finite() {
            params.direction[1]
        } else {
            0.0
        },
    );
    let len = sqrt_f32(raw.length_squared());
    let dir = if len > 1e-6 {
        let base = raw / len;
        if params.force_angle_global {
            base
        } else {
            Rot2::from_angle(eff_angle) * base
        }
    } else {
        Vec2::ZERO
    };
    let mag = if params.magnitude.is_finite() {
        params.magnitude
    } else {
        0.0
    };
    let force = dir * (mag * force_scale);
    if force != Vec2::ZERO {
        rb.add_force(force, true);
    }
    apply_clamped_fluid_drag(rb, params.linear_drag, params.angular_drag, 1.0, dt);
}

struct PointGravityParams {
    force_mode: PointForceMode2D,
    distance_scale: f32,
    force_magnitude: f32,
    linear_drag: f32,
    angular_drag: f32,
}

fn apply_point_gravity(
    rb: &mut RigidBody,
    eff_pos: Vec2,
    force_scale: f32,
    params: PointGravityParams,
    dt: f32,
) {
    let delta = eff_pos - rb.center_of_mass();
    let dist = sqrt_f32(delta.length_squared());
    if dist > 1e-5 {
        let dir = delta / dist;
        let d_scale = if params.distance_scale.is_finite() {
            params.distance_scale.max(1e-4)
        } else {
            1.0
        };
        let atten = match params.force_mode {
            PointForceMode2D::Constant => 1.0,
            PointForceMode2D::InverseLinear => 1.0 / (dist * d_scale).max(1e-3),
            PointForceMode2D::InverseSquare => {
                let s = (dist * d_scale).max(1e-3);
                1.0 / (s * s)
            }
        };
        let mag = if params.force_magnitude.is_finite() {
            params.force_magnitude
        } else {
            0.0
        };
        let force = dir * (mag * force_scale * atten);
        if force != Vec2::ZERO {
            rb.add_force(force, true);
        }
    }
    apply_clamped_fluid_drag(rb, params.linear_drag, params.angular_drag, 1.0, dt);
}

struct BuoyancyParams {
    surface_level_y: f32,
    density: f32,
    linear_drag: f32,
    angular_drag: f32,
    flow_angle_deg: f32,
    flow_magnitude: f32,
}

fn apply_buoyancy(
    world: &mut Physics2DWorld,
    rb_handle: RigidBodyHandle,
    eff_pos: Vec2,
    eff_angle: f32,
    force_scale: f32,
    params: BuoyancyParams,
    dt: f32,
) {
    let fluid_density = if params.density.is_finite() {
        params.density.max(0.0)
    } else {
        0.0
    };
    let surface_y = if params.surface_level_y.is_finite() {
        params.surface_level_y
    } else {
        0.0
    };

    let (s, c) = sincos_f32(eff_angle);
    let fluid_up = Vec2::new(-s, c);
    let plane_origin = eff_pos + fluid_up * surface_y;

    let Some(rb_ro) = world.rigid_body_set.get(rb_handle) else {
        return;
    };
    let mut submerged_area = 0.0_f32;
    let mut total_area = 0.0_f32;
    let mut moment_sum = Vec2::ZERO;

    for &col_handle in rb_ro.colliders() {
        let Some(col) = world.collider_set.get(col_handle) else {
            continue;
        };
        if col.is_sensor() || !col.is_enabled() {
            continue;
        }
        let col_pose = *col.position();
        let (full_a, sub_a, sub_c) = submerged_shape_metrics(
            col.shape().as_typed_shape(),
            col_pose,
            plane_origin,
            fluid_up,
        );
        total_area += full_a;
        if sub_a > 1e-7 {
            submerged_area += sub_a;
            moment_sum += sub_c * sub_a;
        }
    }

    if submerged_area <= 1e-7 {
        return;
    }

    let submerged_centroid = moment_sum / submerged_area;
    let up_gravity = if world.gravity.length_squared() > 1e-8 {
        -world.gravity
    } else {
        fluid_up * 9.81
    };
    let buoyant_force = up_gravity * (fluid_density * submerged_area * force_scale);

    let flow_rad = eff_angle
        + (if params.flow_angle_deg.is_finite() {
            params.flow_angle_deg
        } else {
            0.0
        }) * DEG_TO_RAD;
    let (fs, fc) = sincos_f32(flow_rad);
    let flow_mag = if params.flow_magnitude.is_finite() {
        params.flow_magnitude
    } else {
        0.0
    };
    let sub_ratio = if total_area > 1e-6 {
        (submerged_area / total_area).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let flow_force = Vec2::new(fc, fs) * (flow_mag * sub_ratio * force_scale);

    let Some(rb) = world.rigid_body_set.get_mut(rb_handle) else {
        return;
    };
    if buoyant_force != Vec2::ZERO {
        rb.add_force_at_point(buoyant_force, submerged_centroid, true);
    }
    if flow_force != Vec2::ZERO {
        rb.add_force(flow_force, true);
    }
    apply_clamped_fluid_drag(rb, params.linear_drag, params.angular_drag, sub_ratio, dt);
}

fn apply_clamped_fluid_drag(
    rb: &mut RigidBody,
    linear_drag: f32,
    angular_drag: f32,
    weight: f32,
    dt: f32,
) {
    let max_rate = 1.0 / dt.max(1e-5);
    let ld = if linear_drag.is_finite() {
        (linear_drag.max(0.0) * weight).min(max_rate)
    } else {
        0.0
    };
    let ad = if angular_drag.is_finite() {
        (angular_drag.max(0.0) * weight).min(max_rate)
    } else {
        0.0
    };

    if ld > 0.0 {
        let mass = rb.mass();
        if mass > 0.0 {
            let drag_force = -rb.linvel() * (ld * mass);
            if drag_force != Vec2::ZERO {
                rb.add_force(drag_force, false);
            }
        }
    }
    if ad > 0.0 {
        let inv_i = rb.mass_properties().effective_world_inv_inertia;
        if inv_i > 1e-8 {
            let inertia = 1.0 / inv_i;
            let drag_torque = -rb.angvel() * (ad * inertia);
            if drag_torque != 0.0 {
                rb.add_torque(drag_torque, false);
            }
        }
    }
}

/// Computes `(full_area, submerged_area, submerged_centroid_world)` for a Rapier typed shape
/// clipped against half-plane `(p - plane_origin) · plane_up <= 0`.
#[must_use]
pub fn submerged_shape_metrics(
    shape: TypedShape<'_>,
    world_pose: Pose,
    plane_origin: Vec2,
    plane_up: Vec2,
) -> (f32, f32, Vec2) {
    match shape {
        TypedShape::Ball(ball) => {
            submerged_circle_segment(ball, world_pose.translation, plane_origin, plane_up)
        }
        TypedShape::Cuboid(c) => {
            let he = c.half_extents;
            let local = [
                Vec2::new(-he.x, -he.y),
                Vec2::new(he.x, -he.y),
                Vec2::new(he.x, he.y),
                Vec2::new(-he.x, he.y),
            ];
            submerged_polygon_slice(&local, world_pose, plane_origin, plane_up)
        }
        TypedShape::Triangle(t) => {
            let mut local = [t.a, t.b, t.c];
            let area2 = (local[1] - local[0]).perp_dot(local[2] - local[0]);
            if area2 < 0.0 {
                local.swap(1, 2);
            }
            submerged_polygon_slice(&local, world_pose, plane_origin, plane_up)
        }
        TypedShape::ConvexPolygon(poly) => {
            submerged_polygon_slice(poly.points(), world_pose, plane_origin, plane_up)
        }
        TypedShape::RoundCuboid(rc) => {
            let he = rc.inner_shape.half_extents;
            let r = rc.border_radius;
            let pts = sample_rounded_box_ccw(he.x, he.y, r);
            submerged_polygon_slice(&pts, world_pose, plane_origin, plane_up)
        }
        TypedShape::RoundTriangle(rt) => {
            let base = [rt.inner_shape.a, rt.inner_shape.b, rt.inner_shape.c];
            let pts = sample_rounded_hull_ccw(&base, rt.border_radius);
            submerged_polygon_slice(&pts, world_pose, plane_origin, plane_up)
        }
        TypedShape::RoundConvexPolygon(rp) => {
            let pts = sample_rounded_hull_ccw(rp.inner_shape.points(), rp.border_radius);
            submerged_polygon_slice(&pts, world_pose, plane_origin, plane_up)
        }
        TypedShape::Capsule(cap) => {
            let pts = sample_capsule_ccw(cap.segment.a, cap.segment.b, cap.radius);
            submerged_polygon_slice(&pts, world_pose, plane_origin, plane_up)
        }
        TypedShape::Compound(comp) => {
            let mut full_sum = 0.0_f32;
            let mut sub_sum = 0.0_f32;
            let mut moment_sum = Vec2::ZERO;
            for (sub_pose, sub_shape) in comp.shapes() {
                let (fa, sa, sc) = submerged_shape_metrics(
                    sub_shape.as_typed_shape(),
                    world_pose * *sub_pose,
                    plane_origin,
                    plane_up,
                );
                full_sum += fa;
                if sa > 1e-7 {
                    sub_sum += sa;
                    moment_sum += sc * sa;
                }
            }
            let centroid = if sub_sum > 1e-7 {
                moment_sum / sub_sum
            } else {
                world_pose.translation
            };
            (full_sum, sub_sum, centroid)
        }
        _ => (0.0, 0.0, world_pose.translation),
    }
}

/// Exact analytical circular-segment area and centroid for a `Ball` intersected by a plane.
#[must_use]
pub fn submerged_circle_segment(
    ball: &Ball,
    center: Vec2,
    plane_origin: Vec2,
    plane_up: Vec2,
) -> (f32, f32, Vec2) {
    let r = ball.radius;
    if r <= 1e-6 {
        return (0.0, 0.0, center);
    }
    let full_area = core::f32::consts::PI * r * r;
    let h = (center - plane_origin).dot(plane_up);
    if h >= r {
        return (full_area, 0.0, center);
    }
    if h <= -r {
        return (full_area, full_area, center);
    }

    let t = (h / r).clamp(-1.0, 1.0);
    let theta = acos_f32(t);
    let sin_t = sin_f32(theta);
    let sin_2t = sin_f32(2.0 * theta);
    let area = r * r * (theta - 0.5 * sin_2t);
    let denom = 3.0 * (2.0 * theta - sin_2t);
    let d_centroid = if denom > 1e-7 {
        (4.0 * r * pow_f32(sin_t, 3.0)) / denom
    } else {
        0.0
    };
    let centroid = center - plane_up * d_centroid;
    (full_area, area.max(0.0), centroid)
}

fn submerged_polygon_slice(
    local_ccw: &[Vec2],
    world_pose: Pose,
    plane_origin: Vec2,
    plane_up: Vec2,
) -> (f32, f32, Vec2) {
    if local_ccw.len() < 3 {
        return (0.0, 0.0, world_pose.translation);
    }
    let world_pts: Vec<Vec2> = local_ccw.iter().map(|&p| world_pose * p).collect();
    let (full_area, _) = polygon_area_and_centroid(&world_pts);
    let clipped = sutherland_hodgman_clip_halfplane(&world_pts, plane_origin, plane_up);
    let (sub_area, centroid) = polygon_area_and_centroid(&clipped);
    (
        full_area.abs(),
        sub_area.abs(),
        if sub_area.abs() > 1e-7 {
            centroid
        } else {
            world_pose.translation
        },
    )
}

/// Sutherland–Hodgman polygon clipper keeping points with `(p - origin) · up <= 0`.
#[must_use]
pub fn sutherland_hodgman_clip_halfplane(
    poly: &[Vec2],
    plane_origin: Vec2,
    plane_up: Vec2,
) -> Vec<Vec2> {
    if poly.is_empty() {
        return Vec::new();
    }
    let mut output = Vec::with_capacity(poly.len() + 2);
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let da = (a - plane_origin).dot(plane_up);
        let db = (b - plane_origin).dot(plane_up);
        let a_in = da <= 0.0;
        let b_in = db <= 0.0;

        if a_in && b_in {
            output.push(b);
        } else if a_in && !b_in {
            let t = da / (da - db);
            output.push(a + (b - a) * t.clamp(0.0, 1.0));
        } else if !a_in && b_in {
            let t = da / (da - db);
            output.push(a + (b - a) * t.clamp(0.0, 1.0));
            output.push(b);
        }
    }
    output
}

/// Computes signed area and centroid of a planar simple polygon via the shoelace formula.
#[must_use]
pub fn polygon_area_and_centroid(pts: &[Vec2]) -> (f32, Vec2) {
    let n = pts.len();
    if n < 3 {
        return (0.0, Vec2::ZERO);
    }
    let mut twice_area = 0.0_f32;
    let mut cx_acc = 0.0_f32;
    let mut cy_acc = 0.0_f32;
    for i in 0..n {
        let p0 = pts[i];
        let p1 = pts[(i + 1) % n];
        let cross = p0.x * p1.y - p1.x * p0.y;
        twice_area += cross;
        cx_acc += (p0.x + p1.x) * cross;
        cy_acc += (p0.y + p1.y) * cross;
    }
    let area = 0.5 * twice_area;
    if area.abs() <= 1e-8 {
        return (0.0, Vec2::ZERO);
    }
    let inv_six_a = 1.0 / (6.0 * area);
    (area, Vec2::new(cx_acc * inv_six_a, cy_acc * inv_six_a))
}

fn sample_rounded_box_ccw(hx: f32, hy: f32, r: f32) -> Vec<Vec2> {
    let per_corner = ROUNDED_SAMPLE_STEPS / 4;
    let mut pts = Vec::with_capacity(ROUNDED_SAMPLE_STEPS);
    let corners = [
        (Vec2::new(hx, hy), 0.0),
        (Vec2::new(-hx, hy), core::f32::consts::FRAC_PI_2),
        (Vec2::new(-hx, -hy), core::f32::consts::PI),
        (Vec2::new(hx, -hy), 3.0 * core::f32::consts::FRAC_PI_2),
    ];
    for (center, start_ang) in corners {
        for i in 0..=per_corner {
            let frac = (i as f32) / (per_corner as f32);
            let ang = start_ang + frac * core::f32::consts::FRAC_PI_2;
            let (s, c) = sincos_f32(ang);
            pts.push(center + Vec2::new(c * r, s * r));
        }
    }
    pts
}

fn sample_capsule_ccw(a: Vec2, b: Vec2, r: f32) -> Vec<Vec2> {
    let dir = b - a;
    let len = sqrt_f32(dir.length_squared());
    if len <= 1e-6 {
        return sample_rounded_hull_ccw(&[a], r);
    }
    let fwd = dir / len;
    let right = Vec2::new(fwd.y, -fwd.x);
    let mut pts = Vec::with_capacity(ROUNDED_SAMPLE_STEPS + 2);
    let half_steps = ROUNDED_SAMPLE_STEPS / 2;
    for i in 0..=half_steps {
        let ang =
            -core::f32::consts::FRAC_PI_2 + (i as f32 / half_steps as f32) * core::f32::consts::PI;
        let (s, c) = sincos_f32(ang);
        pts.push(b + fwd * (c * r) - right * (s * r));
    }
    for i in 0..=half_steps {
        let ang =
            core::f32::consts::FRAC_PI_2 + (i as f32 / half_steps as f32) * core::f32::consts::PI;
        let (s, c) = sincos_f32(ang);
        pts.push(a + fwd * (c * r) - right * (s * r));
    }
    pts
}

fn sample_rounded_hull_ccw(hull: &[Vec2], r: f32) -> Vec<Vec2> {
    if hull.is_empty() {
        return Vec::new();
    }
    if hull.len() == 1 || r <= 1e-6 {
        if hull.len() >= 3 {
            return hull.to_vec();
        }
        let mut circle = Vec::with_capacity(ROUNDED_SAMPLE_STEPS);
        for i in 0..ROUNDED_SAMPLE_STEPS {
            let ang = (i as f32 / ROUNDED_SAMPLE_STEPS as f32) * core::f32::consts::TAU;
            let (s, c) = sincos_f32(ang);
            circle.push(hull[0] + Vec2::new(c * r, s * r));
        }
        return circle;
    }
    let n = hull.len();
    let mut pts = Vec::with_capacity(n * 4);
    for i in 0..n {
        let prev = hull[(i + n - 1) % n];
        let curr = hull[i];
        let next = hull[(i + 1) % n];
        let e1 = curr - prev;
        let e2 = next - curr;
        let l1 = sqrt_f32(e1.length_squared()).max(1e-6);
        let l2 = sqrt_f32(e2.length_squared()).max(1e-6);
        let n1 = Vec2::new(e1.y / l1, -e1.x / l1);
        let n2 = Vec2::new(e2.y / l2, -e2.x / l2);
        let mid = n1 + n2;
        let ml = sqrt_f32(mid.length_squared());
        pts.push(curr + n1 * r);
        if ml > 1e-6 {
            pts.push(curr + (mid / ml) * r);
        }
        pts.push(curr + n2 * r);
    }
    pts
}
