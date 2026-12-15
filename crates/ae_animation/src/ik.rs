// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Skeletal Inverse Kinematics (`Pelvis Offset`, `TwoBoneIkSolver`, `FabrikSolver`, `CcdSolver`)
//! and geometric runtime constraints (`AimConstraint`, `MultiParentConstraint`,
//! `DampedTransformConstraint`) executing directly on [`PoseBuffer`] transforms.

use crate::clip::safe_normalize_quat;
use crate::pose::PoseBuffer;
use crate::skeleton::Skeleton;
use glam::{Mat4, Quat, Vec3};

const EPSILON: f32 = 1e-5;

/// Reusable global-matrix workspace passed into IK and constraint solvers to avoid heap churn.
#[derive(Debug, Clone, Default)]
pub struct IkSolveScratch {
    /// Local joint matrices rebuilt during post-pose solving.
    pub local_mats: Vec<Mat4>,
    /// Global joint matrices evaluated along topological chains.
    pub global_mats: Vec<Mat4>,
    /// Memoization flags used by [`Skeleton::evaluate_global_transforms_into`].
    pub eval_flags: Vec<bool>,
    /// Working joint world positions for FABRIK forward/backward iterations.
    pub chain_positions: Vec<Vec3>,
    /// Segment bone lengths for FABRIK chain solving.
    pub chain_lengths: Vec<f32>,
}

/// Parameters controlling bipedal staircase/slope `Pelvis Offset` + dual-leg TwoBoneIK placement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BipedPelvisIkParams {
    /// Root hips joint index lowered vertically to accommodate the lowest ground step.
    pub hips_joint: usize,
    /// Left hip/thigh joint index.
    pub left_upper_leg: usize,
    /// Left knee/shin joint index.
    pub left_lower_leg: usize,
    /// Left ankle/foot joint index.
    pub left_foot: usize,
    /// Right hip/thigh joint index.
    pub right_upper_leg: usize,
    /// Right knee/shin joint index.
    pub right_lower_leg: usize,
    /// Right ankle/foot joint index.
    pub right_foot: usize,
    /// Desired world-space surface height (`Y`) directly under the left foot (`None` = ignore).
    pub left_ground_y: Option<f32>,
    /// Desired world-space surface height (`Y`) directly under the right foot (`None` = ignore).
    pub right_ground_y: Option<f32>,
    /// Sole-to-ankle offset height added above `ground_y` (`0.0` if foot joint is on the sole).
    pub ankle_height: f32,
    /// Maximum vertical pelvis drop distance in meters (`>= 0.0`).
    pub max_pelvis_drop: f32,
    /// Maximum vertical pelvis lift distance in meters (`>= 0.0`).
    pub max_pelvis_lift: f32,
    /// Local/character-space forward knee pole direction for leg bend alignment (`+Z` default).
    pub knee_pole_dir: Vec3,
    /// Blend weight `[0.0, 1.0]`.
    pub weight: f32,
}

impl Default for BipedPelvisIkParams {
    fn default() -> Self {
        Self {
            hips_joint: 0,
            left_upper_leg: 0,
            left_lower_leg: 0,
            left_foot: 0,
            right_upper_leg: 0,
            right_lower_leg: 0,
            right_foot: 0,
            left_ground_y: None,
            right_ground_y: None,
            ankle_height: 0.0,
            max_pelvis_drop: 0.65,
            max_pelvis_lift: 0.25,
            knee_pole_dir: Vec3::Z,
            weight: 1.0,
        }
    }
}

