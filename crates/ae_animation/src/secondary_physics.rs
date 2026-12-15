// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Secondary procedural physics (`SpringBoneSolver` with Verlet integration & collision spheres),
//! forearm/thigh `Twist / Roll` bone distribution (`decompose_swing_twist`), and partial active
//! ragdoll `PhysicsPoseBlend`.

use crate::clip::safe_normalize_quat;
use crate::ik::IkSolveScratch;
use crate::pose::{JointMask, POSE_WEIGHT_EPSILON, PoseBuffer, shortest_path_slerp};
use crate::sampler::SampledJointPose;
use crate::skeleton::Skeleton;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

const EPSILON: f32 = 1e-5;

/// Spherical collider boundary evaluated in skeleton model space for `SpringBone` deflection.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpringColliderSphere {
    /// Center joint index in the owning skeleton (`None` = fixed model origin `(0, 0, 0)`).
    pub parent_joint: Option<usize>,
    /// Local offset from `parent_joint` in meters.
    pub local_offset: Vec3,
    /// Collision sphere radius in meters (`> 0.0`).
    pub radius: f32,
}

/// Configuration for a single spring-bone segment simulating hair, cloth tails, or accessories.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpringBoneChain {
    /// Ordered joint indices along the kinematic spring chain (`>= 2` recommended: root -> tip).
    pub joints: Vec<usize>,
    /// Return stiffness toward the rest animation pose (`0.0..=1.0`, higher = stiffer).
    pub stiffness: f32,
    /// Velocity damping factor (`0.0..=1.0`, higher = faster decay).
    pub damping: f32,
    /// Constant model-space acceleration vector (e.g., `(0.0, -9.81, 0.0)` gravity in m/s²).
    pub gravity: Vec3,
    /// Effective collision radius around each simulated tip joint in meters.
    pub bone_radius: f32,
}

impl Default for SpringBoneChain {
    fn default() -> Self {
        Self {
            joints: Vec::new(),
            stiffness: 0.25,
            damping: 0.4,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            bone_radius: 0.03,
        }
    }
}

/// Persistent Verlet state for one chain inside [`SpringBoneSolver`].
#[derive(Debug, Clone, Default, PartialEq)]
struct SpringChainState {
    prev_tail_pos: Vec<Vec3>,
    curr_tail_pos: Vec<Vec3>,
    initialized: bool,
}

/// Secondary motion solver updating hair/cape/accessory bone chains over variable `dt` with
/// sphere collision avoidance and bone-length preservation.
#[derive(Debug, Clone, Default)]
pub struct SpringBoneSolver {
    states: Vec<SpringChainState>,
    world_spheres: Vec<(Vec3, f32)>,
}

impl SpringBoneSolver {
    /// Creates an empty [`SpringBoneSolver`] initialized cleanly on first frame.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets dynamic Verlet history so chains re-initialize from the current animation pose.
    pub fn reset(&mut self) {
        self.states.clear();
    }

    /// Advances all configured [`SpringBoneChain`] segments in `pose` over `dt` seconds against
    /// `colliders` and writes resulting local rotations back into `pose`.
    pub fn step_into(
        &mut self,
        skeleton: &Skeleton,
        chains: &[SpringBoneChain],
        colliders: &[SpringColliderSphere],
        dt: f32,
        pose: &mut PoseBuffer,
        scratch: &mut IkSolveScratch,
    ) {
        if chains.is_empty() || skeleton.is_empty() || pose.joints.is_empty() {
            return;
        }
        let safe_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.1)
        } else {
            return;
        };

        refresh_pose_globals(skeleton, pose, scratch);
        self.resolve_world_spheres(colliders, &scratch.global_mats);

        if self.states.len() != chains.len() {
            self.states
                .resize(chains.len(), SpringChainState::default());
        }

        for (chain_idx, chain) in chains.iter().enumerate() {
            if chain.joints.len() < 2
                || chain
                    .joints
                    .iter()
                    .any(|&j| j >= skeleton.len() || j >= pose.joints.len())
            {
                continue;
            }
            step_single_chain(
                skeleton,
                chain,
                &mut self.states[chain_idx],
                &self.world_spheres,
                safe_dt,
                pose,
                scratch,
            );
        }
    }

    fn resolve_world_spheres(&mut self, colliders: &[SpringColliderSphere], globals: &[Mat4]) {
        self.world_spheres.clear();
        for c in colliders {
            if !c.radius.is_finite() || c.radius <= 0.0 || !c.local_offset.is_finite() {
                continue;
            }
            let center = c
                .parent_joint
                .and_then(|j| globals.get(j))
                .map_or(c.local_offset, |m| m.transform_point3(c.local_offset));
            self.world_spheres.push((center, c.radius));
        }
    }
}

