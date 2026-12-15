// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure clip import processing passes: loop continuity detection, axis-level `RootMotionMode`
//! extraction/baking, `AdditiveReference` delta baking, and `ConstantStripped` track compression.
//!
//! Shared cleanly between engine-side glTF importers (`ae_assets`) and authoring tools.

use crate::clip::{Keyframe, RotationTrack, VectorTrack, safe_normalize_quat};
use crate::clip_asset::{AdditiveReference, AnimationClipAsset, MorphWeightTrack, RootMotionTrack};
use crate::sampler::{SampledJointPose, sample_clip_stateless, sample_clip_stateless_into};
use crate::skeleton::Skeleton;
use ae_animator::AnimationCodecId;
use glam::{Quat, Vec3};

/// Threshold tolerances governing automatic start-vs-end loop continuity detection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopDetectionConfig {
    /// Maximum Euclidean translation delta between `t=0` and `t=duration` (meters).
    pub position_tolerance: f32,
    /// Maximum geodesic rotation angle between `t=0` and `t=duration` (radians).
    pub rotation_tolerance_rad: f32,
    /// Maximum scale component difference between `t=0` and `t=duration`.
    pub scale_tolerance: f32,
    /// When `true`, ignores root-joint axes configured with `bake_* = false` (locomotion drift).
    pub skip_extracted_root_axes: bool,
}

impl Default for LoopDetectionConfig {
    fn default() -> Self {
        Self {
            position_tolerance: 1e-3,
            rotation_tolerance_rad: 0.02,
            scale_tolerance: 1e-3,
            skip_extracted_root_axes: true,
        }
    }
}

/// Epsilon thresholds and codec selection controlling track keyframe compression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressionConfig {
    /// Target codec written into [`AnimationClipAsset::codec_id`] when stripping applies.
    pub codec: AnimationCodecId,
    /// Translation flatness tolerance in meters.
    pub position_epsilon: f32,
    /// Geodesic angular flatness tolerance in radians (`2 * acos(|q0.dot(q1)|)`).
    pub rotation_epsilon_rad: f32,
    /// Scale vector flatness tolerance.
    pub scale_epsilon: f32,
    /// Morph target weight flatness tolerance.
    pub morph_epsilon: f32,
}

impl Default for CompressionConfig {
    fn default() -> Self {
        Self {
            codec: AnimationCodecId::ConstantStripped,
            position_epsilon: 1e-5,
            rotation_epsilon_rad: 1e-4,
            scale_epsilon: 1e-5,
            morph_epsilon: 1e-5,
        }
    }
}

/// Evaluates whether `clip` forms a continuous cycle between `t = 0.0` and `t = duration_secs`.
///
/// Compares the full pose sampled without loop wrapping at `t = 0.0` vs. `t = duration_secs`
/// so locomotion walk/run cycles with un-baked root translation still qualify when
/// `cfg.skip_extracted_root_axes == true`.
#[must_use]
pub fn detect_clip_loop(
    clip: &AnimationClipAsset,
    skeleton: Option<&Skeleton>,
    cfg: &LoopDetectionConfig,
) -> bool {
    if !clip.duration_secs.is_finite()
        || clip.duration_secs <= 1e-4
        || clip.joint_tracks.is_empty() && clip.morph_tracks.is_empty()
    {
        return false;
    }

    let joint_count = resolved_joint_count(clip, skeleton);
    let morph_count = clip
        .morph_tracks
        .iter()
        .map(|m| m.target_index + 1)
        .max()
        .unwrap_or(0);

    let mut non_loop_view = clip.clone();
    non_loop_view.looping = false;

    let mut pose_start = vec![SampledJointPose::IDENTITY; joint_count];
    let mut pose_end = vec![SampledJointPose::IDENTITY; joint_count];
    let mut morph_start = vec![0.0f32; morph_count];
    let mut morph_end = vec![0.0f32; morph_count];

    sample_clip_stateless_into(
        &non_loop_view,
        skeleton,
        0.0,
        &mut pose_start,
        Some(&mut morph_start),
    );
    sample_clip_stateless_into(
        &non_loop_view,
        skeleton,
        clip.duration_secs,
        &mut pose_end,
        Some(&mut morph_end),
    );

    let mode = clip.root_motion.mode;
    let root_idx = clip.root_motion.root_joint_index;

    for (idx, (a, b)) in pose_start.iter().zip(pose_end.iter()).enumerate() {
        let mut dp = b.translation - a.translation;
        let mut rot_a = a.rotation;
        let mut rot_b = b.rotation;
        if cfg.skip_extracted_root_axes && idx == root_idx {
            if !mode.bake_position_xz {
                dp.x = 0.0;
                dp.z = 0.0;
            }
            if !mode.bake_position_y {
                dp.y = 0.0;
            }
            if !mode.bake_rotation_y {
                let yaw_a = extract_y_yaw_rad(rot_a);
                let yaw_b = extract_y_yaw_rad(rot_b);
                rot_a = safe_normalize_quat(Quat::from_rotation_y(-yaw_a) * rot_a);
                rot_b = safe_normalize_quat(Quat::from_rotation_y(-yaw_b) * rot_b);
            }
        }
        if dp.length() > cfg.position_tolerance {
            return false;
        }
        if geodesic_angle_rad(rot_a, rot_b) > cfg.rotation_tolerance_rad {
            return false;
        }
        if (b.scale - a.scale).abs().max_element() > cfg.scale_tolerance {
            return false;
        }
    }

    for (ma, mb) in morph_start.iter().zip(morph_end.iter()) {
        if (mb - ma).abs() > cfg.scale_tolerance {
            return false;
        }
    }

    true
}

