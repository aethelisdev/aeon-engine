// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure Rapier2D `GenericJoint` construction for all 9 `JointKind2D` types,
//! `AccelerationBased` spring conversion, connected anchor alignment, and structural digesting.

use ae_plugin_api::{Joint2D, JointKind2D};
use glam::Vec2;
use rapier2d::prelude::{
    FixedJointBuilder, GenericJoint, GenericJointBuilder, JointAxesMask, JointAxis, MotorModel,
    PinSlotJointBuilder, Pose, PrismaticJointBuilder, RevoluteJointBuilder, RigidBodyHandle,
    RigidBodySet, Rot2, SpringJointBuilder,
};

use crate::determinism::sqrt_f32;
use crate::sync::pose_tracker::shortest_angle_delta;

const TAU_F32: f32 = core::f32::consts::TAU;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Converts natural `(frequency_hz, damping_ratio)` into Rapier `AccelerationBased` `(stiffness, damping)`.
#[must_use]
pub fn spring_coefficients(frequency_hz: f32, damping_ratio: f32) -> (f32, f32) {
    let f = if frequency_hz.is_finite() {
        frequency_hz.max(0.0)
    } else {
        0.0
    };
    let z = if damping_ratio.is_finite() {
        damping_ratio.max(0.0)
    } else {
        0.0
    };
    let omega = TAU_F32 * f;
    (omega * omega, 2.0 * z * omega)
}

/// Computes `local_anchor_b` so that `(body_b * anchor_b) == (body_a * local_anchor_a)` in world space.
#[must_use]
pub fn compute_connected_anchor_b(
    body_a_pose: Pose,
    local_anchor_a: Vec2,
    body_b_pose: Pose,
) -> Vec2 {
    let world_anchor = body_a_pose * local_anchor_a;
    body_b_pose.inverse() * world_anchor
}