fn step_single_chain(
    skeleton: &Skeleton,
    chain: &SpringBoneChain,
    state: &mut SpringChainState,
    spheres: &[(Vec3, f32)],
    dt: f32,
    pose: &mut PoseBuffer,
    scratch: &mut IkSolveScratch,
) {
    let seg_count = chain.joints.len() - 1;
    if !state.initialized || state.curr_tail_pos.len() != seg_count {
        state.prev_tail_pos.clear();
        state.curr_tail_pos.clear();
        for i in 0..seg_count {
            let child_pos = scratch.global_mats[chain.joints[i + 1]].w_axis.truncate();
            state.prev_tail_pos.push(child_pos);
            state.curr_tail_pos.push(child_pos);
        }
        state.initialized = true;
        return;
    }

    let stiffness = if chain.stiffness.is_finite() {
        chain.stiffness.clamp(0.0, 1.0)
    } else {
        0.25
    };
    let damping = if chain.damping.is_finite() {
        chain.damping.clamp(0.0, 1.0)
    } else {
        0.4
    };
    let gravity = if chain.gravity.is_finite() {
        chain.gravity
    } else {
        Vec3::ZERO
    };
    let bone_r = if chain.bone_radius.is_finite() {
        chain.bone_radius.max(0.0)
    } else {
        0.0
    };
    let dt_sq = dt * dt;

    for i in 0..seg_count {
        refresh_pose_globals(skeleton, pose, scratch);
        let head_idx = chain.joints[i];
        let tail_idx = chain.joints[i + 1];

        let head_pos = scratch.global_mats[head_idx].w_axis.truncate();
        let target_tail_pos = scratch.global_mats[tail_idx].w_axis.truncate();
        let rest_dir = target_tail_pos - head_pos;
        let seg_len = rest_dir.length();
        if seg_len <= EPSILON {
            continue;
        }

        let cur = state.curr_tail_pos[i];
        let prev = state.prev_tail_pos[i];
        let velocity = (cur - prev) * (1.0 - damping);
        let stiffness_pull = (target_tail_pos - cur) * stiffness;
        let mut next = cur + velocity + stiffness_pull + gravity * dt_sq;

        // Alternately project bone length and sphere colliders to satisfy both without jitter.
        for _ in 0..2 {
            let dir = (next - head_pos).normalize_or_zero();
            next = if dir.length_squared() > EPSILON {
                head_pos + dir * seg_len
            } else {
                target_tail_pos
            };
            for &(center, s_radius) in spheres {
                let min_dist = s_radius + bone_r;
                let offset = next - center;
                let dist_sq = offset.length_squared();
                if dist_sq < min_dist * min_dist {
                    let push_dir = if dist_sq > 1e-8 {
                        offset / dist_sq.sqrt()
                    } else {
                        Vec3::Y
                    };
                    next = center + push_dir * min_dist;
                }
            }
        }

        state.prev_tail_pos[i] = cur;
        state.curr_tail_pos[i] = next;

        // Align head bone rotation from animated rest segment toward simulated tail position.
        let cur_dir = rest_dir.normalize();
        let sim_dir = (next - head_pos).normalize_or_zero();
        if sim_dir.length_squared() > EPSILON {
            let model_delta = Quat::from_rotation_arc(cur_dir, sim_dir);
            let parent_rot = skeleton
                .joints
                .get(head_idx)
                .and_then(|j| j.parent_index)
                .and_then(|p| scratch.global_mats.get(p))
                .map_or(Quat::IDENTITY, |m| {
                    let (_, r, _) = m.to_scale_rotation_translation();
                    safe_normalize_quat(r)
                });
            let local_delta =
                safe_normalize_quat(parent_rot.conjugate() * model_delta * parent_rot);
            pose.joints[head_idx].rotation = safe_normalize_quat(
                local_delta * safe_normalize_quat(pose.joints[head_idx].rotation),
            );
        }
    }
}