/// Applies `clip.root_motion` (`BakeIntoPose`) rules cleanly on `clip`:
/// - Axes with `bake_* = true` stay baked into the root joint keyframes.
/// - Axes with `bake_* = false` are extracted relative to frame `0` into
///   [`AnimationClipAsset::root_motion_track`] and pinned to frame `0` on the visual root joint
///   so gameplay root-motion integration never double-moves the skeleton mesh.
pub fn bake_root_motion_into_pose(clip: &mut AnimationClipAsset, skeleton: Option<&Skeleton>) {
    let mode = clip.root_motion.mode;
    if mode.bake_position_xz && mode.bake_position_y && mode.bake_rotation_y {
        clip.root_motion_track = None;
        return;
    }

    let root_idx = clip.root_motion.root_joint_index;
    let bind_root = skeleton
        .and_then(|s| s.joints.get(root_idx))
        .map_or(SampledJointPose::IDENTITY, |j| {
            SampledJointPose::from_mat4(j.local_bind_pose)
        });

    let Some(root_track) = clip
        .joint_tracks
        .iter_mut()
        .find(|jt| jt.joint_index == root_idx)
    else {
        clip.root_motion_track = None;
        return;
    };

    let mut extracted = RootMotionTrack::default();
    let extract_t = !mode.bake_position_xz || !mode.bake_position_y;
    if extract_t && let Some(ref mut tr) = root_track.translation {
        let ref_pos = tr
            .keyframes
            .first()
            .map_or(bind_root.translation, |k| k.value);
        let mut rm_keys = Vec::with_capacity(tr.keyframes.len());
        for kf in &mut tr.keyframes {
            let mut delta = Vec3::ZERO;
            if !mode.bake_position_xz {
                delta.x = kf.value.x - ref_pos.x;
                delta.z = kf.value.z - ref_pos.z;
                kf.value.x = ref_pos.x;
                kf.value.z = ref_pos.z;
            }
            if !mode.bake_position_y {
                delta.y = kf.value.y - ref_pos.y;
                kf.value.y = ref_pos.y;
            }
            rm_keys.push(Keyframe {
                time: kf.time,
                value: delta,
            });
        }
        extracted.translation = VectorTrack {
            keyframes: rm_keys,
            interpolation: tr.interpolation,
        };
    }

    if !mode.bake_rotation_y
        && let Some(ref mut rot) = root_track.rotation
    {
        let ref_rot = safe_normalize_quat(
            rot.keyframes
                .first()
                .map_or(bind_root.rotation, |k| k.value),
        );
        let ref_conj = ref_rot.conjugate();
        let mut rm_keys = Vec::with_capacity(rot.keyframes.len());
        for kf in &mut rot.keyframes {
            let full = safe_normalize_quat(kf.value);
            let rel = safe_normalize_quat(full * ref_conj);
            let yaw = extract_y_yaw_rad(rel);
            let yaw_quat = Quat::from_rotation_y(yaw);
            kf.value = safe_normalize_quat(yaw_quat.conjugate() * full);
            rm_keys.push(Keyframe {
                time: kf.time,
                value: yaw_quat,
            });
        }
        extracted.rotation = RotationTrack {
            keyframes: rm_keys,
            interpolation: rot.interpolation,
        };
    }

    clip.root_motion_track = Some(extracted);
}

