// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven humanoid bone role mapping (`RigAvatar`), global rest-pose delta retargeting,
//! `root_scale` translation scaling, offline clip conversion, and foot-lock clamping.

use crate::clip::{Keyframe, RotationTrack, VectorTrack, safe_normalize_quat};
use crate::clip_asset::{AdditiveReference, AnimationClipAsset, JointTransformTracks};
use crate::cursor_sampler::{ClipSamplingCursor, sample_clip_cached_into};
use crate::pose::PoseBuffer;
use crate::sampler::SampledJointPose;
use crate::skeleton::Skeleton;
use ae_animator::{StableClipId, stable_guid_from_bytes};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

const MIN_REST_HEIGHT: f32 = 1e-3;
const MAX_ROOT_SCALE: f32 = 16.0;

/// Data-driven anatomical bone roles decouple retargeting from authored bone names (Rule 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum HumanoidBoneRole {
    /// Character ground/root reference joint (index `0` when separated from hips).
    Root,
    /// Pelvis / center-of-mass joint receiving scaled vertical/horizontal translations.
    Hips,
    /// Lower lumbar spine joint.
    Spine,
    /// Mid thoracic spine joint.
    Chest,
    /// Upper thoracic chest joint.
    UpperChest,
    /// Neck joint.
    Neck,
    /// Head joint.
    Head,
    /// Left clavicle / shoulder.
    LeftShoulder,
    /// Left humerus / upper arm.
    LeftUpperArm,
    /// Left forearm / lower arm.
    LeftLowerArm,
    /// Left wrist / hand.
    LeftHand,
    /// Right clavicle / shoulder.
    RightShoulder,
    /// Right humerus / upper arm.
    RightUpperArm,
    /// Right forearm / lower arm.
    RightLowerArm,
    /// Right wrist / hand.
    RightHand,
    /// Left thigh / upper leg.
    LeftUpperLeg,
    /// Left shin / lower leg.
    LeftLowerLeg,
    /// Left ankle / foot.
    LeftFoot,
    /// Left toe base.
    LeftToes,
    /// Right thigh / upper leg.
    RightUpperLeg,
    /// Right shin / lower leg.
    RightLowerLeg,
    /// Right ankle / foot.
    RightFoot,
    /// Right toe base.
    RightToes,
    /// Game-specific accessory or tail role slot keyed by explicit integer ID.
    Auxiliary(u16),
}

/// Strategy governing translation transfer when retargeting across differently proportioned rigs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum RetargetTranslationMode {
    /// Preserves the target skeleton's local bind-pose bone lengths (`Limbs` default).
    #[default]
    SkeletonBindPose,
    /// Scales the source animation offset relative to rest pose by `root_scale` (`Hips` default).
    AnimationScaled,
    /// Copies raw source local translation offset directly without proportional scaling.
    TranslateFromSource,
}

/// Single explicit link between a [`HumanoidBoneRole`] and a skeleton joint index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RigBoneMapping {
    /// Logical humanoid or auxiliary role.
    pub role: HumanoidBoneRole,
    /// Index into the owning [`Skeleton::joints`] array.
    pub joint_index: usize,
    /// Translation rule applied to this bone during offline clip baking and runtime retargeting.
    pub translation_mode: RetargetTranslationMode,
}

impl RigBoneMapping {
    /// Constructs a mapping picking standard defaults (`AnimationScaled` for `Hips`,
    /// `SkeletonBindPose` for limbs/spine).
    #[must_use]
    pub const fn new(role: HumanoidBoneRole, joint_index: usize) -> Self {
        let translation_mode = match role {
            HumanoidBoneRole::Hips => RetargetTranslationMode::AnimationScaled,
            _ => RetargetTranslationMode::SkeletonBindPose,
        };
        Self {
            role,
            joint_index,
            translation_mode,
        }
    }

    /// Overrides the [`RetargetTranslationMode`] for this bone mapping.
    #[must_use]
    pub const fn with_translation_mode(mut self, mode: RetargetTranslationMode) -> Self {
        self.translation_mode = mode;
        self
    }
}

/// Precomputed skeleton avatar metadata mapping bones cleanly by [`HumanoidBoneRole`] alongside
/// cached global rest-pose orientations and pelvis height for proportional root-motion scaling.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RigAvatar {
    /// Explicit role-to-joint bindings sorted deterministically by `role`.
    pub mappings: Vec<RigBoneMapping>,
    /// Global rest-pose orientations per skeleton joint (`Quat::IDENTITY` if uncomputed).
    pub rest_global_rotations: Vec<Quat>,
    /// Global rest-pose local bind positions per skeleton joint in meters.
    pub rest_global_positions: Vec<Vec3>,
    /// Vertical height of the mapped `Hips` joint in rest pose (`>= MIN_REST_HEIGHT`).
    pub hips_rest_height: f32,
}