/// Evaluates bipedal `Pelvis / Hips Offset` + dual-leg [`TwoBoneIkSolver`] in character/world
/// space so both feet seat onto unequal ground/stair heights simultaneously within millimeter error.
///
/// Returns the resolved vertical pelvis offset applied in meters.
pub fn solve_biped_pelvis_and_feet_ik(
    skeleton: &Skeleton,
    entity_world_transform: Mat4,
    params: &BipedPelvisIkParams,
    pose: &mut PoseBuffer,
    scratch: &mut IkSolveScratch,
) -> f32 {
    let w = if params.weight.is_finite() {
        params.weight.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if w <= EPSILON || params.hips_joint >= pose.joints.len() {
        return 0.0;
    }

    refresh_globals(skeleton, pose, scratch);
    let left_cur_y = scratch
        .global_mats
        .get(params.left_foot)
        .map_or(0.0, |m| (entity_world_transform * *m).w_axis.y);
    let right_cur_y = scratch
        .global_mats
        .get(params.right_foot)
        .map_or(0.0, |m| (entity_world_transform * *m).w_axis.y);

    let left_delta = params
        .left_ground_y
        .filter(|y| y.is_finite())
        .map(|gy| (gy + params.ankle_height) - left_cur_y);
    let right_delta = params
        .right_ground_y
        .filter(|y| y.is_finite())
        .map(|gy| (gy + params.ankle_height) - right_cur_y);

    let raw_pelvis_delta = match (left_delta, right_delta) {
        (Some(l), Some(r)) => l.min(r),
        (Some(l), None) => l.min(0.0),
        (None, Some(r)) => r.min(0.0),
        (None, None) => return 0.0,
    };
    let pelvis_offset = raw_pelvis_delta.clamp(
        -params.max_pelvis_drop.max(0.0),
        params.max_pelvis_lift.max(0.0),
    ) * w;

    // Shift hips along entity-local equivalent of world Y drop/lift.
    let inv_world = entity_world_transform.inverse();
    let local_offset = inv_world.transform_vector3(Vec3::new(0.0, pelvis_offset, 0.0));
    if local_offset.is_finite() {
        pose.joints[params.hips_joint].translation += local_offset;
    }

    // Re-evaluate globals with shifted pelvis before computing two-bone foot IK targets in model
    // space!
    refresh_globals(skeleton, pose, scratch);

    let model_pole_offset = if params.knee_pole_dir.length_squared() > EPSILON {
        params.knee_pole_dir.normalize() * 2.0
    } else {
        Vec3::Z * 2.0
    };

    if let Some(gy) = params.left_ground_y.filter(|v| v.is_finite())
        && params.left_foot < scratch.global_mats.len()
    {
        let foot_world = (entity_world_transform * scratch.global_mats[params.left_foot])
            .w_axis
            .truncate();
        let target_world = Vec3::new(foot_world.x, gy + params.ankle_height, foot_world.z);
        let target_model = inv_world.transform_point3(target_world);
        let knee_model = scratch
            .global_mats
            .get(params.left_lower_leg)
            .map_or(Vec3::ZERO, |m| m.w_axis.truncate());
        TwoBoneIkSolver::solve_into(
            skeleton,
            TwoBoneIkTarget {
                root_joint: params.left_upper_leg,
                mid_joint: params.left_lower_leg,
                end_joint: params.left_foot,
                target_model_pos: target_model,
                pole_model_pos: knee_model + model_pole_offset,
                weight: w,
            },
            pose,
            scratch,
        );
    }

    if let Some(gy) = params.right_ground_y.filter(|v| v.is_finite())
        && params.right_foot < scratch.global_mats.len()
    {
        refresh_globals(skeleton, pose, scratch);
        let foot_world = (entity_world_transform * scratch.global_mats[params.right_foot])
            .w_axis
            .truncate();
        let target_world = Vec3::new(foot_world.x, gy + params.ankle_height, foot_world.z);
        let target_model = inv_world.transform_point3(target_world);
        let knee_model = scratch
            .global_mats
            .get(params.right_lower_leg)
            .map_or(Vec3::ZERO, |m| m.w_axis.truncate());
        TwoBoneIkSolver::solve_into(
            skeleton,
            TwoBoneIkTarget {
                root_joint: params.right_upper_leg,
                mid_joint: params.right_lower_leg,
                end_joint: params.right_foot,
                target_model_pos: target_model,
                pole_model_pos: knee_model + model_pole_offset,
                weight: w,
            },
            pose,
            scratch,
        );
    }

    pelvis_offset
}

/// Target specification for an analytical 3-joint limb solve in skeleton model space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoBoneIkTarget {
    /// Hip / shoulder joint index.
    pub root_joint: usize,
    /// Knee / elbow hinge joint index.
    pub mid_joint: usize,
    /// Ankle / wrist end-effector joint index.
    pub end_joint: usize,
    /// Desired skeleton model-space end-effector coordinates.
    pub target_model_pos: Vec3,
    /// Pole point in model space steering knee/elbow hinge orientation.
    pub pole_model_pos: Vec3,
    /// Blend weight in `[0.0, 1.0]`.
    pub weight: f32,
}

/// Analytical law-of-cosines 2-bone IK solver (`root -> mid -> end`) with pole-vector plane bend
/// and full-extension / singularity clamping.
#[derive(Debug, Clone, Copy, Default)]
pub struct TwoBoneIkSolver;

