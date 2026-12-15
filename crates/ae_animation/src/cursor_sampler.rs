// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! $O(1)$ cache-hinted clip channel sampling and runtime 2D Delaunay Blend Space evaluation.

use crate::clip_asset::{AdditiveReference, AnimationClipAsset};
use crate::pose::{
    MirrorJointMap, POSE_WEIGHT_EPSILON, PoseBuffer, finalize_weighted_pose,
    weighted_accumulate_pose,
};
use crate::sampler::{SampledJointPose, normalize_sample_time};
use crate::skeleton::Skeleton;
use ae_animator::{ClipSlotId, CompiledBlendSpace2D};

/// Monotonic/seek-coherent keyframe cursor hints for a single joint TRS bundle.
///
/// Cursors are pure acceleration hints: mutating or zeroing them alters lookup speed only and
/// never changes sampled joint transforms.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JointTrackCursor {
    /// Cached interval cursor for the translation vector track.
    pub translation: u32,
    /// Cached interval cursor for the quaternion rotation track.
    pub rotation: u32,
    /// Cached interval cursor for the scale vector track.
    pub scale: u32,
}

/// Per-clip channel acceleration cache storing the latest keyframe interval indices across all
/// joint TRS tracks and morph-target curves without touching snapshot serialization.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipSamplingCursor {
    /// Parallel cursors indexed by `clip.joint_tracks[i]`.
    pub joint_cursors: Vec<JointTrackCursor>,
    /// Parallel cursors indexed by `clip.morph_tracks[i]`.
    pub morph_cursors: Vec<u32>,
    /// Temporary mirror scratch reused when `mirror` is enabled without heap churn.
    pub(crate) unmirrored_scratch: Option<PoseBuffer>,
}

impl ClipSamplingCursor {
    /// Allocates an empty cursor cache sized on first clip evaluation.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets all cached channel hints back to `0` (`cold` state) while preserving heap capacity.
    pub fn reset_hints(&mut self) {
        self.joint_cursors.fill(JointTrackCursor::default());
        self.morph_cursors.fill(0);
    }
}

fn ensure_cursor_len(
    joint_cursors: &mut Vec<JointTrackCursor>,
    morph_cursors: &mut Vec<u32>,
    joint_tracks: usize,
    morph_tracks: usize,
) {
    if joint_cursors.len() != joint_tracks {
        joint_cursors.resize(joint_tracks, JointTrackCursor::default());
    }
    if morph_cursors.len() != morph_tracks {
        morph_cursors.resize(morph_tracks, 0);
    }
}

/// Samples `clip` at `time_secs` into pre-allocated `out` using per-channel `cursor_hint` caching
/// and optional sagittal pose mirroring, executing zero per-frame heap allocations after warmup.
///
/// Output matches [`crate::sampler::sample_clip_stateless_into`] bit-for-bit regardless of
/// whether `cursor` is cold or warm when `mirror` is `None`.
pub fn sample_clip_cached_into(
    clip: &AnimationClipAsset,
    skeleton: Option<&Skeleton>,
    time_secs: f32,
    mirror: Option<&MirrorJointMap>,
    cursor: &mut ClipSamplingCursor,
    out: &mut PoseBuffer,
) {
    if let Some(mirror_map) = mirror {
        let joint_count = out.joints.len();
        let morph_count = out.morph_weights.len();
        let scratch = cursor
            .unmirrored_scratch
            .get_or_insert_with(|| PoseBuffer::with_counts(joint_count, morph_count));
        scratch.resize(joint_count, morph_count);
        sample_clip_slices_into(
            clip,
            skeleton,
            time_secs,
            &mut cursor.joint_cursors,
            &mut cursor.morph_cursors,
            scratch,
        );
        if let Some(ref src) = cursor.unmirrored_scratch {
            mirror_map.mirror_into(src, out);
        }
    } else {
        sample_clip_slices_into(
            clip,
            skeleton,
            time_secs,
            &mut cursor.joint_cursors,
            &mut cursor.morph_cursors,
            out,
        );
    }
}

fn sample_clip_slices_into(
    clip: &AnimationClipAsset,
    skeleton: Option<&Skeleton>,
    time_secs: f32,
    joint_cursors: &mut Vec<JointTrackCursor>,
    morph_cursors: &mut Vec<u32>,
    out: &mut PoseBuffer,
) {
    let is_additive = !matches!(clip.additive_reference, AdditiveReference::None);
    if is_additive {
        out.joints.fill(SampledJointPose::IDENTITY);
    } else {
        for (idx, dst) in out.joints.iter_mut().enumerate() {
            *dst = skeleton
                .and_then(|s| s.joints.get(idx))
                .map_or(SampledJointPose::IDENTITY, |joint| {
                    SampledJointPose::from_mat4(joint.local_bind_pose)
                });
        }
    }
    out.morph_weights.fill(0.0);

    let local_time = normalize_sample_time(clip.duration_secs, clip.looping, time_secs);
    ensure_cursor_len(
        joint_cursors,
        morph_cursors,
        clip.joint_tracks.len(),
        clip.morph_tracks.len(),
    );

    for (jt, jc) in clip.joint_tracks.iter().zip(joint_cursors.iter_mut()) {
        let Some(dst) = out.joints.get_mut(jt.joint_index) else {
            continue;
        };
        if let Some(ref tr) = jt.translation {
            dst.translation = tr.sample_with_cursor(local_time, &mut jc.translation);
        }
        if let Some(ref rot) = jt.rotation {
            dst.rotation = rot.sample_with_cursor(local_time, &mut jc.rotation);
        }
        if let Some(ref sc) = jt.scale {
            dst.scale = sc.sample_with_cursor(local_time, &mut jc.scale);
        }
    }

    for (mt, mc) in clip.morph_tracks.iter().zip(morph_cursors.iter_mut()) {
        if let Some(dst) = out.morph_weights.get_mut(mt.target_index) {
            *dst = mt.sample_with_cursor(local_time, mc);
        }
    }
}