impl RigAvatar {
    /// Builds a [`RigAvatar`] from `skeleton` and explicit [`RigBoneMapping`] entries, precomputing
    /// global rest orientations and hips rest height deterministically.
    #[must_use]
    pub fn from_mappings(skeleton: &Skeleton, mut mappings: Vec<RigBoneMapping>) -> Self {
        mappings.retain(|m| m.joint_index < skeleton.len());
        mappings.sort_by_key(|m| m.role);
        mappings.dedup_by_key(|m| m.role);

        let local_mats: Vec<Mat4> = skeleton.joints.iter().map(|j| j.local_bind_pose).collect();
        let globals = skeleton.evaluate_global_transforms(&local_mats);
        let mut rest_global_rotations = Vec::with_capacity(globals.len());
        let mut rest_global_positions = Vec::with_capacity(globals.len());
        for g in &globals {
            let (_, r, t) = g.to_scale_rotation_translation();
            rest_global_rotations.push(safe_normalize_quat(r));
            rest_global_positions.push(if t.is_finite() { t } else { Vec3::ZERO });
        }

        let hips_height = mappings
            .iter()
            .find(|m| m.role == HumanoidBoneRole::Hips)
            .and_then(|m| rest_global_positions.get(m.joint_index))
            .map_or(1.0, |p| p.y.abs().max(MIN_REST_HEIGHT));

        Self {
            mappings,
            rest_global_rotations,
            rest_global_positions,
            hips_rest_height: hips_height,
        }
    }

    /// Resolves the [`RigBoneMapping`] associated with `role` via binary search.
    #[must_use]
    pub fn find_role(&self, role: HumanoidBoneRole) -> Option<RigBoneMapping> {
        let idx = self.mappings.binary_search_by_key(&role, |m| m.role).ok()?;
        Some(self.mappings[idx])
    }

    /// Resolves joint index mapped to `role`, if any.
    #[must_use]
    pub fn joint_for(&self, role: HumanoidBoneRole) -> Option<usize> {
        self.find_role(role).map(|m| m.joint_index)
    }

    /// Computes proportional height ratio (`self.hips_rest_height / source.hips_rest_height`)
    /// clamped safely for scaling root motion and hip translations.
    #[must_use]
    pub fn root_scale_from(&self, source: &Self) -> f32 {
        let src_h = if source.hips_rest_height.is_finite() {
            source.hips_rest_height.max(MIN_REST_HEIGHT)
        } else {
            1.0
        };
        let dst_h = if self.hips_rest_height.is_finite() {
            self.hips_rest_height.max(MIN_REST_HEIGHT)
        } else {
            1.0
        };
        (dst_h / src_h).clamp(0.05, MAX_ROOT_SCALE)
    }
}

/// Reusable scratch workspace eliminating heap allocations during runtime pose retargeting.
#[derive(Debug, Clone, Default)]
pub struct RetargetScratch {
    src_local_mats: Vec<Mat4>,
    src_global_mats: Vec<Mat4>,
    src_eval_flags: Vec<bool>,
    dst_global_rots: Vec<Quat>,
    dst_global_computed: Vec<bool>,
    role_deltas: Vec<(HumanoidBoneRole, Quat, Vec3, RetargetTranslationMode)>,
}