impl TwoBoneIkSolver {
    /// Solves `target` in place on `pose` using caller `scratch` matrices.
    pub fn solve_into(
        skeleton: &Skeleton,
        target: TwoBoneIkTarget,
        pose: &mut PoseBuffer,
        scratch: &mut IkSolveScratch,
    ) {
        let count = pose.joints.len().min(skeleton.len());
        if target.root_joint >= count
            || target.mid_joint >= count
            || target.end_joint >= count
            || target.root_joint == target.mid_joint
            || target.mid_joint == target.end_joint
            || !target.target_model_pos.is_finite()
        {
            return;
        }
        let w = if target.weight.is_finite() {
            target.weight.clamp(0.0, 1.0)
        } else {
            return;
        };
        if w <= EPSILON {
            return;
        }

        refresh_globals(skeleton, pose, scratch);
        let p_a = scratch.global_mats[target.root_joint].w_axis.truncate();
        let p_b = scratch.global_mats[target.mid_joint].w_axis.truncate();
        let p_c = scratch.global_mats[target.end_joint].w_axis.truncate();

        let len_ab = (p_b - p_a).length();
        let len_bc = (p_c - p_b).length();
        if len_ab <= EPSILON || len_bc <= EPSILON {
            return;
        }

        let to_t = target.target_model_pos - p_a;
        let max_reach = (len_ab + len_bc) * 0.9995;
        let min_reach = (len_ab - len_bc).abs().max(1e-4);
        let dist = to_t.length().clamp(min_reach, max_reach);
        if !dist.is_finite() || to_t.length_squared() <= 1e-10 {
            return;
        }
        let dir_ac = to_t.normalize();

        // Bend axis derived cleanly from (target - p_a) x (pole - p_a), falling back to current limb
        // bend normal when pole is collinear with the limb axis.
        let mut pole_dir = target.pole_model_pos - p_a;
        if pole_dir.length_squared() <= 1e-8 {
            pole_dir = p_b - p_a;
        }
        let mut plane_normal = dir_ac.cross(pole_dir);
        if plane_normal.length_squared() <= 1e-8 {
            plane_normal = (p_b - p_a).cross(p_c - p_b);
        }
        if plane_normal.length_squared() <= 1e-8 {
            plane_normal = dir_ac.any_orthogonal_vector();
        }
        let bend_axis = plane_normal.normalize();
        let bend_tangent = bend_axis.cross(dir_ac).normalize();

        let cos_a = ((len_ab * len_ab + dist * dist - len_bc * len_bc) / (2.0 * len_ab * dist))
            .clamp(-1.0, 1.0);
        let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
        // Ensure mid joint bends toward the pole side (`pole_dir.dot(bend_tangent) >= 0`).
        let sign = if pole_dir.dot(bend_tangent) >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let desired_b = p_a + (dir_ac * cos_a + bend_tangent * (sign * sin_a)) * len_ab;
        let desired_c = target
            .target_model_pos
            .clamp_length_max(p_a.length() + max_reach);
        let desired_c_clamped = p_a + dir_ac * dist;
        let _ = desired_c;

        // Rotate `root_joint` so bone (A -> B) aligns with (A -> desired_B).
        let cur_ab = (p_b - p_a).normalize();
        let new_ab = (desired_b - p_a).normalize();
        apply_world_delta_to_joint(
            skeleton,
            target.root_joint,
            Quat::from_rotation_arc(cur_ab, new_ab),
            w,
            pose,
            scratch,
        );

        refresh_globals(skeleton, pose, scratch);
        let updated_b = scratch.global_mats[target.mid_joint].w_axis.truncate();
        let updated_c = scratch.global_mats[target.end_joint].w_axis.truncate();
        let cur_bc = updated_c - updated_b;
        let new_bc = desired_c_clamped - updated_b;
        if cur_bc.length_squared() > 1e-10 && new_bc.length_squared() > 1e-10 {
            apply_world_delta_to_joint(
                skeleton,
                target.mid_joint,
                Quat::from_rotation_arc(cur_bc.normalize(), new_bc.normalize()),
                w,
                pose,
                scratch,
            );
        }
    }
}

/// Iterative FABRIK (Forward And Backward Reaching Inverse Kinematics) solver for $N$-joint chains.
#[derive(Debug, Clone, Copy, Default)]
pub struct FabrikSolver;

