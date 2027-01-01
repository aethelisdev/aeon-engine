// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Skeletal Animation Clips, Masked Layer Blending & `ae_animator` Evaluator
//!
//! Binds skeletal bone tracks (`pos`, `angle_rad`, `scale`) directly to [`CompiledAnimatorController`]
//! [`ClipSlotId`]s and evaluates weighted Override / Additive skeletal poses into [`PoseBuffer2D`]
//! with per-bone [`BoneMask2D`] weights and zero per-frame heap allocations.

use crate::skeleton::{
    Bone2DPose, PoseBuffer2D, Skeleton2D, lerp_angle_rad, normalize_angle_rad, sanitize_f32,
};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimatorEvalOutput, ClipSlotId, CompiledAnimatorController,
    LayerBlendMode, StableClipId, TangentMode,
};
use serde::{Deserialize, Serialize};

/// Single normalized-time scalar keyframe for 2D bone angle or axis curves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScalarKey2D {
    /// Normalized clip timestamp in `[0.0, 1.0]`.
    pub time_norm: f32,
    /// Scalar channel value (radians for angle).
    pub value: f32,
    /// Segment interpolation mode leaving this key.
    pub tangent: TangentMode,
}

/// Single normalized-time `[x, y]` keyframe for 2D bone translation or scale tracks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2Key2D {
    /// Normalized clip timestamp in `[0.0, 1.0]`.
    pub time_norm: f32,
    /// Planar `[x, y]` value.
    pub value: [f32; 2],
    /// Segment interpolation mode leaving this key.
    pub tangent: TangentMode,
}

/// Authored keyframe track targeting a single bone inside [`SkeletalClip2DAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BoneTrack2D {
    /// Dense bone index matching [`Skeleton2D::bones()`].
    pub bone_index: usize,
    /// Optional planar translation keyframes relative to rest pose (or additive delta).
    pub pos_keys: Vec<Vec2Key2D>,
    /// Optional planar angle keyframes in radians (shortest-path interpolated).
    pub angle_keys: Vec<ScalarKey2D>,
    /// Optional planar scale keyframes.
    pub scale_keys: Vec<Vec2Key2D>,
}

/// Per-bone weight mask (`[0.0..=1.0]`) restricting which 2D bones a layer overwrites or adds to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BoneMask2D {
    /// Weight per topological bone index (`1.0` = full layer weight, `0.0` = pass through).
    pub weights: Vec<f32>,
}

impl BoneMask2D {
    /// Constructs a uniform bone mask over `bone_count` bones.
    #[must_use]
    pub fn full(bone_count: usize) -> Self {
        Self {
            weights: vec![1.0; bone_count],
        }
    }

    /// Constructs a mask enabling `root_bone` and all recursive topological children (`1.0`).
    #[must_use]
    pub fn from_subtree(skeleton: &Skeleton2D, root_bone: usize) -> Self {
        let count = skeleton.len();
        let mut weights = vec![0.0; count];
        if root_bone >= count {
            return Self { weights };
        }
        weights[root_bone] = 1.0;
        for (i, bone) in skeleton.bones().iter().enumerate().skip(root_bone + 1) {
            if let Some(p) = bone.parent
                && weights[p] > 0.0
            {
                weights[i] = 1.0;
            }
        }
        Self { weights }
    }

    /// Returns clamped weight in `[0.0, 1.0]`, defaulting to `1.0` when omitted.
    #[must_use]
    #[inline]
    pub fn weight(&self, bone_idx: usize) -> f32 {
        self.weights
            .get(bone_idx)
            .copied()
            .map_or(1.0, |w| sanitize_f32(w, 1.0).clamp(0.0, 1.0))
    }
}

/// Authorable versioned 2D skeletal animation clip compatible with [`ae_animator`] clip slots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkeletalClip2DAsset {
    /// Schema format version.
    pub format_version: u32,
    /// Persistent GUID matching [`ae_animator::ClipSlotAsset::guid`].
    pub guid: StableClipId,
    /// Human-readable clip name.
    pub name: String,
    /// Clip length in seconds (`> 0.0`).
    pub duration_secs: f32,
    /// True when playback wraps across `duration_secs`.
    pub looping: bool,
    /// Authored per-bone TRS tracks.
    pub tracks: Vec<BoneTrack2D>,
}

