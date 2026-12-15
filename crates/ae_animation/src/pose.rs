// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime 3D pose buffers, bone masks, per-bone blend profiles, mirroring, and quaternion-safe
//! additive/override compositing primitives.

use crate::clip::safe_normalize_quat;
use crate::sampler::SampledJointPose;
use crate::skeleton::Skeleton;
use crate::skinning::{SkinningPalette, compute_skinning_matrices_into};
use ae_animator::AdditiveSpace;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Minimum blending weight considered non-negligible during pose accumulation.
pub const POSE_WEIGHT_EPSILON: f32 = 1e-5;

/// Reusable runtime local-space skeletal pose plus parallel morph-target weights.
///
/// Designed for zero per-frame heap allocation once initialized to match a character's skeleton
/// joint count and mesh morph target count.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PoseBuffer {
    /// Local TRS transforms indexed identically to [`Skeleton::joints`].
    pub joints: Vec<SampledJointPose>,
    /// Morph-target weights indexed identically to mesh blend-shape target indices.
    pub morph_weights: Vec<f32>,
}

impl PoseBuffer {
    /// Allocates a [`PoseBuffer`] pre-sized for `joint_count` joints and `morph_count` targets.
    #[must_use]
    pub fn with_counts(joint_count: usize, morph_count: usize) -> Self {
        Self {
            joints: vec![SampledJointPose::IDENTITY; joint_count],
            morph_weights: vec![0.0; morph_count],
        }
    }

    /// Resizes buffers in place to match `joint_count` and `morph_count` without shrinking capacity.
    pub fn resize(&mut self, joint_count: usize, morph_count: usize) {
        self.joints.resize(joint_count, SampledJointPose::IDENTITY);
        self.morph_weights.resize(morph_count, 0.0);
    }

    /// Ensures capacities match `skeleton` and resets all joints to local bind pose and morphs to
    /// `0.0` without allocating after initial warm-up.
    pub fn reset_to_bind_pose(&mut self, skeleton: &Skeleton, morph_count: usize) {
        let count = skeleton.len();
        self.joints.resize(count, SampledJointPose::IDENTITY);
        for (dst, joint) in self.joints.iter_mut().zip(&skeleton.joints) {
            *dst = SampledJointPose::from_mat4(joint.local_bind_pose);
        }
        self.morph_weights.resize(morph_count, 0.0);
        self.morph_weights.fill(0.0);
    }

    /// Resets all joints to identity delta TRS and all morph weights to `0.0` (`Additive` base).
    pub fn reset_to_identity(&mut self, joint_count: usize, morph_count: usize) {
        self.joints.resize(joint_count, SampledJointPose::IDENTITY);
        self.joints.fill(SampledJointPose::IDENTITY);
        self.morph_weights.resize(morph_count, 0.0);
        self.morph_weights.fill(0.0);
    }

    /// Zeroes joint vectors and quaternions (`0, 0, 0, 0`) prior to normalized weighted summing.
    pub fn zero_for_accumulation(&mut self, joint_count: usize, morph_count: usize) {
        let zero_pose = SampledJointPose {
            translation: Vec3::ZERO,
            rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            scale: Vec3::ZERO,
        };
        self.joints.resize(joint_count, zero_pose);
        self.joints.fill(zero_pose);
        self.morph_weights.resize(morph_count, 0.0);
        self.morph_weights.fill(0.0);
    }

    /// Copies contents from `other` into `self` reusing existing buffer heap capacity.
    pub fn copy_from(&mut self, other: &Self) {
        self.joints
            .resize(other.joints.len(), SampledJointPose::IDENTITY);
        self.joints.copy_from_slice(&other.joints);
        self.morph_weights.resize(other.morph_weights.len(), 0.0);
        self.morph_weights.copy_from_slice(&other.morph_weights);
    }