/// Factors unit quaternion `q` into `(swing, twist)` around `twist_axis` such that
/// `q == swing * twist` and `twist` rotates purely around `twist_axis`.
#[must_use]
pub fn decompose_swing_twist(q: Quat, twist_axis: Vec3) -> (Quat, Quat) {
    let nq = safe_normalize_quat(q);
    if twist_axis.length_squared() <= 1e-8 {
        return (nq, Quat::IDENTITY);
    }
    let axis = twist_axis.normalize();
    let v = Vec3::new(nq.x, nq.y, nq.z);
    let proj = axis * v.dot(axis);
    let mut twist = Quat::from_xyzw(proj.x, proj.y, proj.z, nq.w);
    if twist.length_squared() <= 1e-10 {
        twist = Quat::IDENTITY;
    } else {
        twist = twist.normalize();
    }
    let swing = safe_normalize_quat(nq * twist.conjugate());
    (swing, twist)
}

/// Configuration distributing rotational twist from a driving limb joint (e.g. `Hand`/`Wrist`)
/// across one or more forearm/thigh roll joints to eliminate candy-wrapper collapse.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TwistBoneSpec {
    /// Twist source joint index (e.g. `Hand` relative to `LowerArm`).
    pub source_joint: usize,
    /// Roll/twist bone joint index receiving proportional twist.
    pub target_joint: usize,
    /// Local twist axis along the parent limb bone (e.g. `+Y` or `+X`).
    pub twist_axis: Vec3,
    /// Fraction of source twist applied onto `target_joint` (`0.0..=1.0`, e.g. `0.5`).
    pub weight: f32,
}

/// Distributes source joint axial twist across roll bones using `decompose_swing_twist`.
pub fn apply_twist_distribution(
    skeleton: &Skeleton,
    specs: &[TwistBoneSpec],
    pose: &mut PoseBuffer,
) {
    let count = pose.joints.len().min(skeleton.len());
    for spec in specs {
        if spec.source_joint >= count
            || spec.target_joint >= count
            || !spec.weight.is_finite()
            || spec.twist_axis.length_squared() <= 1e-8
        {
            continue;
        }
        let w = spec.weight.clamp(-1.0, 1.0);
        let src_rest =
            SampledJointPose::from_mat4(skeleton.joints[spec.source_joint].local_bind_pose);
        let src_anim = safe_normalize_quat(pose.joints[spec.source_joint].rotation);
        let src_delta =
            safe_normalize_quat(src_anim * safe_normalize_quat(src_rest.rotation).conjugate());

        let (_, mut twist) = decompose_swing_twist(src_delta, spec.twist_axis);
        if twist.w < 0.0 {
            twist = -twist;
        }
        let scaled_twist = if w >= 0.0 {
            shortest_path_slerp(Quat::IDENTITY, twist, w)
        } else {
            shortest_path_slerp(Quat::IDENTITY, twist.conjugate(), -w)
        };
        let dst_rest =
            SampledJointPose::from_mat4(skeleton.joints[spec.target_joint].local_bind_pose);
        pose.joints[spec.target_joint].rotation =
            safe_normalize_quat(scaled_twist * safe_normalize_quat(dst_rest.rotation));
    }
}

/// Partial active-ragdoll blender interpolating kinematic `animated_pose` toward dynamic
/// `physics_pose` in place using `global_weight` and optional per-joint [`JointMask`].
pub fn blend_physics_pose_into(
    animated_pose: &mut PoseBuffer,
    physics_pose: &PoseBuffer,
    global_weight: f32,
    mask: Option<&JointMask>,
) {
    let base_w = if global_weight.is_finite() {
        global_weight.clamp(0.0, 1.0)
    } else {
        return;
    };
    if base_w <= POSE_WEIGHT_EPSILON {
        return;
    }
    let count = animated_pose.joints.len().min(physics_pose.joints.len());
    for idx in 0..count {
        let w = (base_w * mask.map_or(1.0, |m| m.weight(idx))).clamp(0.0, 1.0);
        if w <= POSE_WEIGHT_EPSILON {
            continue;
        }
        let dst = &mut animated_pose.joints[idx];
        let phys = physics_pose.joints[idx];
        if phys.translation.is_finite() {
            dst.translation = dst.translation.lerp(phys.translation, w);
        }
        dst.rotation = shortest_path_slerp(dst.rotation, phys.rotation, w);
        if phys.scale.is_finite() {
            dst.scale = dst.scale.lerp(phys.scale, w);
        }
    }
}

fn refresh_pose_globals(skeleton: &Skeleton, pose: &PoseBuffer, scratch: &mut IkSolveScratch) {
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