impl FabrikSolver {
    /// Solves `chain` (ordered root-to-tip indices `chain.len() >= 2`) so the final joint reaches
    /// `target_model_pos` within `tolerance` inside `max_iterations` iterations.
    pub fn solve_into(
        skeleton: &Skeleton,
        chain: &[usize],
        target_model_pos: Vec3,
        max_iterations: usize,
        tolerance: f32,
        pose: &mut PoseBuffer,
        scratch: &mut IkSolveScratch,
    ) {
        if chain.len() < 2
            || !target_model_pos.is_finite()
            || chain
                .iter()
                .any(|&j| j >= skeleton.len() || j >= pose.joints.len())
        {
            return;
        }
        refresh_globals(skeleton, pose, scratch);
        scratch.chain_positions.clear();
        for &j in chain {
            scratch
                .chain_positions
                .push(scratch.global_mats[j].w_axis.truncate());
        }
        scratch.chain_lengths.clear();
        let mut total_len = 0.0f32;
        for pair in scratch.chain_positions.windows(2) {
            let l = (pair[1] - pair[0]).length().max(1e-5);
            scratch.chain_lengths.push(l);
            total_len += l;
        }

        let root_origin = scratch.chain_positions[0];
        let last = chain.len() - 1;
        let tol = tolerance.max(1e-5);
        if (target_model_pos - root_origin).length() >= total_len {
            let dir = (target_model_pos - root_origin).normalize_or_zero();
            if dir.length_squared() > EPSILON {
                for i in 0..last {
                    scratch.chain_positions[i + 1] =
                        scratch.chain_positions[i] + dir * scratch.chain_lengths[i];
                }
            }
        } else {
            let iters = max_iterations.max(1);
            for _ in 0..iters {
                if (scratch.chain_positions[last] - target_model_pos).length() <= tol {
                    break;
                }
                // Backward pass (tip to root)
                scratch.chain_positions[last] = target_model_pos;
                for i in (0..last).rev() {
                    let dir = (scratch.chain_positions[i] - scratch.chain_positions[i + 1])
                        .normalize_or_zero();
                    scratch.chain_positions[i] =
                        scratch.chain_positions[i + 1] + dir * scratch.chain_lengths[i];
                }
                // Forward pass (root locked to origin to tip)
                scratch.chain_positions[0] = root_origin;
                for i in 0..last {
                    let dir = (scratch.chain_positions[i + 1] - scratch.chain_positions[i])
                        .normalize_or_zero();
                    scratch.chain_positions[i + 1] =
                        scratch.chain_positions[i] + dir * scratch.chain_lengths[i];
                }
            }
        }

        // Convert solved chain segment directions back into parent-local joint rotations.
        for i in 0..last {
            refresh_globals(skeleton, pose, scratch);
            let cur_a = scratch.global_mats[chain[i]].w_axis.truncate();
            let cur_b = scratch.global_mats[chain[i + 1]].w_axis.truncate();
            let desired_dir =
                (scratch.chain_positions[i + 1] - scratch.chain_positions[i]).normalize_or_zero();
            let cur_dir = (cur_b - cur_a).normalize_or_zero();
            if cur_dir.length_squared() > 1e-8 && desired_dir.length_squared() > 1e-8 {
                let delta = Quat::from_rotation_arc(cur_dir, desired_dir);
                apply_world_delta_to_joint(skeleton, chain[i], delta, 1.0, pose, scratch);
            }
        }
    }
}

/// Iterative Cyclic Coordinate Descent (CCD) IK solver rotating joints tip-to-root toward target.
#[derive(Debug, Clone, Copy, Default)]
pub struct CcdSolver;