    /// Computes final global matrices and GPU skinning palette using caller scratch buffers with
    /// zero heap allocations on steady frames.
    pub fn evaluate_skinning_into(
        &self,
        skeleton: &Skeleton,
        local_mats_scratch: &mut Vec<Mat4>,
        globals_scratch: &mut Vec<Mat4>,
        eval_flags_scratch: &mut Vec<bool>,
        palette_out: &mut SkinningPalette,
    ) {
        let count = skeleton.len();
        local_mats_scratch.clear();
        for idx in 0..count {
            let local_mat = self.joints.get(idx).map_or_else(
                || {
                    skeleton
                        .joints
                        .get(idx)
                        .map_or(Mat4::IDENTITY, |j| j.local_bind_pose)
                },
                |pose| pose.to_mat4(),
            );
            local_mats_scratch.push(local_mat);
        }
        skeleton.evaluate_global_transforms_into(
            local_mats_scratch,
            globals_scratch,
            eval_flags_scratch,
        );
        compute_skinning_matrices_into(skeleton, globals_scratch, palette_out);
    }
}

/// Captured pose plus instantaneous linear/angular velocities used to seed `Inertialization`
/// transitions or store pose state without external velocity caches.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SnapshotPose {
    /// Local TRS transforms at capture time.
    pub pose: PoseBuffer,
    /// Estimated linear translation velocity per joint in `m/s`.
    pub linear_velocities: Vec<Vec3>,
    /// Estimated exponential-map angular velocity vector (`axis * rad/s`) per joint.
    pub angular_velocities: Vec<Vec3>,
    /// Estimated local scale rate of change (`1/s`) per joint.
    pub scale_velocities: Vec<Vec3>,
    /// Estimated morph weight rate of change (`1/s`) per morph channel.
    pub morph_velocities: Vec<f32>,
}

impl SnapshotPose {
    /// Captures pose transforms and computes clamped $C^1$ finite-difference velocities between
    /// `previous` and `current` over `dt` seconds without reallocating buffers.
    pub fn capture_with_velocity(
        &mut self,
        previous: Option<&PoseBuffer>,
        current: &PoseBuffer,
        dt: f32,
    ) {
        self.pose.copy_from(current);
        let j_count = current.joints.len();
        let m_count = current.morph_weights.len();
        self.linear_velocities.resize(j_count, Vec3::ZERO);
        self.angular_velocities.resize(j_count, Vec3::ZERO);
        self.scale_velocities.resize(j_count, Vec3::ZERO);
        self.morph_velocities.resize(m_count, 0.0);

        let Some(prev) = previous else {
            self.linear_velocities.fill(Vec3::ZERO);
            self.angular_velocities.fill(Vec3::ZERO);
            self.scale_velocities.fill(Vec3::ZERO);
            self.morph_velocities.fill(0.0);
            return;
        };
        if !dt.is_finite() || dt <= 1e-5 {
            self.linear_velocities.fill(Vec3::ZERO);
            self.angular_velocities.fill(Vec3::ZERO);
            self.scale_velocities.fill(Vec3::ZERO);
            self.morph_velocities.fill(0.0);
            return;
        }
        let inv_dt = dt.recip();
        for idx in 0..j_count {
            let cur_j = current.joints[idx];
            if let Some(&prev_j) = prev.joints.get(idx) {
                self.linear_velocities[idx] =
                    sanitize_vec3((cur_j.translation - prev_j.translation) * inv_dt);
                self.scale_velocities[idx] = sanitize_vec3((cur_j.scale - prev_j.scale) * inv_dt);
                let q_cur = safe_normalize_quat(cur_j.rotation);
                let q_prev = safe_normalize_quat(prev_j.rotation);
                let mut q_delta = q_cur * q_prev.conjugate();
                if q_delta.w < 0.0 {
                    q_delta = -q_delta;
                }
                let (axis, angle) = q_delta.to_axis_angle();
                let clamped_angle = if angle.is_finite() { angle } else { 0.0 };
                self.angular_velocities[idx] = sanitize_vec3(axis * (clamped_angle * inv_dt));
            } else {
                self.linear_velocities[idx] = Vec3::ZERO;
                self.angular_velocities[idx] = Vec3::ZERO;
                self.scale_velocities[idx] = Vec3::ZERO;
            }
        }
        for idx in 0..m_count {
            let cur_w = current.morph_weights[idx];
            let prev_w = prev.morph_weights.get(idx).copied().unwrap_or(cur_w);
            let v = (cur_w - prev_w) * inv_dt;
            self.morph_velocities[idx] = if v.is_finite() { v } else { 0.0 };
        }
    }
}