impl Default for SkeletalClip2DAsset {
    fn default() -> Self {
        Self {
            format_version: ANIMATOR_FORMAT_VERSION,
            guid: StableClipId::INVALID,
            name: String::new(),
            duration_secs: 1.0,
            looping: true,
            tracks: Vec::new(),
        }
    }
}

/// Compiled sorted string-free 2D skeletal clip prepared for fast sampling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledSkeletalClip2D {
    /// Persistent GUID matching source clip.
    pub guid: StableClipId,
    /// Sanitized clip duration in seconds.
    pub duration_secs: f32,
    /// Loop flag.
    pub looping: bool,
    /// Sorted tracks ordered ascending by `bone_index`.
    pub tracks: Vec<BoneTrack2D>,
}

impl CompiledSkeletalClip2D {
    /// Compiles and sorts keyframe tracks from an authored [`SkeletalClip2DAsset`].
    #[must_use]
    pub fn compile(asset: &SkeletalClip2DAsset) -> Self {
        let mut tracks = asset.tracks.clone();
        tracks.sort_by_key(|t| t.bone_index);
        for t in &mut tracks {
            t.pos_keys.sort_by(|a, b| {
                sanitize_f32(a.time_norm, 0.0).total_cmp(&sanitize_f32(b.time_norm, 0.0))
            });
            t.angle_keys.sort_by(|a, b| {
                sanitize_f32(a.time_norm, 0.0).total_cmp(&sanitize_f32(b.time_norm, 0.0))
            });
            t.scale_keys.sort_by(|a, b| {
                sanitize_f32(a.time_norm, 0.0).total_cmp(&sanitize_f32(b.time_norm, 0.0))
            });
        }
        let dur = sanitize_f32(asset.duration_secs, 1.0).max(1e-4);
        Self {
            guid: asset.guid,
            duration_secs: dur,
            looping: asset.looping,
            tracks,
        }
    }

    /// Returns `true` when this clip authors an explicit track for `bone_idx`.
    #[must_use]
    #[inline]
    pub fn has_bone_track(&self, bone_idx: usize) -> bool {
        self.tracks
            .binary_search_by_key(&bone_idx, |t| t.bone_index)
            .is_ok()
    }

    /// Samples bone `bone_idx` at `time_norm in [0.0, 1.0]` returning a blended pose over `rest`.
    #[must_use]
    pub fn sample_bone(&self, bone_idx: usize, time_norm: f32, rest: Bone2DPose) -> Bone2DPose {
        let Ok(track_pos) = self
            .tracks
            .binary_search_by_key(&bone_idx, |t| t.bone_index)
        else {
            return rest;
        };
        let track = &self.tracks[track_pos];
        let t = sanitize_f32(time_norm, 0.0).clamp(0.0, 1.0);
        Bone2DPose {
            pos: if track.pos_keys.is_empty() {
                rest.pos
            } else {
                sample_vec2_keys(&track.pos_keys, t, rest.pos)
            },
            angle_rad: if track.angle_keys.is_empty() {
                rest.angle_rad
            } else {
                sample_angle_keys(&track.angle_keys, t, rest.angle_rad)
            },
            scale: if track.scale_keys.is_empty() {
                rest.scale
            } else {
                sample_vec2_keys(&track.scale_keys, t, rest.scale)
            },
        }
    }
}

/// Slot-indexed compiled library binding [`ClipSlotId`]s directly to [`CompiledSkeletalClip2D`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SkeletalClipLibrary2D {
    slots: Vec<Option<CompiledSkeletalClip2D>>,
    masks: Vec<BoneMask2D>,
}

impl SkeletalClipLibrary2D {
    /// Builds a slot library aligned with `controller.clip_guid_map` entries.
    #[must_use]
    pub fn from_controller(
        controller: &CompiledAnimatorController,
        clips: &[SkeletalClip2DAsset],
        masks: Vec<BoneMask2D>,
    ) -> Self {
        let mut slots = vec![None; controller.clip_guid_map.len()];
        for clip in clips {
            let compiled = CompiledSkeletalClip2D::compile(clip);
            if let Ok(map_idx) = controller
                .clip_guid_map
                .binary_search_by_key(&clip.guid, |(g, _)| *g)
            {
                let slot_id = controller.clip_guid_map[map_idx].1;
                if let Some(idx) = slot_id.index() {
                    if idx >= slots.len() {
                        slots.resize(idx + 1, None);
                    }
                    slots[idx] = Some(compiled);
                }
            }
        }
        Self { slots, masks }
    }

