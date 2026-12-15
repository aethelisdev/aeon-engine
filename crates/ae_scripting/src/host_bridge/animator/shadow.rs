// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-lane write-through shadow (`AnimatorWriteShadow`) eliminating 1-frame stale reads on
//! `anim_set_float` and `anim_set_speed` within the active script lane without breaking parallel
//! determinism.

use super::super::sorted_table::{sorted_get, sorted_upsert};
use super::cache::{AnimatorReadCache, AnimatorStateDurationSource, EntityAnimatorSnapshot};
use super::commands::animator_name_hash;

/// Isolated per-lane write-through shadow for intra-tick animator float parameter and playback
/// speed mutations (`anim_set_float`, `anim_set_speed`).
///
/// Backed by capacity-retaining sorted `Vec`s (`clear()` preserves heap buffers) and reset strictly
/// on tick-end cache refresh (`clear_frame_shadows`), rollback, despawn, or mode switches.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimatorWriteShadow {
    float_overrides: Vec<((u64, u64), f32)>,
    speed_overrides: Vec<(u64, f32)>,
}

impl AnimatorWriteShadow {
    /// Creates an empty [`AnimatorWriteShadow`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all per-lane overrides while preserving vector allocations for steady-state ticks.
    pub fn clear(&mut self) {
        self.float_overrides.clear();
        self.speed_overrides.clear();
    }

    /// Records a finite `anim_set_float` write for `(entity_bits, param_hash)` in the local lane.
    pub fn record_float(&mut self, entity_bits: u64, param_hash: u64, value: f32) {
        if entity_bits != 0 && param_hash != 0 && value.is_finite() {
            sorted_upsert(&mut self.float_overrides, (entity_bits, param_hash), value);
        }
    }

    /// Records a finite `anim_set_speed` write for `entity_bits` in the local lane.
    pub fn record_speed(&mut self, entity_bits: u64, speed: f32) {
        if entity_bits != 0 && speed.is_finite() {
            sorted_upsert(&mut self.speed_overrides, entity_bits, speed);
        }
    }

    /// Looks up a shadowed float parameter value by `(entity_bits, param_hash)`.
    #[must_use]
    pub fn get_float(&self, entity_bits: u64, param_hash: u64) -> Option<f32> {
        sorted_get(&self.float_overrides, &(entity_bits, param_hash))
    }

    /// Looks up a shadowed global animator playback speed for `entity_bits`.
    #[must_use]
    pub fn get_speed(&self, entity_bits: u64) -> Option<f32> {
        sorted_get(&self.speed_overrides, &entity_bits)
    }

    /// Returns `true` when zero overrides are currently buffered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.float_overrides.is_empty() && self.speed_overrides.is_empty()
    }
}

fn resolve_float_with_hash(
    snap: &EntityAnimatorSnapshot,
    entity_bits: u64,
    param_name: &str,
    param_hash: u64,
    shadow: Option<&AnimatorWriteShadow>,
) -> f32 {
    if let Some(v) = shadow.and_then(|s| s.get_float(entity_bits, param_hash)) {
        return v;
    }
    if param_name.is_empty() {
        return 0.0;
    }
    snap.find_float(param_name).unwrap_or(0.0)
}

/// Resolves float parameter `param_name` consulting `shadow` before `ReadCache`.
#[must_use]
pub fn resolve_anim_float(
    entity_bits: u64,
    param_name: &str,
    cache: Option<&AnimatorReadCache>,
    shadow: Option<&AnimatorWriteShadow>,
) -> Option<f32> {
    if let Some(v) = shadow.and_then(|s| s.get_float(entity_bits, animator_name_hash(param_name))) {
        return Some(v);
    }
    cache?.get_param_float(entity_bits, param_name)
}

fn evaluate_clip_duration(
    snap: &EntityAnimatorSnapshot,
    entity_bits: u64,
    source: &AnimatorStateDurationSource,
    shadow: Option<&AnimatorWriteShadow>,
) -> f32 {
    match source {
        AnimatorStateDurationSource::Fixed(d) => d.max(0.01),
        AnimatorStateDurationSource::Blend1D {
            param_name,
            param_hash,
            points,
        } => {
            if points.is_empty() {
                return 1.0;
            }
            let axis = resolve_float_with_hash(snap, entity_bits, param_name, *param_hash, shadow);
            let v = if axis.is_finite() { axis } else { 0.0 };
            if points.len() == 1 || v <= points[0].threshold {
                return points[0].duration_secs.max(0.01);
            }
            let last = points.len() - 1;
            if v >= points[last].threshold {
                return points[last].duration_secs.max(0.01);
            }
            let idx = points
                .partition_point(|p| p.threshold <= v)
                .saturating_sub(1)
                .min(last - 1);
            let p0 = points[idx];
            let p1 = points[idx + 1];
            let span = p1.threshold - p0.threshold;
            if span <= 1e-6 {
                return p0.duration_secs.max(0.01);
            }
            let t = ((v - p0.threshold) / span).clamp(0.0, 1.0);
            ((1.0 - t) * p0.duration_secs + t * p1.duration_secs).max(0.01)
        }
        AnimatorStateDurationSource::Direct {
            channels,
            fallback_secs,
        } => {
            let mut sum_w = 0.0f32;
            let mut sum_d = 0.0f32;
            for ch in channels {
                let w = resolve_float_with_hash(
                    snap,
                    entity_bits,
                    &ch.weight_param,
                    ch.weight_param_hash,
                    shadow,
                )
                .clamp(0.0, 1.0);
                if w > 1e-4 {
                    sum_w += w;
                    sum_d += w * ch.duration_secs.max(0.01);
                }
            }
            if sum_w > 1e-4 {
                (sum_d / sum_w).max(0.01)
            } else {
                fallback_secs.max(0.01)
            }
        }
    }
}