/// Per-joint layer influence weights in `[0.0, 1.0]` used for masked partial-skeleton blending.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JointMask {
    /// Clamped per-joint weights matching skeleton joint indices.
    pub weights: Vec<f32>,
}

impl JointMask {
    /// Builds a uniform mask assigning `weight` (clamped to `[0.0, 1.0]`) to `joint_count` joints.
    #[must_use]
    pub fn uniform(joint_count: usize, weight: f32) -> Self {
        let w = sanitize_unit(weight);
        Self {
            weights: vec![w; joint_count],
        }
    }

    /// Builds a mask from arbitrary per-joint weights, sanitizing and clamping into `[0.0, 1.0]`.
    #[must_use]
    pub fn from_weights(weights: Vec<f32>) -> Self {
        Self {
            weights: weights.into_iter().map(sanitize_unit).collect(),
        }
    }

    /// Builds a hierarchical subtree mask setting `weight` on `root_joint_index` and all recursive
    /// descendants in `skeleton`, leaving all other joints at `0.0`.
    #[must_use]
    pub fn from_subtree(skeleton: &Skeleton, root_joint_index: usize, weight: f32) -> Self {
        let count = skeleton.len();
        let mut weights = vec![0.0f32; count];
        if root_joint_index >= count {
            return Self { weights };
        }
        let w = sanitize_unit(weight);
        let mut active = vec![false; count];
        active[root_joint_index] = true;
        weights[root_joint_index] = w;
        // Multiple bounded sweeps accommodate skeletons whose joints are not topologically sorted.
        for _ in 0..count {
            let mut changed = false;
            for (idx, joint) in skeleton.joints.iter().enumerate() {
                if !active[idx]
                    && let Some(parent) = joint.parent_index
                    && parent < count
                    && active[parent]
                {
                    active[idx] = true;
                    weights[idx] = w;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        Self { weights }
    }

    /// Returns the influence weight for `joint_idx` (`0.0` when `joint_idx` exceeds mask bounds).
    #[inline]
    #[must_use]
    pub fn weight(&self, joint_idx: usize) -> f32 {
        self.weights.get(joint_idx).copied().unwrap_or(0.0)
    }
}

/// Per-joint transition duration multiplier profile enabling staggered blend/inertialization rates
/// across extremities versus trunk joints.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BlendProfile {
    /// Positive duration scaling factor per joint (`1.0` = nominal transition duration).
    pub duration_scales: Vec<f32>,
}

impl BlendProfile {
    /// Constructs a [`BlendProfile`] from per-joint duration multipliers (sanitized to `>= 0.0`).
    #[must_use]
    pub fn from_scales(scales: Vec<f32>) -> Self {
        Self {
            duration_scales: scales
                .into_iter()
                .map(|s| if s.is_finite() { s.max(0.0) } else { 1.0 })
                .collect(),
        }
    }

    /// Computes effective transition duration in seconds for `joint_idx`.
    #[inline]
    #[must_use]
    pub fn effective_duration(&self, joint_idx: usize, base_duration: f32) -> f32 {
        let base = if base_duration.is_finite() {
            base_duration.max(0.0)
        } else {
            0.0
        };
        let scale = self.duration_scales.get(joint_idx).copied().unwrap_or(1.0);
        base * scale
    }
}

/// Symmetric left/right joint index permutation table used when `ClipSample::mirror` is enabled.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MirrorJointMap {
    /// `swap_joint[i]` gives the mirrored partner joint index for joint `i`.
    pub swap_joint: Vec<usize>,
}

impl MirrorJointMap {
    /// Constructs an identity mirror map for `joint_count` joints (no index swapping, only X mirror).
    #[must_use]
    pub fn identity(joint_count: usize) -> Self {
        Self {
            swap_joint: (0..joint_count).collect(),
        }
    }