    /// Inserts or replaces a compiled 2D clip bound to `slot_id`.
    pub fn insert_slot(&mut self, slot_id: ClipSlotId, clip: CompiledSkeletalClip2D) {
        let Some(idx) = slot_id.index() else {
            return;
        };
        if idx >= self.slots.len() {
            self.slots.resize(idx + 1, None);
        }
        self.slots[idx] = Some(clip);
    }

    /// Looks up a compiled clip in $O(1)$ without string hashing.
    #[must_use]
    #[inline]
    pub fn get(&self, slot_id: ClipSlotId) -> Option<&CompiledSkeletalClip2D> {
        let idx = slot_id.index()?;
        self.slots.get(idx)?.as_ref()
    }

    /// Looks up an optional per-layer [`BoneMask2D`] by compiled `mask_idx`.
    #[must_use]
    #[inline]
    pub fn mask(&self, mask_idx: usize) -> Option<&BoneMask2D> {
        self.masks.get(mask_idx)
    }
}

/// Stateful per-entity 2D skeletal pose evaluator recycling internal scratch vectors cleanly.
///
/// Zero per-frame heap allocations after warmup for fixed skeleton bone counts.
#[derive(Debug, Clone, Default)]
pub struct SkeletalEvaluator2D {
    layer_pose: Vec<Bone2DPose>,
    layer_weights: Vec<f32>,
}

impl SkeletalEvaluator2D {
    /// Creates an empty [`SkeletalEvaluator2D`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates weighted layers from `eval_output` against `library` and `skeleton`, writing
    /// the blended local & forward-kinematic world/skinning transforms directly into `out_pose`.
    pub fn evaluate_into(
        &mut self,
        skeleton: &Skeleton2D,
        library: &SkeletalClipLibrary2D,
        eval_output: &AnimatorEvalOutput,
        out_pose: &mut PoseBuffer2D,
    ) {
        let bone_count = skeleton.len();
        out_pose.reset_to_rest(skeleton);
        if bone_count == 0 || eval_output.samples.is_empty() {
            skeleton.evaluate_world_into(out_pose);
            return;
        }

        self.layer_pose.resize(bone_count, Bone2DPose::IDENTITY);
        self.layer_weights.resize(bone_count, 0.0);

        for (layer_pos, layer_state) in eval_output.layers.iter().enumerate() {
            let layer_w = sanitize_f32(layer_state.weight, 0.0).clamp(0.0, 1.0);
            if layer_w <= 1e-5 {
                continue;
            }
            let mask = layer_state
                .mask_id
                .and_then(|mid| mid.index())
                .and_then(|idx| library.mask(idx));
            let sparse_upper_override = layer_pos > 0;

            self.layer_pose.fill(Bone2DPose {
                pos: [0.0, 0.0],
                angle_rad: 0.0,
                scale: [0.0, 0.0],
            });
            self.layer_weights.fill(0.0);

            for sample in eval_output
                .samples
                .iter()
                .filter(|c| c.layer_id == layer_state.layer_id && c.weight > 1e-5)
            {
                let Some(clip) = library.get(sample.clip_slot) else {
                    continue;
                };
                let w = sanitize_f32(sample.weight, 0.0).max(0.0);
                let norm_t = sanitize_f32(sample.normalized_time, 0.0).clamp(0.0, 1.0);
                for (b_idx, bone) in skeleton.bones().iter().enumerate() {
                    if sparse_upper_override && !clip.has_bone_track(b_idx) {
                        continue;
                    }
                    let rest = Bone2DPose {
                        pos: bone.rest_pos,
                        angle_rad: bone.rest_angle_rad,
                        scale: bone.rest_scale,
                    };
                    let sampled = clip.sample_bone(b_idx, norm_t, rest);
                    let prev_w = self.layer_weights[b_idx];
                    let new_w = prev_w + w;
                    if prev_w <= 1e-6 {
                        self.layer_pose[b_idx] = sampled;
                    } else {
                        let frac = w / new_w;
                        self.layer_pose[b_idx].pos[0] +=
                            (sampled.pos[0] - self.layer_pose[b_idx].pos[0]) * frac;
                        self.layer_pose[b_idx].pos[1] +=
                            (sampled.pos[1] - self.layer_pose[b_idx].pos[1]) * frac;
                        self.layer_pose[b_idx].angle_rad = lerp_angle_rad(
                            self.layer_pose[b_idx].angle_rad,
                            sampled.angle_rad,
                            frac,
                        );
                        self.layer_pose[b_idx].scale[0] +=
                            (sampled.scale[0] - self.layer_pose[b_idx].scale[0]) * frac;
                        self.layer_pose[b_idx].scale[1] +=
                            (sampled.scale[1] - self.layer_pose[b_idx].scale[1]) * frac;
                    }
                    self.layer_weights[b_idx] = new_w;
                }
            }

            let any_layer_samples = self.layer_weights.iter().any(|&w| w > 1e-6);
            if !any_layer_samples {
                continue;
            }

            for (b_idx, bone) in skeleton.bones().iter().enumerate() {
                if self.layer_weights[b_idx] <= 1e-6 {
                    continue;
                }
                let eff_w = layer_w * mask.map_or(1.0, |m| m.weight(b_idx));
                if eff_w <= 1e-5 {
                    continue;
                }
                let dst = &mut out_pose.local[b_idx];
                let src = self.layer_pose[b_idx];
                match layer_state.blend_mode {
                    LayerBlendMode::Override => {
                        dst.pos[0] += (src.pos[0] - dst.pos[0]) * eff_w;
                        dst.pos[1] += (src.pos[1] - dst.pos[1]) * eff_w;
                        dst.angle_rad = lerp_angle_rad(dst.angle_rad, src.angle_rad, eff_w);
                        dst.scale[0] += (src.scale[0] - dst.scale[0]) * eff_w;
                        dst.scale[1] += (src.scale[1] - dst.scale[1]) * eff_w;
                    }
                    LayerBlendMode::Additive(_) => {
                        dst.pos[0] += (src.pos[0] - bone.rest_pos[0]) * eff_w;
                        dst.pos[1] += (src.pos[1] - bone.rest_pos[1]) * eff_w;
                        dst.angle_rad = normalize_angle_rad(
                            dst.angle_rad
                                + normalize_angle_rad(src.angle_rad - bone.rest_angle_rad) * eff_w,
                        );
                        dst.scale[0] *=
                            1.0 + (src.scale[0] / bone.rest_scale[0].max(1e-4) - 1.0) * eff_w;
                        dst.scale[1] *=
                            1.0 + (src.scale[1] / bone.rest_scale[1].max(1e-4) - 1.0) * eff_w;
                    }
                }
            }
        }

        skeleton.evaluate_world_into(out_pose);
    }
}

