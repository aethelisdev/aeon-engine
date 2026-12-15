// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Hint-less stateless clip sampling (`sample_clip_stateless` and zero-allocation
//! `sample_clip_stateless_into`) evaluated directly from `.aeanim` keyframe channels.
//!
//! Used by the Faz 5 import pipeline (loop detection, additive baking, reference sampling) and
//! validation tests without depending on Faz 6 `PoseBuffer` or cursor-hint caches.

use crate::clip::safe_normalize_quat;
use crate::clip_asset::{AdditiveReference, AnimationClipAsset};
use crate::skeleton::Skeleton;
use ae_animator::CompiledFloatCurve;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Evaluated local joint transform (Translation, Rotation, Scale) in parent bone space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SampledJointPose {
    /// Local translation `[x, y, z]`.
    pub translation: Vec3,
    /// Normalized local orientation quaternion.
    pub rotation: Quat,
    /// Local non-uniform scale `[x, y, z]`.
    pub scale: Vec3,
}

impl Default for SampledJointPose {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl SampledJointPose {
    /// Identity local transform (`Vec3::ZERO`, `Quat::IDENTITY`, `Vec3::ONE`).
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// Decomposes a local affine matrix into a sanitized [`SampledJointPose`].
    #[must_use]
    pub fn from_mat4(mat: Mat4) -> Self {
        let (scale, rotation, translation) = mat.to_scale_rotation_translation();
        Self {
            translation: if translation.is_finite() {
                translation
            } else {
                Vec3::ZERO
            },
            rotation: safe_normalize_quat(rotation),
            scale: if scale.is_finite() { scale } else { Vec3::ONE },
        }
    }

    /// Composes this local TRS pose into a 4x4 homogeneous transform matrix.
    #[must_use]
    pub fn to_mat4(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            self.scale,
            safe_normalize_quat(self.rotation),
            self.translation,
        )
    }
}

/// Complete snapshot returned by [`sample_clip_stateless`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatelessPoseSample {
    /// Sampled local TRS pose per joint index `0..joint_count`.
    pub joints: Vec<SampledJointPose>,
    /// Evaluated morph target weights indexed alongside [`AnimationClipAsset::morph_tracks`].
    pub morphs: Vec<(usize, f32)>,
    /// Evaluated custom scalar curve `(name, value)` pairs at normalized playback time.
    pub curves: Vec<(String, f32)>,
}

/// Normalizes `time_secs` cleanly inside `[0.0, duration_secs]` respecting `looping` and
/// guarding against negative times, zero durations, and `NaN` / `±inf` inputs.
#[inline]
#[must_use]
pub fn normalize_sample_time(duration_secs: f32, looping: bool, time_secs: f32) -> f32 {
    if !time_secs.is_finite() || !duration_secs.is_finite() || duration_secs <= 1e-6 {
        return 0.0;
    }
    if looping {
        time_secs.rem_euclid(duration_secs)
    } else {
        time_secs.clamp(0.0, duration_secs)
    }
}

/// Initializes `out_joints` from bind pose (or identity delta for additive clips) and samples all
/// matching tracks from `clip` at `time_secs` with **zero heap allocations**.
///
/// Out-of-bounds joint or morph indices are safely ignored without panicking.
pub fn sample_clip_stateless_into(
    clip: &AnimationClipAsset,
    skeleton: Option<&Skeleton>,
    time_secs: f32,
    out_joints: &mut [SampledJointPose],
    mut out_morphs: Option<&mut [f32]>,
) {
    let is_additive = !matches!(clip.additive_reference, AdditiveReference::None);
    for (idx, dst) in out_joints.iter_mut().enumerate() {
        *dst = if is_additive {
            SampledJointPose::IDENTITY
        } else if let Some(joint) = skeleton.and_then(|s| s.joints.get(idx)) {
            SampledJointPose::from_mat4(joint.local_bind_pose)
        } else {
            SampledJointPose::IDENTITY
        };
    }

    if let Some(morph_slice) = out_morphs.as_deref_mut() {
        morph_slice.fill(0.0);
    }

    let sample_t = normalize_sample_time(clip.duration_secs, clip.looping, time_secs);
    for track in &clip.joint_tracks {
        let Some(dst) = out_joints.get_mut(track.joint_index) else {
            continue;
        };
        if let Some(ref vt) = track.translation {
            let v = vt.sample(sample_t);
            if v.is_finite() {
                dst.translation = v;
            }
        }
        if let Some(ref rt) = track.rotation {
            dst.rotation = rt.sample(sample_t);
        }
        if let Some(ref sc) = track.scale {
            let v = sc.sample(sample_t);
            if v.is_finite() {
                dst.scale = v;
            }
        }
    }

    if let Some(morph_slice) = out_morphs {
        for mt in &clip.morph_tracks {
            if let Some(slot) = morph_slice.get_mut(mt.target_index) {
                *slot = mt.sample(sample_t);
            }
        }
    }
}

/// Evaluates `clip` without mutable cursor hints, returning joints, morph weights, and custom curves.
///
/// Always produces bit-identical output regardless of prior playback history.
#[must_use]
pub fn sample_clip_stateless(
    clip: &AnimationClipAsset,
    skeleton: Option<&Skeleton>,
    time_secs: f32,
) -> StatelessPoseSample {
    let min_from_tracks = clip
        .joint_tracks
        .iter()
        .map(|jt| jt.joint_index + 1)
        .max()
        .unwrap_or(0);
    let joint_count = skeleton.map_or(min_from_tracks, |s| s.len().max(min_from_tracks));
    let mut joints = vec![SampledJointPose::IDENTITY; joint_count];

    let max_morph_idx = clip
        .morph_tracks
        .iter()
        .map(|mt| mt.target_index + 1)
        .max()
        .unwrap_or(0);
    let mut morph_weights = vec![0.0; max_morph_idx];

    sample_clip_stateless_into(
        clip,
        skeleton,
        time_secs,
        &mut joints,
        Some(&mut morph_weights),
    );

    let morphs = clip
        .morph_tracks
        .iter()
        .map(|mt| {
            let val = morph_weights.get(mt.target_index).copied().unwrap_or(0.0);
            (mt.target_index, val)
        })
        .collect();

    let norm_t = if clip.duration_secs.is_finite() && clip.duration_secs > 1e-6 {
        (normalize_sample_time(clip.duration_secs, clip.looping, time_secs) / clip.duration_secs)
            .clamp(0.0, 1.0)
    } else {
        0.0
    };
    let curves = clip
        .float_curves
        .iter()
        .map(|fc| {
            let compiled = CompiledFloatCurve {
                curve_id: ae_animator::CurveId::INVALID,
                keys: fc.keys.clone(),
            };
            (fc.name.clone(), compiled.sample(norm_t))
        })
        .collect();

    StatelessPoseSample {
        joints,
        morphs,
        curves,
    }
}

/// Samples extracted continuous root-motion translation and rotation at `time_secs`,
/// returning `(Vec3::ZERO, Quat::IDENTITY)` when no un-baked root motion track exists.
#[must_use]
pub fn sample_root_motion_track(clip: &AnimationClipAsset, time_secs: f32) -> (Vec3, Quat) {
    let Some(ref rm) = clip.root_motion_track else {
        return (Vec3::ZERO, Quat::IDENTITY);
    };
    let sample_t = normalize_sample_time(clip.duration_secs, clip.looping, time_secs);
    let tr = rm.translation.sample(sample_t);
    let rot = rm.rotation.sample(sample_t);
    (
        if tr.is_finite() { tr } else { Vec3::ZERO },
        safe_normalize_quat(rot),
    )
}