/// Compiles any [`Joint2D`] variant into a Rapier [`GenericJoint`].
#[must_use]
pub fn build_rapier_joint(
    cfg: &Joint2D,
    body1: RigidBodyHandle,
    body2: RigidBodyHandle,
    rigid_body_set: &RigidBodySet,
) -> GenericJoint {
    let p1 = rigid_body_set
        .get(body1)
        .map_or(Pose::IDENTITY, |b| *b.position());
    let p2 = rigid_body_set
        .get(body2)
        .map_or(Pose::IDENTITY, |b| *b.position());
    let contacts = cfg.collide_connected;

    match cfg.kind {
        JointKind2D::Revolute {
            local_anchor_a,
            local_anchor_b,
            reference_angle_rad,
            enable_limits,
            lower_angle_rad,
            upper_angle_rad,
            enable_motor,
            motor_speed_rad_s,
            max_motor_torque,
        } => {
            let mut b = RevoluteJointBuilder::new()
                .local_anchor1(Vec2::new(local_anchor_a[0], local_anchor_a[1]))
                .local_anchor2(Vec2::new(local_anchor_b[0], local_anchor_b[1]))
                .contacts_enabled(contacts);
            if enable_limits {
                let lo = sanitize_finite(lower_angle_rad, -core::f32::consts::FRAC_PI_2);
                let hi = sanitize_finite(upper_angle_rad, core::f32::consts::FRAC_PI_2);
                b = b.limits([lo.min(hi), lo.max(hi)]);
            }
            if enable_motor {
                b = b
                    .motor_velocity(sanitize_finite(motor_speed_rad_s, 0.0), 1.0)
                    .motor_max_force(sanitize_non_negative(max_motor_torque, 100.0));
            }
            let mut g: GenericJoint = b.build().into();
            g.local_frame1.rotation = Rot2::from_angle(sanitize_finite(reference_angle_rad, 0.0));
            g
        }
        JointKind2D::Distance {
            local_anchor_a,
            local_anchor_b,
            min_distance,
            max_distance,
            is_rope,
            auto_configure_distance,
        } => {
            let a1 = Vec2::new(local_anchor_a[0], local_anchor_a[1]);
            let a2 = Vec2::new(local_anchor_b[0], local_anchor_b[1]);
            let auto_d = sqrt_f32((p2 * a2 - p1 * a1).length_squared());
            let (lo, hi) = if auto_configure_distance {
                if is_rope {
                    (0.0, auto_d)
                } else {
                    (auto_d, auto_d)
                }
            } else {
                let raw_lo = sanitize_non_negative(min_distance, 0.0);
                let raw_hi = sanitize_non_negative(max_distance, raw_lo);
                (
                    if is_rope { 0.0 } else { raw_lo.min(raw_hi) },
                    raw_lo.max(raw_hi),
                )
            };
            GenericJointBuilder::new(JointAxesMask::empty())
                .coupled_axes(JointAxesMask::LIN_AXES)
                .local_anchor1(a1)
                .local_anchor2(a2)
                .limits(JointAxis::LinX, [lo, hi])
                .contacts_enabled(contacts)
                .build()
        }
        JointKind2D::Spring {
            local_anchor_a,
            local_anchor_b,
            rest_length,
            frequency_hz,
            damping_ratio,
            auto_configure_distance,
        } => {
            let a1 = Vec2::new(local_anchor_a[0], local_anchor_a[1]);
            let a2 = Vec2::new(local_anchor_b[0], local_anchor_b[1]);
            let length = if auto_configure_distance {
                sqrt_f32((p2 * a2 - p1 * a1).length_squared())
            } else {
                sanitize_non_negative(rest_length, 0.0)
            };
            let (stiffness, damping) = spring_coefficients(frequency_hz, damping_ratio);
            SpringJointBuilder::new(length, stiffness, damping)
                .spring_model(MotorModel::AccelerationBased)
                .local_anchor1(a1)
                .local_anchor2(a2)
                .contacts_enabled(contacts)
                .build()
                .into()
        }
        JointKind2D::Prismatic {
            local_anchor_a,
            local_anchor_b,
            local_axis,
            enable_limits,
            lower_translation,
            upper_translation,
            enable_motor,
            motor_speed,
            max_motor_force,
        } => {
            let axis = normalize_axis_or_x(local_axis);
            let mut b = PrismaticJointBuilder::new(axis)
                .local_anchor1(Vec2::new(local_anchor_a[0], local_anchor_a[1]))
                .local_anchor2(Vec2::new(local_anchor_b[0], local_anchor_b[1]))
                .contacts_enabled(contacts);
            if enable_limits {
                let lo = sanitize_finite(lower_translation, -1.0);
                let hi = sanitize_finite(upper_translation, 1.0);
                b = b.limits([lo.min(hi), lo.max(hi)]);
            }
            if enable_motor {
                b = b
                    .motor_velocity(sanitize_finite(motor_speed, 0.0), 1.0)
                    .motor_max_force(sanitize_non_negative(max_motor_force, 100.0));
            }
            b.build().into()
        }
        JointKind2D::Fixed {
            local_anchor_a,
            local_anchor_b,
            reference_angle_rad,
        } => FixedJointBuilder::new()
            .local_frame1(Pose::from_parts(
                Vec2::new(local_anchor_a[0], local_anchor_a[1]),
                Rot2::from_angle(sanitize_finite(reference_angle_rad, 0.0)),
            ))
            .local_frame2(Pose::from_parts(
                Vec2::new(local_anchor_b[0], local_anchor_b[1]),
                Rot2::IDENTITY,
            ))
            .contacts_enabled(contacts)
            .build()
            .into(),
        JointKind2D::Wheel {
            local_anchor_a,
            local_anchor_b,
            local_axis,
            frequency_hz,
            damping_ratio,
            min_travel,
            max_travel,
            enable_motor,
            motor_speed_rad_s,
            max_motor_torque,
        } => {
            let axis = normalize_axis_or_y(local_axis);
            let (stiffness, damping) = spring_coefficients(frequency_hz, damping_ratio);
            let lo = sanitize_finite(min_travel, -0.5);
            let hi = sanitize_finite(max_travel, 0.5);
            let mut g: GenericJoint = PinSlotJointBuilder::new(axis)
                .local_anchor1(Vec2::new(local_anchor_a[0], local_anchor_a[1]))
                .local_anchor2(Vec2::new(local_anchor_b[0], local_anchor_b[1]))
                .limits([lo.min(hi), lo.max(hi)])
                .contacts_enabled(contacts)
                .build()
                .into();
            g.set_motor_model(JointAxis::LinX, MotorModel::AccelerationBased);
            g.set_motor_position(JointAxis::LinX, 0.0, stiffness, damping);
            if enable_motor {
                g.set_motor_velocity(
                    JointAxis::AngX,
                    sanitize_finite(motor_speed_rad_s, 0.0),
                    1.0,
                );
                g.set_motor_max_force(
                    JointAxis::AngX,
                    sanitize_non_negative(max_motor_torque, 100.0),
                );
            }
            g
        }
        JointKind2D::Target {
            local_anchor,
            target,
            max_force,
            frequency_hz,
            damping_ratio,
        } => {
            let (stiffness, damping) = spring_coefficients(frequency_hz, damping_ratio);
            GenericJointBuilder::new(JointAxesMask::empty())
                .coupled_axes(JointAxesMask::LIN_AXES)
                .local_anchor1(Vec2::new(
                    sanitize_finite(local_anchor[0], 0.0),
                    sanitize_finite(local_anchor[1], 0.0),
                ))
                .local_anchor2(Vec2::new(
                    sanitize_finite(target[0], 0.0),
                    sanitize_finite(target[1], 0.0),
                ))
                .motor_model(JointAxis::LinX, MotorModel::AccelerationBased)
                .motor_position(JointAxis::LinX, 0.0, stiffness, damping)
                .motor_max_force(JointAxis::LinX, sanitize_non_negative(max_force, 500.0))
                .contacts_enabled(contacts)
                .build()
        }
        JointKind2D::Friction {
            local_anchor_a,
            local_anchor_b,
            max_force,
            max_torque,
        } => {
            let mf = sanitize_non_negative(max_force, 0.0);
            let mt = sanitize_non_negative(max_torque, 0.0);
            let a1 = Vec2::new(local_anchor_a[0], local_anchor_a[1]);
            // When anchored to the world sentinel body, align anchor2 with anchor1's world point
            // so planar Coulomb damping introduces no spurious lever-arm torque against world (0,0).
            let a2 = if cfg.connected_entity.is_none() {
                p2.inverse() * (p1 * a1)
            } else {
                Vec2::new(local_anchor_b[0], local_anchor_b[1])
            };
            let mut g = GenericJointBuilder::new(JointAxesMask::empty())
                .local_anchor1(a1)
                .local_anchor2(a2)
                .contacts_enabled(contacts)
                .build();
            for axis in [JointAxis::LinX, JointAxis::LinY] {
                g.set_motor_model(axis, MotorModel::ForceBased);
                g.set_motor_velocity(axis, 0.0, 10_000.0);
                g.set_motor_max_force(axis, mf);
            }
            g.set_motor_model(JointAxis::AngX, MotorModel::ForceBased);
            g.set_motor_velocity(JointAxis::AngX, 0.0, 10_000.0);
            g.set_motor_max_force(JointAxis::AngX, mt);
            g
        }
        JointKind2D::Relative {
            linear_offset,
            angular_offset_rad,
            correction_factor,
            max_force,
            max_torque,
            auto_configure_offset,
        } => {
            let (lin_off, ang_off) = if auto_configure_offset {
                let d_local = p1.rotation.inverse() * (p2.translation - p1.translation);
                let a_off = shortest_angle_delta(p1.rotation.angle(), p2.rotation.angle());
                (d_local, a_off)
            } else {
                (
                    Vec2::new(
                        sanitize_finite(linear_offset[0], 0.0),
                        sanitize_finite(linear_offset[1], 0.0),
                    ),
                    sanitize_finite(angular_offset_rad, 0.0),
                )
            };
            let factor = sanitize_non_negative(correction_factor, 0.3).clamp(0.0, 1.0);
            let freq = 2.0 + factor * 10.0;
            let (stiffness, damping) = spring_coefficients(freq, 0.9);
            let mf = sanitize_non_negative(max_force, 100.0);
            let mt = sanitize_non_negative(max_torque, 100.0);

            let mut g = GenericJointBuilder::new(JointAxesMask::empty())
                .local_frame1(Pose::from_parts(lin_off, Rot2::from_angle(ang_off)))
                .local_frame2(Pose::IDENTITY)
                .contacts_enabled(contacts)
                .build();
            for axis in [JointAxis::LinX, JointAxis::LinY] {
                g.set_motor_model(axis, MotorModel::AccelerationBased);
                g.set_motor_position(axis, 0.0, stiffness, damping);
                g.set_motor_max_force(axis, mf);
            }
            g.set_motor_model(JointAxis::AngX, MotorModel::AccelerationBased);
            g.set_motor_position(JointAxis::AngX, 0.0, stiffness, damping);
            g.set_motor_max_force(JointAxis::AngX, mt);
            g
        }
    }
}