/// Transfers a live source `PoseBuffer` (authored for `src_skeleton` / `src_avatar`) onto
/// `dst_pose` (`dst_skeleton` / `dst_avatar`), compensating for arbitrary bone roll / T-vs-A rest
/// pose differences and scaling `Hips` translation by `dst_avatar.root_scale_from(src_avatar)`.
///
/// Zero per-frame heap allocations once scratch vectors reach joint capacity.
pub fn retarget_pose_into(
    src_avatar: &RigAvatar,
    src_skeleton: &Skeleton,
    src_pose: &PoseBuffer,
    dst_avatar: &RigAvatar,
    dst_skeleton: &Skeleton,
    dst_pose: &mut PoseBuffer,
    scratch: &mut RetargetScratch,
) {
    let src_count = src_skeleton.len();
    let dst_count = dst_skeleton.len();
    if src_count == 0 || dst_count == 0 {
        return;
    }

    dst_pose.reset_to_bind_pose(dst_skeleton, src_pose.morph_weights.len());
    let copy_m = dst_pose
        .morph_weights
        .len()
        .min(src_pose.morph_weights.len());
    dst_pose.morph_weights[..copy_m].copy_from_slice(&src_pose.morph_weights[..copy_m]);

    scratch.src_local_mats.clear();
    for (idx, joint) in src_skeleton.joints.iter().enumerate().take(src_count) {
        let m = src_pose
            .joints
            .get(idx)
            .map_or(joint.local_bind_pose, |j| j.to_mat4());
        scratch.src_local_mats.push(m);
    }
    src_skeleton.evaluate_global_transforms_into(
        &scratch.src_local_mats,
        &mut scratch.src_global_mats,
        &mut scratch.src_eval_flags,
    );

    let root_scale = dst_avatar.root_scale_from(src_avatar);
    scratch.role_deltas.clear();
    for src_map in &src_avatar.mappings {
        let Some(&src_anim_g) = scratch.src_global_mats.get(src_map.joint_index) else {
            continue;
        };
        let (_, src_anim_rot, _) = src_anim_g.to_scale_rotation_translation();
        let src_rest_rot = src_avatar
            .rest_global_rotations
            .get(src_map.joint_index)
            .copied()
            .unwrap_or(Quat::IDENTITY);
        let world_delta_rot =
            safe_normalize_quat(safe_normalize_quat(src_anim_rot) * src_rest_rot.conjugate());

        let src_rest_local =
            SampledJointPose::from_mat4(src_skeleton.joints[src_map.joint_index].local_bind_pose);
        let src_anim_local_t = src_pose
            .joints
            .get(src_map.joint_index)
            .map_or(src_rest_local.translation, |j| j.translation);
        let local_t_offset = src_anim_local_t - src_rest_local.translation;
        scratch.role_deltas.push((
            src_map.role,
            world_delta_rot,
            local_t_offset,
            src_map.translation_mode,
        ));
    }

    // Solve destination joints topologically: compute target world rotation for mapped roles, keep
    // bind local rotation for unmapped bones, and convert back to parent-local quaternions.
    scratch.dst_global_rots.resize(dst_count, Quat::IDENTITY);
    scratch.dst_global_computed.resize(dst_count, false);
    scratch.dst_global_computed.fill(false);

    // Apply mapped deltas directly onto destination joint local transforms in parent-before-child
    // order (using bounded sweeps so arbitrary joint ordering stays valid).
    for _ in 0..dst_count {
        let mut progressed = false;
        for dst_idx in 0..dst_count {
            if scratch.dst_global_computed[dst_idx] {
                continue;
            }
            let parent_ready = match dst_skeleton.joints[dst_idx].parent_index {
                Some(p) if p < dst_count && p != dst_idx => scratch.dst_global_computed[p],
                _ => true,
            };
            if !parent_ready {
                continue;
            }
            let parent_g_rot = dst_skeleton.joints[dst_idx]
                .parent_index
                .filter(|&p| p < dst_count && p != dst_idx)
                .map_or(Quat::IDENTITY, |p| scratch.dst_global_rots[p]);

            let mapped_role = dst_avatar
                .mappings
                .iter()
                .find(|m| m.joint_index == dst_idx);

            let bind_local =
                SampledJointPose::from_mat4(dst_skeleton.joints[dst_idx].local_bind_pose);
            if let Some(dst_map) = mapped_role
                && let Some(&(_, world_delta_rot, local_t_offset, src_t_mode)) = scratch
                    .role_deltas
                    .iter()
                    .find(|(r, _, _, _)| *r == dst_map.role)
            {
                let dst_rest_g_rot = dst_avatar
                    .rest_global_rotations
                    .get(dst_idx)
                    .copied()
                    .unwrap_or_else(|| safe_normalize_quat(parent_g_rot * bind_local.rotation));
                let target_g_rot = safe_normalize_quat(world_delta_rot * dst_rest_g_rot);
                let mut local_r = safe_normalize_quat(parent_g_rot.conjugate() * target_g_rot);
                if local_r.dot(bind_local.rotation) < 0.0 {
                    local_r = -local_r;
                }
                dst_pose.joints[dst_idx].rotation = local_r;
                scratch.dst_global_rots[dst_idx] = target_g_rot;

                let effective_mode = match dst_map.translation_mode {
                    RetargetTranslationMode::SkeletonBindPose => src_t_mode,
                    other => other,
                };
                match effective_mode {
                    RetargetTranslationMode::SkeletonBindPose => {}
                    RetargetTranslationMode::AnimationScaled => {
                        dst_pose.joints[dst_idx].translation =
                            bind_local.translation + local_t_offset * root_scale;
                    }
                    RetargetTranslationMode::TranslateFromSource => {
                        dst_pose.joints[dst_idx].translation =
                            bind_local.translation + local_t_offset;
                    }
                }
            } else {
                scratch.dst_global_rots[dst_idx] =
                    safe_normalize_quat(parent_g_rot * safe_normalize_quat(bind_local.rotation));
            }
            scratch.dst_global_computed[dst_idx] = true;
            progressed = true;
        }
        if !progressed {
            break;
        }
    }
}