/// Returns raw (or weighted BlendTree) clip duration in seconds for `(entity_bits, layer_id, state_hash)`
/// without dividing by playback speed multipliers (`None` when entity/layer/state is absent).
#[must_use]
pub fn resolve_anim_clip_duration(
    entity_bits: u64,
    layer_id: u32,
    state_hash: u64,
    cache: Option<&AnimatorReadCache>,
    shadow: Option<&AnimatorWriteShadow>,
) -> Option<f32> {
    let snap = cache?.snapshot(entity_bits)?;
    let timing = snap.state_timing(layer_id, state_hash)?;
    Some(evaluate_clip_duration(
        snap,
        entity_bits,
        &timing.duration_source,
        shadow,
    ))
}

fn resolve_state_effective_speed(
    snap: &EntityAnimatorSnapshot,
    entity_bits: u64,
    layer_id: u32,
    state_hash: u64,
    shadow: Option<&AnimatorWriteShadow>,
) -> Option<f32> {
    let timing = snap.state_timing(layer_id, state_hash)?;
    let inst_speed = shadow
        .and_then(|s| s.get_speed(entity_bits))
        .unwrap_or(snap.instance_speed);
    let param_mul = if timing.speed_param_hash != 0 {
        resolve_float_with_hash(
            snap,
            entity_bits,
            &timing.speed_param,
            timing.speed_param_hash,
            shadow,
        )
    } else {
        1.0
    };
    Some((timing.base_speed * param_mul * inst_speed).abs())
}

/// Returns scaled playback duration (`clip_duration / |base_speed * speed_param * instance_speed|`)
/// honoring same-tick `AnimatorWriteShadow` overrides (`anim_set_float`, `anim_set_speed`).
///
/// Returns `Some(0.0)` when effective playback speed is near zero (`<= 1e-6`) rather than returning
/// `f32::INFINITY` or huge reciprocals, matching the engine's pause contract.
#[must_use]
pub fn resolve_anim_effective_duration(
    entity_bits: u64,
    layer_id: u32,
    state_hash: u64,
    cache: Option<&AnimatorReadCache>,
    shadow: Option<&AnimatorWriteShadow>,
) -> Option<f32> {
    let snap = cache?.snapshot(entity_bits)?;
    let timing = snap.state_timing(layer_id, state_hash)?;
    let clip_dur = evaluate_clip_duration(snap, entity_bits, &timing.duration_source, shadow);
    let eff_speed = resolve_state_effective_speed(snap, entity_bits, layer_id, state_hash, shadow)?;
    if !eff_speed.is_finite() || eff_speed <= 1.0e-6 {
        return Some(0.0);
    }
    Some(clip_dur / eff_speed)
}

/// Returns whether `layer_id` on `entity_bits` has effectively paused playback (`|eff_speed| <= 1e-6`),
/// honoring intra-tick `AnimatorWriteShadow` overrides (`anim_set_speed`, `anim_set_float`).
///
/// Returns `None` when `cache`, the entity snapshot, or `layer_id` is absent. When state timing
/// metadata for the layer's active `state_hash` is present, recomputes effective speed with any
/// active shadow overrides; otherwise falls back to shadowed `instance_speed` or cached `is_paused`.
#[must_use]
pub fn resolve_anim_is_paused(
    entity_bits: u64,
    layer_id: u32,
    cache: Option<&AnimatorReadCache>,
    shadow: Option<&AnimatorWriteShadow>,
) -> Option<bool> {
    let snap = cache?.snapshot(entity_bits)?;
    let layer = snap.layer(layer_id)?;
    if let Some(eff_speed) =
        resolve_state_effective_speed(snap, entity_bits, layer_id, layer.state_hash, shadow)
    {
        return Some(!eff_speed.is_finite() || eff_speed <= 1.0e-6);
    }
    if let Some(inst_speed) = shadow.and_then(|s| s.get_speed(entity_bits)) {
        return Some(!inst_speed.is_finite() || inst_speed.abs() <= 1.0e-6);
    }
    Some(layer.is_paused)
}
