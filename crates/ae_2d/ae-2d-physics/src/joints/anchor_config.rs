// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure planar anchor coordinate transforms and "Auto Configure Connected Anchor" helpers for [`Joint2D`].

use ae_plugin_api::{Joint2D, JointKind2D};
use glam::Vec2;
use rapier2d::prelude::{Pose, Rot2};

use crate::determinism::{sincos_f32, sqrt_f32};
use crate::joints::builders::compute_connected_anchor_b;
use crate::sync::pose_tracker::{normalize_angle_rad, shortest_angle_delta};
use crate::sync::scale_shear::PlanarTransform2D;

fn planar_pose(tf: PlanarTransform2D) -> Pose {
    let angle = if tf.angle_rad.is_finite() {
        tf.angle_rad
    } else {
        0.0
    };
    let (s, c) = sincos_f32(angle);
    let pos = if tf.position.is_finite() {
        tf.position
    } else {
        Vec2::ZERO
    };
    Pose::from_parts(pos, Rot2::from_cos_sin_unchecked(c, s))
}

fn sanitize_xy(v: [f32; 2]) -> Option<Vec2> {
    (v[0].is_finite() && v[1].is_finite()).then(|| Vec2::new(v[0], v[1]))
}

/// Computes world-space `(anchor_a, anchor_b_or_target)` positions for editing gizmos and debug lines.
///
/// Respects both body `A` and optional body `B` planar transforms (`None` resolves `anchor_b` in
/// world space directly, matching single-body `Target` and sentinel `Friction` joints).
#[must_use]
pub fn joint_world_anchors(
    joint: &Joint2D,
    body_a_tf: PlanarTransform2D,
    body_b_tf: Option<PlanarTransform2D>,
) -> (Option<[f32; 2]>, Option<[f32; 2]>) {
    let pose_a = planar_pose(body_a_tf);
    let pose_b = body_b_tf.map_or(Pose::IDENTITY, planar_pose);

    match joint.kind {
        JointKind2D::Revolute {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Distance {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Spring {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Prismatic {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Fixed {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Wheel {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Friction {
            local_anchor_a,
            local_anchor_b,
            ..
        } => {
            let wa = pose_a * Vec2::new(local_anchor_a[0], local_anchor_a[1]);
            let wb = pose_b * Vec2::new(local_anchor_b[0], local_anchor_b[1]);
            (Some([wa.x, wa.y]), Some([wb.x, wb.y]))
        }
        JointKind2D::Target {
            local_anchor,
            target,
            ..
        } => {
            let wa = pose_a * Vec2::new(local_anchor[0], local_anchor[1]);
            (Some([wa.x, wa.y]), Some(target))
        }
        JointKind2D::Relative { linear_offset, .. } => {
            let wa = pose_a.translation;
            let wb = pose_b * Vec2::new(-linear_offset[0], -linear_offset[1]);
            (Some([wa.x, wa.y]), Some([wb.x, wb.y]))
        }
    }
}

/// Automatically recomputes `local_anchor_b` (and auto-distance / relative offsets when enabled) so
/// that both joint endpoints coincide cleanly in world space for the current transforms.
///
/// Returns `true` when any field on `joint` changed.
pub fn auto_configure_joint_connected_anchor_ecs(
    joint: &mut Joint2D,
    body_a_tf: PlanarTransform2D,
    body_b_tf: Option<PlanarTransform2D>,
) -> bool {
    let pose_a = planar_pose(body_a_tf);
    let pose_b = body_b_tf.map_or(Pose::IDENTITY, planar_pose);
    auto_configure_joint_from_poses(joint, pose_a, pose_b)
}

/// Recomputes `local_anchor_b` and automatic distance/relative fields directly from Rapier poses.
///
/// Shared by both ECS [`Joint2D`] synchronization and runtime dynamic joint attachment.
pub fn auto_configure_joint_from_poses(joint: &mut Joint2D, pose_a: Pose, pose_b: Pose) -> bool {
    let before = joint.clone();

    match &mut joint.kind {
        JointKind2D::Revolute {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Prismatic {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Fixed {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Wheel {
            local_anchor_a,
            local_anchor_b,
            ..
        }
        | JointKind2D::Friction {
            local_anchor_a,
            local_anchor_b,
            ..
        } => {
            if let Some(a1) = sanitize_xy(*local_anchor_a) {
                let b_local = compute_connected_anchor_b(pose_a, a1, pose_b);
                *local_anchor_b = [b_local.x, b_local.y];
            }
        }
        JointKind2D::Distance {
            local_anchor_a,
            local_anchor_b,
            min_distance,
            max_distance,
            is_rope,
            auto_configure_distance,
        } => {
            if let Some(a1) = sanitize_xy(*local_anchor_a) {
                let b_local = compute_connected_anchor_b(pose_a, a1, pose_b);
                *local_anchor_b = [b_local.x, b_local.y];
                if *auto_configure_distance {
                    let world_a = pose_a * a1;
                    let world_b = pose_b * b_local;
                    let dist = sqrt_f32((world_b - world_a).length_squared());
                    if *is_rope {
                        *min_distance = 0.0;
                        *max_distance = dist;
                    } else {
                        *min_distance = dist;
                        *max_distance = dist;
                    }
                }
            }
        }
        JointKind2D::Spring {
            local_anchor_a,
            local_anchor_b,
            rest_length,
            auto_configure_distance,
            ..
        } => {
            if let Some(a1) = sanitize_xy(*local_anchor_a) {
                let b_local = compute_connected_anchor_b(pose_a, a1, pose_b);
                *local_anchor_b = [b_local.x, b_local.y];
                if *auto_configure_distance {
                    let world_a = pose_a * a1;
                    let world_b = pose_b * b_local;
                    *rest_length = sqrt_f32((world_b - world_a).length_squared());
                }
            }
        }
        JointKind2D::Target {
            local_anchor,
            target,
            ..
        } => {
            if let Some(a1) = sanitize_xy(*local_anchor) {
                let world_a = pose_a * a1;
                *target = [world_a.x, world_a.y];
            }
        }
        JointKind2D::Relative {
            linear_offset,
            angular_offset_rad,
            ..
        } => {
            let rel_origin = pose_b.inverse() * pose_a.translation;
            *linear_offset = [-rel_origin.x, -rel_origin.y];
            *angular_offset_rad = normalize_angle_rad(shortest_angle_delta(
                pose_b.rotation.angle(),
                pose_a.rotation.angle(),
            ));
        }
    }

    *joint != before
}

/// Moves anchor `A` to `world_pos`, transforming cleanly into body `A`'s local coordinates.
///
/// Rejects non-finite coordinates without modifying `joint`.
pub fn update_joint_anchor_a_from_world(
    joint: &mut Joint2D,
    body_a_tf: PlanarTransform2D,
    world_pos: [f32; 2],
) -> bool {
    let Some(w) = sanitize_xy(world_pos) else {
        return false;
    };
    let local = planar_pose(body_a_tf).inverse() * w;
    let next = [local.x, local.y];

    match &mut joint.kind {
        JointKind2D::Revolute { local_anchor_a, .. }
        | JointKind2D::Distance { local_anchor_a, .. }
        | JointKind2D::Spring { local_anchor_a, .. }
        | JointKind2D::Prismatic { local_anchor_a, .. }
        | JointKind2D::Fixed { local_anchor_a, .. }
        | JointKind2D::Wheel { local_anchor_a, .. }
        | JointKind2D::Friction { local_anchor_a, .. } => {
            *local_anchor_a = next;
            true
        }
        JointKind2D::Target { local_anchor, .. } => {
            *local_anchor = next;
            true
        }
        JointKind2D::Relative { .. } => false,
    }
}

/// Moves anchor `B` (or `Target::target`) to `world_pos` in body `B`'s local coordinates.
///
/// Disables `auto_configure_connected_anchor` for explicit user handle drags so subsequent
/// syncs do not overwrite manual anchor placement.
pub fn update_joint_anchor_b_from_world(
    joint: &mut Joint2D,
    body_b_tf: Option<PlanarTransform2D>,
    world_pos: [f32; 2],
) -> bool {
    let Some(w) = sanitize_xy(world_pos) else {
        return false;
    };
    let pose_b = body_b_tf.map_or(Pose::IDENTITY, planar_pose);
    let local = pose_b.inverse() * w;
    let next = [local.x, local.y];

    match &mut joint.kind {
        JointKind2D::Revolute { local_anchor_b, .. }
        | JointKind2D::Distance { local_anchor_b, .. }
        | JointKind2D::Spring { local_anchor_b, .. }
        | JointKind2D::Prismatic { local_anchor_b, .. }
        | JointKind2D::Fixed { local_anchor_b, .. }
        | JointKind2D::Wheel { local_anchor_b, .. }
        | JointKind2D::Friction { local_anchor_b, .. } => {
            *local_anchor_b = next;
            joint.auto_configure_connected_anchor = false;
            true
        }
        JointKind2D::Target { target, .. } => {
            *target = [w.x, w.y];
            true
        }
        JointKind2D::Relative { linear_offset, .. } => {
            *linear_offset = [-local.x, -local.y];
            joint.auto_configure_connected_anchor = false;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auto_configure_connected_anchor_aligns_world_points_and_rejects_nan() {
        let mut joint = Joint2D {
            connected_entity: None,
            auto_configure_connected_anchor: true,
            kind: JointKind2D::Revolute {
                local_anchor_a: [1.0, 0.0],
                local_anchor_b: [9.0, 9.0],
                reference_angle_rad: 0.0,
                enable_limits: false,
                lower_angle_rad: 0.0,
                upper_angle_rad: 0.0,
                enable_motor: false,
                motor_speed_rad_s: 0.0,
                max_motor_torque: 0.0,
            },
            ..Default::default()
        };
        let tf_a = PlanarTransform2D {
            position: Vec2::new(2.0, 3.0),
            angle_rad: core::f32::consts::FRAC_PI_2,
            scale: Vec2::ONE,
            had_shear: false,
        };
        let tf_b = PlanarTransform2D {
            position: Vec2::new(5.0, 1.0),
            angle_rad: 0.0,
            scale: Vec2::ONE,
            had_shear: false,
        };

        assert!(auto_configure_joint_connected_anchor_ecs(
            &mut joint,
            tf_a,
            Some(tf_b)
        ));
        let (wa, wb) = joint_world_anchors(&joint, tf_a, Some(tf_b));
        let wa = wa.expect("anchor a");
        let wb = wb.expect("anchor b");
        assert!((wa[0] - wb[0]).abs() < 1e-4 && (wa[1] - wb[1]).abs() < 1e-4);

        // NaN coordinate drag must safely leave anchors untouched.
        assert!(!update_joint_anchor_a_from_world(
            &mut joint,
            tf_a,
            [f32::NAN, 0.0]
        ));
        assert!(!update_joint_anchor_b_from_world(
            &mut joint,
            Some(tf_b),
            [0.0, f32::INFINITY]
        ));
    }
}