fn normalize_axis_or_x(raw: [f32; 2]) -> Vec2 {
    let v = Vec2::new(sanitize_finite(raw[0], 1.0), sanitize_finite(raw[1], 0.0));
    let len = sqrt_f32(v.length_squared());
    if len > 1e-6 { v / len } else { Vec2::X }
}

fn normalize_axis_or_y(raw: [f32; 2]) -> Vec2 {
    let v = Vec2::new(sanitize_finite(raw[0], 0.0), sanitize_finite(raw[1], 1.0));
    let len = sqrt_f32(v.length_squared());
    if len > 1e-6 { v / len } else { Vec2::Y }
}

fn sanitize_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn sanitize_non_negative(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { fallback }
}

#[inline]
fn fnv_u32(hash: &mut u64, val: u32) {
    for b in val.to_le_bytes() {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

#[inline]
fn fnv_f32(hash: &mut u64, val: f32) {
    fnv_u32(hash, val.to_bits());
}

pub(crate) fn compute_joint_digest(j: &Joint2D) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_u32(&mut h, u32::from(j.collide_connected));
    fnv_u32(&mut h, u32::from(j.auto_configure_connected_anchor));
    fnv_f32(&mut h, j.break_force.unwrap_or(-1.0));
    fnv_f32(&mut h, j.break_torque.unwrap_or(-1.0));
    match j.kind {
        JointKind2D::Revolute {
            local_anchor_a,
            local_anchor_b,
            reference_angle_rad,
            enable_limits,
            lower_angle_rad,
            upper_angle_rad,
            enable_motor,
            motor_speed_rad_s,
            max_motor_torque,
        } => {
            fnv_u32(&mut h, 1);
            for v in [
                local_anchor_a[0],
                local_anchor_a[1],
                local_anchor_b[0],
                local_anchor_b[1],
                reference_angle_rad,
                lower_angle_rad,
                upper_angle_rad,
                motor_speed_rad_s,
                max_motor_torque,
            ] {
                fnv_f32(&mut h, v);
            }
            fnv_u32(
                &mut h,
                u32::from(enable_limits) | (u32::from(enable_motor) << 1),
            );
        }
        JointKind2D::Distance {
            local_anchor_a,
            local_anchor_b,
            min_distance,
            max_distance,
            is_rope,
            auto_configure_distance,
        } => {
            fnv_u32(&mut h, 2);
            for v in [
                local_anchor_a[0],
                local_anchor_a[1],
                local_anchor_b[0],
                local_anchor_b[1],
                min_distance,
                max_distance,
            ] {
                fnv_f32(&mut h, v);
            }
            fnv_u32(
                &mut h,
                u32::from(is_rope) | (u32::from(auto_configure_distance) << 1),
            );
        }
        JointKind2D::Spring {
            local_anchor_a,
            local_anchor_b,
            rest_length,
            frequency_hz,
            damping_ratio,
            auto_configure_distance,
        } => {
            fnv_u32(&mut h, 3);
            for v in [
                local_anchor_a[0],
                local_anchor_a[1],
                local_anchor_b[0],
                local_anchor_b[1],
                rest_length,
                frequency_hz,
                damping_ratio,
            ] {
                fnv_f32(&mut h, v);
            }
            fnv_u32(&mut h, u32::from(auto_configure_distance));
        }
        JointKind2D::Prismatic {
            local_anchor_a,
            local_anchor_b,
            local_axis,
            enable_limits,
            lower_translation,
            upper_translation,
            enable_motor,
            motor_speed,
            max_motor_force,
        } => {
            fnv_u32(&mut h, 4);
            for v in [
                local_anchor_a[0],
                local_anchor_a[1],
                local_anchor_b[0],
                local_anchor_b[1],
                local_axis[0],
                local_axis[1],
                lower_translation,
                upper_translation,
                motor_speed,
                max_motor_force,
            ] {
                fnv_f32(&mut h, v);
            }
            fnv_u32(
                &mut h,
                u32::from(enable_limits) | (u32::from(enable_motor) << 1),
            );
        }
        JointKind2D::Fixed {
            local_anchor_a,
            local_anchor_b,
            reference_angle_rad,
        } => {
            fnv_u32(&mut h, 5);
            for v in [
                local_anchor_a[0],
                local_anchor_a[1],
                local_anchor_b[0],
                local_anchor_b[1],
                reference_angle_rad,
            ] {
                fnv_f32(&mut h, v);
            }
        }
        JointKind2D::Wheel {
            local_anchor_a,
            local_anchor_b,
            local_axis,
            frequency_hz,
            damping_ratio,
            min_travel,
            max_travel,
            enable_motor,
            motor_speed_rad_s,
            max_motor_torque,
        } => {
            fnv_u32(&mut h, 6);
            for v in [
                local_anchor_a[0],
                local_anchor_a[1],
                local_anchor_b[0],
                local_anchor_b[1],
                local_axis[0],
                local_axis[1],
                frequency_hz,
                damping_ratio,
                min_travel,
                max_travel,
                motor_speed_rad_s,
                max_motor_torque,
            ] {
                fnv_f32(&mut h, v);
            }
            fnv_u32(&mut h, u32::from(enable_motor));
        }
        JointKind2D::Target {
            local_anchor,
            target,
            max_force,
            frequency_hz,
            damping_ratio,
        } => {
            fnv_u32(&mut h, 7);
            for v in [
                local_anchor[0],
                local_anchor[1],
                target[0],
                target[1],
                max_force,
                frequency_hz,
                damping_ratio,
            ] {
                fnv_f32(&mut h, v);
            }
        }
        JointKind2D::Friction {
            local_anchor_a,
            local_anchor_b,
            max_force,
            max_torque,
        } => {
            fnv_u32(&mut h, 8);
            for v in [
                local_anchor_a[0],
                local_anchor_a[1],
                local_anchor_b[0],
                local_anchor_b[1],
                max_force,
                max_torque,
            ] {
                fnv_f32(&mut h, v);
            }
        }
        JointKind2D::Relative {
            linear_offset,
            angular_offset_rad,
            correction_factor,
            max_force,
            max_torque,
            auto_configure_offset,
        } => {
            fnv_u32(&mut h, 9);
            for v in [
                linear_offset[0],
                linear_offset[1],
                angular_offset_rad,
                correction_factor,
                max_force,
                max_torque,
            ] {
                fnv_f32(&mut h, v);
            }
            fnv_u32(&mut h, u32::from(auto_configure_offset));
        }
    }
    h
}