impl CcdSolver {
    /// Iteratively rotates `chain` (`chain.len() >= 2`) from parent-of-tip back to root until the
    /// end-effector reaches `target_model_pos` within `tolerance`.
    pub fn solve_into(
        skeleton: &Skeleton,
        chain: &[usize],
        target_model_pos: Vec3,
        max_iterations: usize,
        tolerance: f32,
        pose: &mut PoseBuffer,
        scratch: &mut IkSolveScratch,
    ) {
        if chain.len() < 2
            || !target_model_pos.is_finite()
            || chain
                .iter()
                .any(|&j| j >= skeleton.len() || j >= pose.joints.len())
        {
            return;
        }
        let end_joint = *chain.last().unwrap_or(&chain[0]);
        let tol = tolerance.max(1e-5);
        let iters = max_iterations.max(1);

        for _ in 0..iters {
            refresh_globals(skeleton, pose, scratch);
            let end_pos = scratch.global_mats[end_joint].w_axis.truncate();
            if (end_pos - target_model_pos).length() <= tol {
                break;
            }
            for &joint_idx in chain[..chain.len() - 1].iter().rev() {
                refresh_globals(skeleton, pose, scratch);
                let j_pos = scratch.global_mats[joint_idx].w_axis.truncate();
                let cur_end = scratch.global_mats[end_joint].w_axis.truncate();
                let to_end = (cur_end - j_pos).normalize_or_zero();
                let to_tgt = (target_model_pos - j_pos).normalize_or_zero();
                if to_end.length_squared() > 1e-8 && to_tgt.length_squared() > 1e-8 {
                    let delta = Quat::from_rotation_arc(to_end, to_tgt);
                    apply_world_delta_to_joint(skeleton, joint_idx, delta, 1.0, pose, scratch);
                }
            }
        }
    }
}

/// Aligns a joint's local forward axis (`aim_axis`) toward a skeleton model-space target point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AimConstraint {
    /// Constrained joint index (e.g., `Head` or turret joint).
    pub joint_index: usize,
    /// Local forward vector aligned toward `target_model_pos`.
    pub local_aim_axis: Vec3,
    /// Target look-at position in model space.
    pub target_model_pos: Vec3,
    /// Blend weight in `[0.0, 1.0]`.
    pub weight: f32,
}

impl AimConstraint {
    /// Applies the aim rotation constraint in place onto `pose`.
    pub fn apply_into(
        &self,
        skeleton: &Skeleton,
        pose: &mut PoseBuffer,
        scratch: &mut IkSolveScratch,
    ) {
        let w = if self.weight.is_finite() {
            self.weight.clamp(0.0, 1.0)
        } else {
            return;
        };
        if w <= EPSILON
            || self.joint_index >= pose.joints.len()
            || !self.target_model_pos.is_finite()
            || self.local_aim_axis.length_squared() <= 1e-8
        {
            return;
        }
        refresh_globals(skeleton, pose, scratch);
        let j_mat = scratch.global_mats[self.joint_index];
        let j_pos = j_mat.w_axis.truncate();
        let (_, j_rot, _) = j_mat.to_scale_rotation_translation();
        let cur_aim =
            (safe_normalize_quat(j_rot) * self.local_aim_axis.normalize()).normalize_or_zero();
        let desired_aim = (self.target_model_pos - j_pos).normalize_or_zero();
        if cur_aim.length_squared() > 1e-8 && desired_aim.length_squared() > 1e-8 {
            let delta = Quat::from_rotation_arc(cur_aim, desired_aim);
            apply_world_delta_to_joint(skeleton, self.joint_index, delta, w, pose, scratch);
        }
    }
}

/// Constrains `joint_index` to follow a weighted blend of multiple parent model-space transforms.
pub fn apply_multi_parent_constraint(
    skeleton: &Skeleton,
    joint_index: usize,
    sources: &[(Mat4, f32)],
    blend_weight: f32,
    pose: &mut PoseBuffer,
    scratch: &mut IkSolveScratch,
) {
    let w = if blend_weight.is_finite() {
        blend_weight.clamp(0.0, 1.0)
    } else {
        return;
    };
    if w <= EPSILON || joint_index >= pose.joints.len() || sources.is_empty() {
        return;
    }

    let mut pos_acc = Vec3::ZERO;
    let mut rot_acc = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    let mut weight_sum = 0.0f32;
    for &(src_mat, sw) in sources {
        if !sw.is_finite() || sw <= EPSILON {
            continue;
        }
        let (_, sr, st) = src_mat.to_scale_rotation_translation();
        let sq = safe_normalize_quat(sr);
        let aligned = if rot_acc.dot(sq) < 0.0 { -sq } else { sq };
        pos_acc += st * sw;
        rot_acc = Quat::from_xyzw(
            rot_acc.x + aligned.x * sw,
            rot_acc.y + aligned.y * sw,
            rot_acc.z + aligned.z * sw,
            rot_acc.w + aligned.w * sw,
        );
        weight_sum += sw;
    }
    if weight_sum <= EPSILON {
        return;
    }
    let target_world_pos = pos_acc / weight_sum;
    let target_world_rot = safe_normalize_quat(rot_acc);

    refresh_globals(skeleton, pose, scratch);
    let parent_mat = skeleton
        .joints
        .get(joint_index)
        .and_then(|j| j.parent_index)
        .and_then(|p| scratch.global_mats.get(p))
        .copied()
        .unwrap_or(Mat4::IDENTITY);
    let inv_parent = parent_mat.inverse();
    let target_local_pos = inv_parent.transform_point3(target_world_pos);
    let (_, parent_rot, _) = parent_mat.to_scale_rotation_translation();
    let target_local_rot =
        safe_normalize_quat(safe_normalize_quat(parent_rot).conjugate() * target_world_rot);

    let dst = &mut pose.joints[joint_index];
    if target_local_pos.is_finite() {
        dst.translation = dst.translation.lerp(target_local_pos, w);
    }
    let aligned_rot = if dst.rotation.dot(target_local_rot) < 0.0 {
        -target_local_rot
    } else {
        target_local_rot
    };
    dst.rotation = safe_normalize_quat(safe_normalize_quat(dst.rotation).slerp(aligned_rot, w));
}