/// Scales a source world/local root motion displacement vector using `dst_avatar.root_scale_from`.
#[inline]
#[must_use]
pub fn retarget_root_translation(
    src_avatar: &RigAvatar,
    dst_avatar: &RigAvatar,
    translation: Vec3,
) -> Vec3 {
    let scale = dst_avatar.root_scale_from(src_avatar);
    let out = translation * scale;
    if out.is_finite() { out } else { Vec3::ZERO }
}

/// Bakes an offline/imported `.aeanim` [`AnimationClipAsset`] from `src_avatar`/`src_skeleton` into
/// a target clip targeting `dst_avatar`/`dst_skeleton` at `sample_rate_hz`, scaling any
/// `root_motion_track` by `root_scale` and enforcing [`RetargetTranslationMode`] per bone.
#[must_use]
pub fn retarget_clip_asset(
    src_clip: &AnimationClipAsset,
    src_avatar: &RigAvatar,
    src_skeleton: &Skeleton,
    dst_avatar: &RigAvatar,
    dst_skeleton: &Skeleton,
    sample_rate_hz: f32,
) -> AnimationClipAsset {
    let rate = if sample_rate_hz.is_finite() {
        sample_rate_hz.clamp(10.0, 240.0)
    } else {
        30.0
    };
    let dur = if src_clip.duration_secs.is_finite() && src_clip.duration_secs > 1e-4 {
        src_clip.duration_secs
    } else {
        1.0
    };
    let steps = ((dur * rate).ceil() as usize).max(2);

    let new_guid = StableClipId(stable_guid_from_bytes(
        &[
            &src_clip.guid.0.to_le_bytes()[..],
            &dst_avatar.mappings.len().to_le_bytes()[..],
        ]
        .concat(),
    ));
    let mut dst_clip = AnimationClipAsset::new(new_guid, src_clip.name.clone(), dur);
    dst_clip.looping = src_clip.looping;
    dst_clip.sample_rate_hz = rate;
    dst_clip.root_motion = src_clip.root_motion;
    dst_clip.additive_reference = AdditiveReference::None;
    dst_clip.events = src_clip.events.clone();
    dst_clip.event_windows = src_clip.event_windows.clone();
    dst_clip.sync_markers = src_clip.sync_markers.clone();
    dst_clip.morph_tracks = src_clip.morph_tracks.clone();
    dst_clip.float_curves = src_clip.float_curves.clone();

    let scale = dst_avatar.root_scale_from(src_avatar);
    if let Some(ref rm) = src_clip.root_motion_track {
        let mut cloned_rm = rm.clone();
        for kf in &mut cloned_rm.translation.keyframes {
            kf.value *= scale;
        }
        dst_clip.root_motion_track = Some(cloned_rm);
    }

    let dst_joint_count = dst_skeleton.len();
    let mut trans_kfs: Vec<Vec<Keyframe<Vec3>>> = vec![Vec::with_capacity(steps); dst_joint_count];
    let mut rot_kfs: Vec<Vec<Keyframe<Quat>>> = vec![Vec::with_capacity(steps); dst_joint_count];

    let mut src_pose = PoseBuffer::with_counts(src_skeleton.len(), src_clip.morph_tracks.len());
    let mut dst_pose = PoseBuffer::with_counts(dst_joint_count, src_clip.morph_tracks.len());
    let mut cursor = ClipSamplingCursor::new();
    let mut scratch = RetargetScratch::default();

    for i in 0..=steps {
        let t = ((i as f32 / steps as f32) * dur).min(dur);
        sample_clip_cached_into(
            src_clip,
            Some(src_skeleton),
            t,
            None,
            &mut cursor,
            &mut src_pose,
        );
        retarget_pose_into(
            src_avatar,
            src_skeleton,
            &src_pose,
            dst_avatar,
            dst_skeleton,
            &mut dst_pose,
            &mut scratch,
        );
        for j in 0..dst_joint_count {
            trans_kfs[j].push(Keyframe {
                time: t,
                value: dst_pose.joints[j].translation,
            });
            rot_kfs[j].push(Keyframe {
                time: t,
                value: dst_pose.joints[j].rotation,
            });
        }
    }

    for m in &dst_avatar.mappings {
        let j = m.joint_index;
        let name = dst_skeleton
            .joints
            .get(j)
            .map_or_else(String::new, |jt| jt.name.clone());
        let needs_trans = m.translation_mode != RetargetTranslationMode::SkeletonBindPose;
        dst_clip.joint_tracks.push(JointTransformTracks {
            joint_index: j,
            joint_name: name,
            translation: needs_trans.then(|| VectorTrack {
                keyframes: std::mem::take(&mut trans_kfs[j]),
                interpolation: crate::clip::Interpolation::Linear,
            }),
            rotation: Some(RotationTrack {
                keyframes: std::mem::take(&mut rot_kfs[j]),
                interpolation: crate::clip::Interpolation::Linear,
            }),
            scale: None,
        });
    }
    dst_clip
}