    /// Mirrors `src` across the sagittal (`YZ`) plane into `dst` safely.
    pub fn mirror_into(&self, src: &PoseBuffer, dst: &mut PoseBuffer) {
        let count = src.joints.len();
        dst.joints.resize(count, SampledJointPose::IDENTITY);
        for (i, out_pose) in dst.joints.iter_mut().enumerate() {
            let partner = self
                .swap_joint
                .get(i)
                .copied()
                .filter(|&p| p < count)
                .unwrap_or(i);
            let p = src.joints[partner];
            let q = safe_normalize_quat(p.rotation);
            // YZ-plane reflection flips x translation and negates Y, Z rotation components.
            *out_pose = SampledJointPose {
                translation: Vec3::new(-p.translation.x, p.translation.y, p.translation.z),
                rotation: safe_normalize_quat(Quat::from_xyzw(q.x, -q.y, -q.z, q.w)),
                scale: p.scale,
            };
        }
        dst.morph_weights.resize(src.morph_weights.len(), 0.0);
        dst.morph_weights.copy_from_slice(&src.morph_weights);
    }
}

/// Performs shortest-path spherical linear interpolation between normalized quaternions.
///
/// Flips `b` into `a`'s hemisphere whenever `a.dot(b) < 0.0` to guarantee the shortest arc.
#[inline]
#[must_use]
pub fn shortest_path_slerp(a: Quat, b: Quat, t: f32) -> Quat {
    let qa = safe_normalize_quat(a);
    let mut qb = safe_normalize_quat(b);
    if qa.dot(qb) < 0.0 {
        qb = -qb;
    }
    let alpha = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    safe_normalize_quat(qa.slerp(qb, alpha))
}

/// Accumulates `sample * weight` into a running sum buffer while enforcing consistent quaternion
/// hemisphere alignment (`accum.dot(sample) >= 0.0`).
pub fn weighted_accumulate_pose(
    accum: &mut PoseBuffer,
    total_weight: &mut f32,
    sample: &PoseBuffer,
    weight: f32,
) {
    if !weight.is_finite() || weight <= POSE_WEIGHT_EPSILON {
        return;
    }
    let count = accum.joints.len().min(sample.joints.len());
    for idx in 0..count {
        let s = sample.joints[idx];
        let a = &mut accum.joints[idx];
        a.translation += s.translation * weight;
        a.scale += s.scale * weight;
        let sq = safe_normalize_quat(s.rotation);
        let sq_aligned = if a.rotation.dot(sq) < 0.0 { -sq } else { sq };
        a.rotation = Quat::from_xyzw(
            a.rotation.x + sq_aligned.x * weight,
            a.rotation.y + sq_aligned.y * weight,
            a.rotation.z + sq_aligned.z * weight,
            a.rotation.w + sq_aligned.w * weight,
        );
    }
    let m_count = accum.morph_weights.len().min(sample.morph_weights.len());
    for idx in 0..m_count {
        let mw = sample.morph_weights[idx];
        if mw.is_finite() {
            accum.morph_weights[idx] += mw * weight;
        }
    }
    *total_weight += weight;
}

/// Normalizes accumulated vectors, quaternions, and morph weights produced by
/// [`weighted_accumulate_pose`].
pub fn finalize_weighted_pose(accum: &mut PoseBuffer, total_weight: f32) {
    if !total_weight.is_finite() || total_weight <= POSE_WEIGHT_EPSILON {
        return;
    }
    let inv = total_weight.recip();
    for joint in &mut accum.joints {
        joint.translation *= inv;
        joint.scale *= inv;
        joint.rotation = safe_normalize_quat(joint.rotation);
    }
    for mw in &mut accum.morph_weights {
        *mw *= inv;
    }
}

/// Blends `overlay` onto `base` in place according to `alpha` (`[0.0, 1.0]`) and an optional
/// per-joint [`JointMask`].
pub fn blend_override_masked(
    base: &mut PoseBuffer,
    overlay: &PoseBuffer,
    alpha: f32,
    mask: Option<&JointMask>,
) {
    let base_alpha = sanitize_unit(alpha);
    if base_alpha <= POSE_WEIGHT_EPSILON {
        return;
    }
    let count = base.joints.len().min(overlay.joints.len());
    for idx in 0..count {
        let w = (base_alpha * mask.map_or(1.0, |m| m.weight(idx))).clamp(0.0, 1.0);
        if w <= POSE_WEIGHT_EPSILON {
            continue;
        }
        let b = &mut base.joints[idx];
        let o = overlay.joints[idx];
        b.translation = b.translation.lerp(o.translation, w);
        b.rotation = shortest_path_slerp(b.rotation, o.rotation, w);
        b.scale = b.scale.lerp(o.scale, w);
    }
    if mask.is_none() {
        let m_count = base.morph_weights.len().min(overlay.morph_weights.len());
        for idx in 0..m_count {
            let bw = base.morph_weights[idx];
            let ow = overlay.morph_weights[idx];
            if ow.is_finite() {
                base.morph_weights[idx] = bw + (ow - bw) * base_alpha;
            }
        }
    }
}

/// Scratch workspace reused by [`apply_additive_pose`] to eliminate mesh-space heap allocations.
#[derive(Debug, Default, Clone)]
pub struct AdditiveMeshScratch {
    /// Local matrices evaluated prior to mesh-space delta injection.
    pub local_mats: Vec<Mat4>,
    /// Global joint matrices evaluated from `base`.
    pub global_mats: Vec<Mat4>,
    /// Evaluation memoization flags for topological traversal.
    pub eval_flags: Vec<bool>,
}

/// Composites an additive delta `PoseBuffer` onto `base` in either local bone space or character
/// mesh orientation space while respecting optional joint masks.
pub fn apply_additive_pose(
    base: &mut PoseBuffer,
    additive: &PoseBuffer,
    weight: f32,
    space: AdditiveSpace,
    mask: Option<&JointMask>,
    skeleton: Option<&Skeleton>,
    scratch: &mut AdditiveMeshScratch,
) {
    let base_w = sanitize_unit(weight);
    if base_w <= POSE_WEIGHT_EPSILON {
        return;
    }
    let count = base.joints.len().min(additive.joints.len());
    let use_mesh = space == AdditiveSpace::Mesh && skeleton.is_some();

    if use_mesh && let Some(skel) = skeleton {
        scratch.local_mats.clear();
        scratch
            .local_mats
            .extend(base.joints.iter().take(skel.len()).map(|j| j.to_mat4()));
        skel.evaluate_global_transforms_into(
            &scratch.local_mats,
            &mut scratch.global_mats,
            &mut scratch.eval_flags,
        );
    }

    for idx in 0..count {
        let w = (base_w * mask.map_or(1.0, |m| m.weight(idx))).clamp(0.0, 1.0);
        if w <= POSE_WEIGHT_EPSILON {
            continue;
        }
        let d = additive.joints[idx];
        let b = &mut base.joints[idx];
        b.translation += d.translation * w;
        b.scale *= Vec3::ONE.lerp(d.scale, w);

        let scaled_delta_r = shortest_path_slerp(Quat::IDENTITY, d.rotation, w);
        if use_mesh && let Some(skel) = skeleton {
            let parent_global_rot = skel
                .joints
                .get(idx)
                .and_then(|j| j.parent_index)
                .and_then(|p| scratch.global_mats.get(p))
                .map_or(Quat::IDENTITY, |m| {
                    let (_, r, _) = m.to_scale_rotation_translation();
                    safe_normalize_quat(r)
                });
            // Transform character/mesh-space delta back into parent-local space.
            let local_delta = parent_global_rot.conjugate() * scaled_delta_r * parent_global_rot;
            b.rotation = safe_normalize_quat(local_delta * safe_normalize_quat(b.rotation));
        } else {
            b.rotation = safe_normalize_quat(scaled_delta_r * safe_normalize_quat(b.rotation));
        }
    }

    let m_count = base.morph_weights.len().min(additive.morph_weights.len());
    for idx in 0..m_count {
        let dw = additive.morph_weights[idx];
        if dw.is_finite() {
            base.morph_weights[idx] += dw * base_w;
        }
    }
}

#[inline]
fn sanitize_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn sanitize_vec3(v: Vec3) -> Vec3 {
    if v.is_finite() { v } else { Vec3::ZERO }
}