/// Frame-rate-independent exponentially damped follow constraint trailing a `target_joint`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DampedTransformConstraint {
    /// Previously damped local translation.
    pub prev_translation: Vec3,
    /// Previously damped local rotation.
    pub prev_rotation: Quat,
    /// True once initialized from first frame pose.
    pub initialized: bool,
}

impl DampedTransformConstraint {
    /// Updates `constrained_joint` to lag exponentially behind `target_pose` over `dt` seconds
    /// with half-life smoothing constant `damp_time_secs`.
    pub fn update_into(
        &mut self,
        constrained_joint: usize,
        damp_time_secs: f32,
        dt: f32,
        pose: &mut PoseBuffer,
    ) {
        let Some(dst) = pose.joints.get_mut(constrained_joint) else {
            return;
        };
        if !self.initialized || !dt.is_finite() || dt <= 0.0 {
            self.prev_translation = dst.translation;
            self.prev_rotation = safe_normalize_quat(dst.rotation);
            self.initialized = true;
            return;
        }
        let alpha = if !damp_time_secs.is_finite() || damp_time_secs <= 1e-5 {
            1.0
        } else {
            (1.0 - (-dt / damp_time_secs).exp()).clamp(0.0, 1.0)
        };
        let next_t = self.prev_translation.lerp(dst.translation, alpha);
        let mut target_q = safe_normalize_quat(dst.rotation);
        if self.prev_rotation.dot(target_q) < 0.0 {
            target_q = -target_q;
        }
        let next_r = safe_normalize_quat(self.prev_rotation.slerp(target_q, alpha));
        dst.translation = next_t;
        dst.rotation = next_r;
        self.prev_translation = next_t;
        self.prev_rotation = next_r;
    }
}

fn refresh_globals(skeleton: &Skeleton, pose: &PoseBuffer, scratch: &mut IkSolveScratch) {
    scratch.local_mats.clear();
    scratch
        .local_mats
        .extend(pose.joints.iter().take(skeleton.len()).map(|j| j.to_mat4()));
    skeleton.evaluate_global_transforms_into(
        &scratch.local_mats,
        &mut scratch.global_mats,
        &mut scratch.eval_flags,
    );
}

fn apply_world_delta_to_joint(
    skeleton: &Skeleton,
    joint_idx: usize,
    model_delta_rot: Quat,
    weight: f32,
    pose: &mut PoseBuffer,
    scratch: &IkSolveScratch,
) {
    let parent_rot = skeleton
        .joints
        .get(joint_idx)
        .and_then(|j| j.parent_index)
        .and_then(|p| scratch.global_mats.get(p))
        .map_or(Quat::IDENTITY, |m| {
            let (_, r, _) = m.to_scale_rotation_translation();
            safe_normalize_quat(r)
        });
    let scaled_delta = safe_normalize_quat(Quat::IDENTITY.slerp(
        if model_delta_rot.w < 0.0 {
            -model_delta_rot
        } else {
            model_delta_rot
        },
        weight,
    ));
    let local_delta = safe_normalize_quat(parent_rot.conjugate() * scaled_delta * parent_rot);
    pose.joints[joint_idx].rotation =
        safe_normalize_quat(local_delta * safe_normalize_quat(pose.joints[joint_idx].rotation));
}
