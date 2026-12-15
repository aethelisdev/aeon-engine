// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai animator telemetry/duration query envelopes and host execution routing with
//! write-through shadow merging (`AnimatorWriteShadow`).

use super::ops::RhaiHostQueryResult;
use ae_scripting::{AnimatorWriteShadow, ScriptHostContext};

/// Synchronous per-layer animator state and duration queries issued from Rhai callbacks.
#[derive(Debug, Clone, Copy)]
pub enum RhaiAnimatorQuery {
    /// Reads base clip duration (`>= 0.0`, or `-1.0` when entity/layer/state is absent).
    ClipDuration {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Deterministic hash of state or clip name (`animator_name_hash`).
        state_hash: u64,
    },
    /// Reads runtime speed-scaled state duration honoring intra-tick `AnimatorWriteShadow`
    /// (`>= 0.0`, `0.0` when paused, `-1.0` when absent).
    StateEffectiveDuration {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Deterministic hash of state name (`animator_name_hash`).
        state_hash: u64,
    },
    /// Reads active state name on `layer_id` (`""` when absent).
    StateName {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads active state hash on `layer_id` (`0` when absent).
    StateHash {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads incoming crossfade target state name (`""` when not transitioning or absent).
    NextStateName {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads incoming crossfade target state hash (`0` when not transitioning or absent).
    NextStateHash {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads wrapped normalized playback time in `[0.0, 1.0)` (`0.0` when absent).
    NormalizedTime {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads active crossfade blend progress in `[0.0, 1.0]` (`0.0` when not transitioning).
    TransitionProgress {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Returns `true` while an active crossfade transition runs on `layer_id`.
    IsTransitioning {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Returns completed full loop wraps for the current state (`0` when absent).
    LoopCount {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Returns monotonic `loop_count as f64 + normalized_time as f64` (`0.0` when absent).
    TotalNormalizedTime {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Returns `true` when effective playback speed on `layer_id` is paused (`|eff_speed| <= 1e-6`).
    IsPaused {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Returns `true` when a non-looping clip on `layer_id` completed its stepper boundary.
    IsFinished {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
}

/// Resolves a synchronous Rhai animator query against `ctx` and optional lane `shadow`.
#[must_use]
pub fn resolve_animator_query(
    query: RhaiAnimatorQuery,
    ctx: &ScriptHostContext<'_>,
    shadow: Option<&AnimatorWriteShadow>,
) -> RhaiHostQueryResult {
    match query {
        RhaiAnimatorQuery::ClipDuration {
            entity_bits,
            layer_id,
            state_hash,
        } => RhaiHostQueryResult::Float(
            ctx.anim_clip_duration(entity_bits, layer_id, state_hash, shadow)
                .unwrap_or(-1.0),
        ),
        RhaiAnimatorQuery::StateEffectiveDuration {
            entity_bits,
            layer_id,
            state_hash,
        } => RhaiHostQueryResult::Float(
            ctx.anim_state_effective_duration(entity_bits, layer_id, state_hash, shadow)
                .unwrap_or(-1.0),
        ),
        RhaiAnimatorQuery::StateName {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Text(
            ctx.anim_layer_state(entity_bits, layer_id)
                .map(|s| s.state_name.clone())
                .unwrap_or_default(),
        ),
        RhaiAnimatorQuery::StateHash {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Int(
            ctx.anim_layer_state(entity_bits, layer_id)
                .map_or(0, |s| s.state_hash as i64),
        ),
        RhaiAnimatorQuery::NextStateName {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Text(
            ctx.anim_layer_state(entity_bits, layer_id)
                .filter(|s| s.is_transitioning)
                .map(|s| s.next_state_name.clone())
                .unwrap_or_default(),
        ),
        RhaiAnimatorQuery::NextStateHash {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Int(
            ctx.anim_layer_state(entity_bits, layer_id)
                .filter(|s| s.is_transitioning)
                .map_or(0, |s| s.next_state_hash as i64),
        ),
        RhaiAnimatorQuery::NormalizedTime {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Float(
            ctx.anim_layer_state(entity_bits, layer_id)
                .map_or(0.0, |s| s.normalized_time),
        ),
        RhaiAnimatorQuery::TransitionProgress {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Float(
            ctx.anim_layer_state(entity_bits, layer_id)
                .map_or(0.0, |s| s.transition_progress),
        ),
        RhaiAnimatorQuery::IsTransitioning {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Bool(
            ctx.anim_layer_state(entity_bits, layer_id)
                .is_some_and(|s| s.is_transitioning),
        ),
        RhaiAnimatorQuery::LoopCount {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Int(
            ctx.anim_layer_state(entity_bits, layer_id)
                .map_or(0, |s| i64::from(s.loop_count)),
        ),
        RhaiAnimatorQuery::TotalNormalizedTime {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Float64(
            ctx.anim_layer_state(entity_bits, layer_id)
                .map_or(0.0, |s| s.total_normalized_time),
        ),
        RhaiAnimatorQuery::IsPaused {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Bool(
            ctx.anim_layer_state(entity_bits, layer_id)
                .is_some_and(|s| s.is_paused),
        ),
        RhaiAnimatorQuery::IsFinished {
            entity_bits,
            layer_id,
        } => RhaiHostQueryResult::Bool(
            ctx.anim_layer_state(entity_bits, layer_id)
                .is_some_and(|s| s.is_finished),
        ),
    }
}