/// Converts `clip` in-place into an additive delta clip relative to `reference`
/// (`BindPose`, `FirstFrame`, or an external `ClipFrame`).
///
/// Sampling the resulting delta clip and applying it over the reference pose (`ref + delta` for
/// translation, `delta_rot * ref_rot` for rotation, `ref_scale * delta_scale` for scale)
/// reconstructs the original authored animation.
///
/// # Errors
/// Returns an error if `reference` is [`AdditiveReference::ClipFrame`] and `ref_clip` is `None`.
pub fn convert_clip_to_additive(
    clip: &mut AnimationClipAsset,
    skeleton: Option<&Skeleton>,
    reference: AdditiveReference,
    ref_clip: Option<&AnimationClipAsset>,
) -> Result<(), String> {
    if matches!(reference, AdditiveReference::None) {
        return Ok(());
    }

    let joint_count = resolved_joint_count(clip, skeleton);
    let morph_count = clip
        .morph_tracks
        .iter()
        .map(|m| m.target_index + 1)
        .max()
        .unwrap_or(0);

    let (ref_joints, ref_morphs): (Vec<SampledJointPose>, Vec<f32>) = match reference {
        AdditiveReference::None => return Ok(()),
        AdditiveReference::BindPose => {
            let joints = (0..joint_count)
                .map(|j| {
                    skeleton
                        .and_then(|s| s.joints.get(j))
                        .map_or(SampledJointPose::IDENTITY, |joint| {
                            SampledJointPose::from_mat4(joint.local_bind_pose)
                        })
                })
                .collect();
            (joints, vec![0.0; morph_count])
        }
        AdditiveReference::FirstFrame => {
            let mut non_add = clip.clone();
            non_add.additive_reference = AdditiveReference::None;
            let sample = sample_clip_stateless(&non_add, skeleton, 0.0);
            let morphs = (0..morph_count)
                .map(|m| {
                    sample
                        .morphs
                        .iter()
                        .find(|(idx, _)| *idx == m)
                        .map_or(0.0, |(_, w)| *w)
                })
                .collect();
            (sample.joints, morphs)
        }
        AdditiveReference::ClipFrame { time_secs, .. } => {
            let base = ref_clip.ok_or_else(|| {
                "ClipFrame additive baking requires a valid reference clip asset".to_owned()
            })?;
            let sample = sample_clip_stateless(base, skeleton, time_secs);
            let morphs = (0..morph_count)
                .map(|m| {
                    sample
                        .morphs
                        .iter()
                        .find(|(idx, _)| *idx == m)
                        .map_or(0.0, |(_, w)| *w)
                })
                .collect();
            (sample.joints, morphs)
        }
    };

    for jt in &mut clip.joint_tracks {
        let base = ref_joints
            .get(jt.joint_index)
            .copied()
            .unwrap_or(SampledJointPose::IDENTITY);
        if let Some(ref mut tr) = jt.translation {
            for kf in &mut tr.keyframes {
                kf.value -= base.translation;
            }
        }
        if let Some(ref mut rot) = jt.rotation {
            let inv_ref = safe_normalize_quat(base.rotation).conjugate();
            for kf in &mut rot.keyframes {
                let mut delta = safe_normalize_quat(safe_normalize_quat(kf.value) * inv_ref);
                if delta.w < 0.0 {
                    delta = -delta;
                }
                kf.value = delta;
            }
        }
        if let Some(ref mut sc) = jt.scale {
            for kf in &mut sc.keyframes {
                kf.value = safe_div_vec3(kf.value, base.scale);
            }
        }
    }

    for mt in &mut clip.morph_tracks {
        let ref_w = ref_morphs.get(mt.target_index).copied().unwrap_or(0.0);
        for kf in &mut mt.keyframes {
            kf.value -= ref_w;
        }
    }

    clip.additive_reference = reference;
    Ok(())
}

