// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! String-free 2D sprite pose evaluator (`SpriteEvaluator2D`) combining `winner-takes-all`
//! visual frame selection with weighted smooth property curve interpolation.

use crate::compiled_clip::{CompiledSpriteClip2D, CompiledSpriteFrame2D, SpriteClipLibrary};
use ae_animator::{
    AnimatorEvalOutput, ClipSample, ClipSlotId, CompiledFloatCurve, CurveSample, LayerBlendMode,
};

/// Bitflag indicating [`Transform2DSample::position`]`[0]` was authored by active clip tracks.
pub const AUTHORED_POS_X: u8 = 1 << 0;
/// Bitflag indicating [`Transform2DSample::position`]`[1]` was authored by active clip tracks.
pub const AUTHORED_POS_Y: u8 = 1 << 1;
/// Bitflag indicating [`Transform2DSample::rotation_rad`] was authored by active clip tracks.
pub const AUTHORED_ROTATION: u8 = 1 << 2;
/// Bitflag indicating [`Transform2DSample::scale`]`[0]` was authored by active clip tracks.
pub const AUTHORED_SCALE_X: u8 = 1 << 3;
/// Bitflag indicating [`Transform2DSample::scale`]`[1]` was authored by active clip tracks.
pub const AUTHORED_SCALE_Y: u8 = 1 << 4;

/// Weighted 2D transform curve output resolved across active animator samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2DSample {
    /// Interpolated local 2D translation offset `[x, y]`.
    pub position: [f32; 2],
    /// Interpolated planar rotation offset in radians.
    pub rotation_rad: f32,
    /// Interpolated local scale `[x, y]`.
    pub scale: [f32; 2],
    /// Bitmask of channels authored by at least one contributing clip (`AUTHORED_*`).
    pub authored_mask: u8,
}

impl Default for Transform2DSample {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0],
            rotation_rad: 0.0,
            scale: [1.0, 1.0],
            authored_mask: 0,
        }
    }
}

/// Weighted RGBA sprite tint curve output resolved across active animator samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteColorSample {
    /// Interpolated RGBA color tint `[r, g, b, a]`.
    pub tint: [f32; 4],
    /// Bitmask (`bit 0..=3` for R, G, B, A) marking channels explicitly driven by active clips.
    pub authored_mask: u8,
}

impl Default for SpriteColorSample {
    fn default() -> Self {
        Self {
            tint: [1.0, 1.0, 1.0, 1.0],
            authored_mask: 0,
        }
    }
}

/// Sync marker entry exposed from the dominant active 2D clip without string allocations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyncMarkerSample {
    /// Deterministic 64-bit hash of the marker name.
    pub marker_hash: u64,
    /// User-defined numeric phase/contact tag.
    pub marker_tag: u32,
    /// Normalized timestamp `[0.0, 1.0]` inside the clip.
    pub time_norm: f32,
}

/// Zero-allocation evaluated 2D pose output ready to drive `SpriteRenderer` and `Transform2D`.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedSprite2DPose {
    /// `true` when at least one active non-additive clip with frames resolved visually.
    pub has_visual_frame: bool,
    /// Winning clip slot driving visual frame selection (`winner-takes-all`).
    pub winner_clip_slot: Option<ClipSlotId>,
    /// Winning frame index inside the winning clip.
    pub winner_frame_index: usize,
    /// Winning sample normalized timestamp `[0.0, 1.0]`.
    pub winner_normalized_time: f32,
    /// Texture asset GUID for standalone `.png` frame swaps, if present.
    pub texture_guid: Option<u128>,
    /// Deterministic 64-bit hash of standalone `.png` path, if present.
    pub texture_path_hash: Option<u64>,
    /// Selected frame UV bounding rectangle `[u_min, v_min, u_max, v_max]`.
    pub uv_rect: [f32; 4],
    /// Effective horizontal flip combining `frame.flip_x ^ winner_sample.mirror`.
    pub flip_x: bool,
    /// Effective vertical flip from the winning frame.
    pub flip_y: bool,
    /// Optional pivot override from the winning frame.
    pub pivot: Option<[f32; 2]>,
    /// Smoothly weighted 2D transform curve outputs.
    pub transform: Transform2DSample,
    /// Smoothly weighted RGBA sprite tint curve outputs.
    pub color: SpriteColorSample,
    /// Blended scalar float curves combined across controller state and 2D clip tracks.
    pub curves: Vec<CurveSample>,
    /// Sync markers declared on the winning visual clip, sorted by `time_norm`.
    pub sync_markers: Vec<SyncMarkerSample>,
}