fn sample_vec2_keys(keys: &[Vec2Key2D], t: f32, fallback: [f32; 2]) -> [f32; 2] {
    if keys.is_empty() {
        return fallback;
    }
    if keys.len() == 1 || t <= keys[0].time_norm {
        return keys[0].value;
    }
    let last = keys.len() - 1;
    if t >= keys[last].time_norm {
        return keys[last].value;
    }
    let idx = keys
        .partition_point(|k| k.time_norm <= t)
        .saturating_sub(1)
        .min(last - 1);
    let k0 = keys[idx];
    let k1 = keys[idx + 1];
    let dt = k1.time_norm - k0.time_norm;
    if dt <= 1e-6 || k0.tangent == TangentMode::Constant {
        return k0.value;
    }
    let u = ((t - k0.time_norm) / dt).clamp(0.0, 1.0);
    [
        k0.value[0] + (k1.value[0] - k0.value[0]) * u,
        k0.value[1] + (k1.value[1] - k0.value[1]) * u,
    ]
}

fn sample_angle_keys(keys: &[ScalarKey2D], t: f32, fallback: f32) -> f32 {
    if keys.is_empty() {
        return fallback;
    }
    if keys.len() == 1 || t <= keys[0].time_norm {
        return keys[0].value;
    }
    let last = keys.len() - 1;
    if t >= keys[last].time_norm {
        return keys[last].value;
    }
    let idx = keys
        .partition_point(|k| k.time_norm <= t)
        .saturating_sub(1)
        .min(last - 1);
    let k0 = keys[idx];
    let k1 = keys[idx + 1];
    let dt = k1.time_norm - k0.time_norm;
    if dt <= 1e-6 || k0.tangent == TangentMode::Constant {
        return k0.value;
    }
    let u = ((t - k0.time_norm) / dt).clamp(0.0, 1.0);
    lerp_angle_rad(k0.value, k1.value, u)
}