/// Strips redundant static keyframes across joint TRS and morph tracks when `cfg.codec` is
/// [`AnimationCodecId::ConstantStripped`], returning the total number of stripped keyframes.
///
/// Quaternion equality respects antipodal sign equivalence (`q == -q`).
pub fn strip_constant_tracks(clip: &mut AnimationClipAsset, cfg: &CompressionConfig) -> usize {
    if cfg.codec != AnimationCodecId::ConstantStripped {
        return 0;
    }

    let mut removed = 0usize;
    for jt in &mut clip.joint_tracks {
        if let Some(ref mut vt) = jt.translation {
            removed = removed.saturating_add(strip_vec3_track(vt, cfg.position_epsilon));
        }
        if let Some(ref mut rt) = jt.rotation {
            removed = removed.saturating_add(strip_quat_track(rt, cfg.rotation_epsilon_rad));
        }
        if let Some(ref mut sc) = jt.scale {
            removed = removed.saturating_add(strip_vec3_track(sc, cfg.scale_epsilon));
        }
    }
    for mt in &mut clip.morph_tracks {
        removed = removed.saturating_add(strip_morph_track(mt, cfg.morph_epsilon));
    }

    clip.codec_id = AnimationCodecId::ConstantStripped;
    removed
}

fn strip_vec3_track(track: &mut VectorTrack, eps: f32) -> usize {
    if track.keyframes.len() <= 1 {
        return 0;
    }
    let first = track.keyframes[0].value;
    let is_const = track
        .keyframes
        .iter()
        .all(|k| (k.value - first).abs().max_element() <= eps);
    if is_const {
        let count = track.keyframes.len() - 1;
        track.keyframes.truncate(1);
        count
    } else {
        0
    }
}

fn strip_quat_track(track: &mut RotationTrack, eps_rad: f32) -> usize {
    if track.keyframes.len() <= 1 {
        return 0;
    }
    let first = safe_normalize_quat(track.keyframes[0].value);
    let is_const = track
        .keyframes
        .iter()
        .all(|k| geodesic_angle_rad(first, k.value) <= eps_rad);
    if is_const {
        let count = track.keyframes.len() - 1;
        track.keyframes.truncate(1);
        track.keyframes[0].value = first;
        count
    } else {
        0
    }
}

fn strip_morph_track(track: &mut MorphWeightTrack, eps: f32) -> usize {
    if track.keyframes.len() <= 1 {
        return 0;
    }
    let first = track.keyframes[0].value;
    let is_const = track
        .keyframes
        .iter()
        .all(|k| (k.value - first).abs() <= eps);
    if is_const {
        let count = track.keyframes.len() - 1;
        track.keyframes.truncate(1);
        count
    } else {
        0
    }
}

#[inline]
fn resolved_joint_count(clip: &AnimationClipAsset, skeleton: Option<&Skeleton>) -> usize {
    let min_from_tracks = clip
        .joint_tracks
        .iter()
        .map(|jt| jt.joint_index + 1)
        .max()
        .unwrap_or(0);
    skeleton.map_or(min_from_tracks, |s| s.len().max(min_from_tracks))
}

#[inline]
fn geodesic_angle_rad(a: Quat, b: Quat) -> f32 {
    let qa = safe_normalize_quat(a);
    let qb = safe_normalize_quat(b);
    let dot = qa.dot(qb).abs().clamp(0.0, 1.0);
    2.0 * dot.acos()
}

#[inline]
fn extract_y_yaw_rad(q: Quat) -> f32 {
    let n = safe_normalize_quat(q);
    // Project onto XZ-plane twist around +Y without Euler gimbal flip.
    let twist = Quat::from_xyzw(0.0, n.y, 0.0, n.w);
    if twist.length_squared() <= 1e-12 {
        return 0.0;
    }
    let norm = twist.normalize();
    let sin_half = norm.y;
    let cos_half = norm.w;
    2.0 * sin_half.atan2(cos_half)
}

#[inline]
fn safe_div_vec3(num: Vec3, den: Vec3) -> Vec3 {
    Vec3::new(
        if den.x.abs() > 1e-5 {
            num.x / den.x
        } else {
            1.0
        },
        if den.y.abs() > 1e-5 {
            num.y / den.y
        } else {
            1.0
        },
        if den.z.abs() > 1e-5 {
            num.z / den.z
        } else {
            1.0
        },
    )
}