impl Default for EvaluatedSprite2DPose {
    fn default() -> Self {
        Self {
            has_visual_frame: false,
            winner_clip_slot: None,
            winner_frame_index: 0,
            winner_normalized_time: 0.0,
            texture_guid: None,
            texture_path_hash: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            flip_x: false,
            flip_y: false,
            pivot: None,
            transform: Transform2DSample::default(),
            color: SpriteColorSample::default(),
            curves: Vec::new(),
            sync_markers: Vec::new(),
        }
    }
}

impl EvaluatedSprite2DPose {
    /// Resets pose state while preserving heap capacities on `curves` and `sync_markers`.
    pub fn clear(&mut self) {
        self.has_visual_frame = false;
        self.winner_clip_slot = None;
        self.winner_frame_index = 0;
        self.winner_normalized_time = 0.0;
        self.texture_guid = None;
        self.texture_path_hash = None;
        self.uv_rect = [0.0, 0.0, 1.0, 1.0];
        self.flip_x = false;
        self.flip_y = false;
        self.pivot = None;
        self.transform = Transform2DSample::default();
        self.color = SpriteColorSample::default();
        self.curves.clear();
        self.sync_markers.clear();
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct ChannelAccum {
    weighted_sum: f32,
    weight_sum: f32,
    additive_sum: f32,
    has_additive: bool,
}

impl ChannelAccum {
    #[inline]
    fn push_curve(
        &mut self,
        curve: &CompiledFloatCurve,
        norm_t: f32,
        weight: f32,
        is_additive: bool,
    ) {
        let sampled = curve.sample(norm_t);
        if !sampled.is_finite() {
            return;
        }
        if is_additive {
            self.additive_sum += sampled * weight;
            self.has_additive = true;
        } else {
            self.weighted_sum += sampled * weight;
            self.weight_sum += weight;
        }
    }

    #[inline]
    fn resolve(self, default_base: f32) -> (f32, bool) {
        let base = if self.weight_sum > 1e-6 {
            self.weighted_sum / self.weight_sum
        } else {
            default_base
        };
        let authored = self.weight_sum > 1e-6 || self.has_additive;
        (base + self.additive_sum, authored)
    }
}

#[derive(Debug, Default)]
struct Eval2DScratch {
    curve_accums: Vec<(ae_animator::CurveId, ChannelAccum)>,
}

/// Evaluates [`ae_animator::AnimatorEvalOutput`] samples against a [`SpriteClipLibrary`].
///
/// Applies `winner-takes-all` frame selection for pixel-crisp discrete frames while applying
/// smooth weighted blending across `Transform2D`, `SpriteColor`, and custom `FloatCurve` channels.
#[derive(Debug, Default)]
pub struct SpriteEvaluator2D {
    scratch: Eval2DScratch,
}

impl SpriteEvaluator2D {
    /// Creates a reusable 2D sprite evaluator with pre-zeroed scratch buffers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates `eval_output` into `out` reusing allocated capacities cleanly in steady state.
    pub fn evaluate_into(
        &mut self,
        library: &SpriteClipLibrary,
        eval_output: &AnimatorEvalOutput,
        out: &mut EvaluatedSprite2DPose,
    ) {
        out.clear();
        self.scratch.curve_accums.clear();

        let mut transform_acc = [ChannelAccum::default(); 5];
        let mut color_acc = [ChannelAccum::default(); 4];
        let mut winner: Option<VisualCandidate> = None;

        for base_curve in &eval_output.curves {
            if base_curve.value.is_finite() {
                push_named_curve_value(&mut self.scratch.curve_accums, *base_curve, 1.0, false);
            }
        }

        for sample in &eval_output.samples {
            if !sample.weight.is_finite() || sample.weight <= 1e-6 {
                continue;
            }
            let Some(clip) = library.get(sample.clip_slot) else {
                continue;
            };
            let is_additive = layer_is_additive(eval_output, sample.layer_id);

            if !is_additive && !clip.frames.is_empty() {
                let candidate = VisualCandidate::from_sample(sample, clip);
                if winner.as_ref().is_none_or(|cur| candidate.outranks(cur)) {
                    winner = Some(candidate);
                }
            }

            let t_norm = sanitize_norm_time(sample.normalized_time, clip.looping);
            accumulate_channels(
                &clip.transform_curves.channels,
                t_norm,
                sample.weight,
                is_additive,
                &mut transform_acc,
            );
            accumulate_channels(
                &clip.color_curves.channels,
                t_norm,
                sample.weight,
                is_additive,
                &mut color_acc,
            );

            for curve in &clip.float_curves {
                let val = curve.sample(t_norm);
                if val.is_finite() {
                    push_named_curve_value(
                        &mut self.scratch.curve_accums,
                        CurveSample {
                            curve_id: curve.curve_id,
                            value: val,
                        },
                        sample.weight,
                        is_additive,
                    );
                }
            }
        }

        if let Some(win) = winner {
            apply_visual_winner(library, &win, out);
        }

        let tr_defaults = [0.0, 0.0, 0.0, 1.0, 1.0];
        let mut tr_vals = tr_defaults;
        let mut tr_mask = 0u8;
        for (idx, (acc, base)) in transform_acc.into_iter().zip(tr_defaults).enumerate() {
            let (val, authored) = acc.resolve(base);
            tr_vals[idx] = val;
            if authored {
                tr_mask |= 1 << idx;
            }
        }
        out.transform = Transform2DSample {
            position: [tr_vals[0], tr_vals[1]],
            rotation_rad: tr_vals[2],
            scale: [tr_vals[3], tr_vals[4]],
            authored_mask: tr_mask,
        };

        let mut col_vals = [1.0f32; 4];
        let mut col_mask = 0u8;
        for (idx, acc) in color_acc.into_iter().enumerate() {
            let (val, authored) = acc.resolve(1.0);
            col_vals[idx] = val;
            if authored {
                col_mask |= 1 << idx;
            }
        }
        out.color = SpriteColorSample {
            tint: col_vals,
            authored_mask: col_mask,
        };

        for (curve_id, acc) in self.scratch.curve_accums.drain(..) {
            let (value, authored) = acc.resolve(0.0);
            if authored {
                out.curves.push(CurveSample { curve_id, value });
            }
        }
    }

    /// Evaluates `eval_output` into a newly allocated [`EvaluatedSprite2DPose`].
    #[must_use]
    pub fn evaluate(
        &mut self,
        library: &SpriteClipLibrary,
        eval_output: &AnimatorEvalOutput,
    ) -> EvaluatedSprite2DPose {
        let mut out = EvaluatedSprite2DPose::default();
        self.evaluate_into(library, eval_output, &mut out);
        out
    }
}

#[derive(Debug, Clone, Copy)]
struct VisualCandidate {
    clip_slot: ClipSlotId,
    frame_idx: usize,
    normalized_time: f32,
    weight: f32,
    layer_id: ae_animator::LayerId,
    is_montage_slot: bool,
    mirror: bool,
}

impl VisualCandidate {
    fn from_sample(sample: &ClipSample, clip: &CompiledSpriteClip2D) -> Self {
        let norm_t = sanitize_norm_time(sample.normalized_time, clip.looping);
        let frame_idx = clip.resolve_frame_index(norm_t).unwrap_or(0);
        Self {
            clip_slot: sample.clip_slot,
            frame_idx,
            normalized_time: norm_t,
            weight: sample.weight,
            layer_id: sample.layer_id,
            is_montage_slot: sample.slot_id.is_some(),
            mirror: sample.mirror,
        }
    }

    /// Higher Override layers or Montage slot injections take visual priority once >= 0.5 weight;
    /// competing clips within the same active priority tier resolve strictly by highest weight.
    fn outranks(&self, other: &Self) -> bool {
        let self_tier = self.effective_tier();
        let other_tier = other.effective_tier();
        if self_tier != other_tier {
            return self_tier > other_tier;
        }
        self.weight >= other.weight
    }

    fn effective_tier(&self) -> (u32, u8) {
        // Active override tiers (>= 0.5 weight) elevate higher layers and montage slot injections.
        if self.weight >= 0.5 {
            (self.layer_id.0, u8::from(self.is_montage_slot))
        } else {
            (0, 0)
        }
    }
}

fn apply_visual_winner(
    library: &SpriteClipLibrary,
    win: &VisualCandidate,
    out: &mut EvaluatedSprite2DPose,
) {
    let Some(clip) = library.get(win.clip_slot) else {
        return;
    };
    let Some(frame) = clip.frames.get(win.frame_idx) else {
        return;
    };
    write_frame_to_pose(win, frame, clip, out);
}

fn write_frame_to_pose(
    win: &VisualCandidate,
    frame: &CompiledSpriteFrame2D,
    clip: &CompiledSpriteClip2D,
    out: &mut EvaluatedSprite2DPose,
) {
    out.has_visual_frame = true;
    out.winner_clip_slot = Some(win.clip_slot);
    out.winner_frame_index = win.frame_idx;
    out.winner_normalized_time = win.normalized_time;
    out.texture_guid = frame.texture_guid;
    out.texture_path_hash = frame.texture_path_hash;
    out.uv_rect = frame.uv_rect;
    out.flip_x = frame.flip_x ^ win.mirror;
    out.flip_y = frame.flip_y;
    out.pivot = frame.pivot;
    for marker in &clip.sync_markers {
        out.sync_markers.push(SyncMarkerSample {
            marker_hash: marker.marker_hash,
            marker_tag: marker.marker_tag,
            time_norm: marker.time_norm,
        });
    }
}

fn layer_is_additive(eval_output: &AnimatorEvalOutput, layer_id: ae_animator::LayerId) -> bool {
    eval_output
        .layers
        .iter()
        .find(|l| l.layer_id == layer_id)
        .is_some_and(|l| matches!(l.blend_mode, LayerBlendMode::Additive(_)))
}

fn sanitize_norm_time(norm_t: f32, looping: bool) -> f32 {
    if !norm_t.is_finite() {
        return 0.0;
    }
    // `ae_animator` emits exact `1.0` only for completed non-looping states; looping
    // states wrap into `[0.0, 1.0)`, so preserve `1.0` as the final pose.
    if looping && norm_t != 1.0 {
        norm_t.rem_euclid(1.0)
    } else {
        norm_t.clamp(0.0, 1.0)
    }
}

fn accumulate_channels<const N: usize>(
    curves: &[Option<CompiledFloatCurve>; N],
    norm_t: f32,
    weight: f32,
    is_additive: bool,
    accums: &mut [ChannelAccum; N],
) {
    for (curve_opt, acc) in curves.iter().zip(accums.iter_mut()) {
        if let Some(curve) = curve_opt {
            acc.push_curve(curve, norm_t, weight, is_additive);
        }
    }
}

fn push_named_curve_value(
    accums: &mut Vec<(ae_animator::CurveId, ChannelAccum)>,
    sample: CurveSample,
    weight: f32,
    is_additive: bool,
) {
    let idx = if let Some(pos) = accums.iter().position(|(id, _)| *id == sample.curve_id) {
        pos
    } else {
        accums.push((sample.curve_id, ChannelAccum::default()));
        accums.len() - 1
    };
    let slot = &mut accums[idx].1;
    if is_additive {
        slot.additive_sum += sample.value * weight;
        slot.has_additive = true;
    } else {
        slot.weighted_sum += sample.value * weight;
        slot.weight_sum += weight;
    }
}