/// Reusable workspace buffers eliminating allocations during runtime 2D Blend Space evaluation.
#[derive(Debug, Clone, Default)]
pub struct BlendSpace2DEvalScratch {
    /// Active `(ClipSlotId, blend_weight, clip_speed)` weights emitted by Delaunay barycentrics.
    pub weights: Vec<(ClipSlotId, f32, f32)>,
    /// Temporary sampled pose buffer for each contributing point clip.
    pub sample_pose: PoseBuffer,
}

impl BlendSpace2DEvalScratch {
    /// Allocates scratch buffers pre-sized for `joint_count` joints and `morph_count` morphs.
    #[must_use]
    pub fn with_counts(joint_count: usize, morph_count: usize) -> Self {
        Self {
            weights: Vec::with_capacity(4),
            sample_pose: PoseBuffer::with_counts(joint_count, morph_count),
        }
    }
}

/// Parameter bundle passed to [`sample_blend_space_2d_into`] for $O(1)$ Delaunay sampling.
pub struct BlendSpace2DSampleParams<'a> {
    /// Optional skeleton providing bind pose defaults for unanimated joints.
    pub skeleton: Option<&'a Skeleton>,
    /// 2D blend space coordinates `[x, y]`.
    pub param_xy: [f32; 2],
    /// Phase-locked normalized playback cycle `[0.0, 1.0)` shared across sync group points.
    pub normalized_phase: f32,
}

/// Evaluates `blend_space` at 2D parameter `(param_x, param_y)` using `last_triangle_hint` for
/// $O(1)$ Delaunay localization (clamped to convex hull edges outside the mesh) and phase-locked
/// `normalized_phase` across all contributing clips (`SyncGroup`).
///
/// Computes weighted blend duration (`leader_speed` scaled) in seconds returned alongside the
/// blended [`PoseBuffer`] using zero heap allocations once warmed up.
pub fn sample_blend_space_2d_into<'a, F>(
    blend_space: &CompiledBlendSpace2D,
    params: &BlendSpace2DSampleParams<'_>,
    last_triangle_hint: &mut u32,
    resolve_clip: F,
    cursors: &mut [ClipSamplingCursor],
    scratch: &mut BlendSpace2DEvalScratch,
    out: &mut PoseBuffer,
) -> f32
where
    F: Fn(ClipSlotId) -> Option<&'a AnimationClipAsset>,
{
    let skeleton = params.skeleton;
    let joint_count = out.joints.len();
    let morph_count = out.morph_weights.len();
    scratch.sample_pose.resize(joint_count, morph_count);
    blend_space.sample_weights(params.param_xy, last_triangle_hint, &mut scratch.weights);

    if scratch.weights.is_empty() {
        if let Some(skel) = skeleton {
            out.reset_to_bind_pose(skel, morph_count);
        } else {
            out.reset_to_identity(joint_count, morph_count);
        }
        return 0.0;
    }

    let safe_phase = if params.normalized_phase.is_finite() {
        params.normalized_phase.rem_euclid(1.0)
    } else {
        0.0
    };

    out.zero_for_accumulation(joint_count, morph_count);
    let mut total_w = 0.0f32;
    let mut weighted_duration = 0.0f32;

    for &(clip_slot, w, local_speed) in &scratch.weights {
        if !w.is_finite() || w <= POSE_WEIGHT_EPSILON {
            continue;
        }
        let Some(clip) = resolve_clip(clip_slot) else {
            continue;
        };
        let duration = if clip.duration_secs.is_finite() && clip.duration_secs > 1e-4 {
            clip.duration_secs
        } else {
            1.0
        };
        let safe_speed = if local_speed.is_finite() && local_speed.abs() > 1e-4 {
            local_speed.abs()
        } else {
            1.0
        };
        weighted_duration += (duration / safe_speed) * w;

        let t_secs = safe_phase * duration;
        if let Some(cursor_idx) = clip_slot.index().filter(|&i| i < cursors.len()) {
            sample_clip_cached_into(
                clip,
                skeleton,
                t_secs,
                None,
                &mut cursors[cursor_idx],
                &mut scratch.sample_pose,
            );
        } else {
            let mut local_cursor = ClipSamplingCursor::default();
            sample_clip_cached_into(
                clip,
                skeleton,
                t_secs,
                None,
                &mut local_cursor,
                &mut scratch.sample_pose,
            );
        }
        weighted_accumulate_pose(out, &mut total_w, &scratch.sample_pose, w);
    }

    if total_w <= POSE_WEIGHT_EPSILON {
        if let Some(skel) = skeleton {
            out.reset_to_bind_pose(skel, morph_count);
        } else {
            out.reset_to_identity(joint_count, morph_count);
        }
        return 0.0;
    }

    finalize_weighted_pose(out, total_w);
    weighted_duration / total_w
}
