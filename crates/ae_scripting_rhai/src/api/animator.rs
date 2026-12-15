// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai bindings for Animator parameters, curve/state queries, Montages, and Motion Warping.

use super::helpers::{
    dyn_to_f32, expect_bool, expect_f32, expect_f64, expect_i64, expect_string, push_deferred,
    query_host, runtime_err,
};
use crate::bridge::{RhaiAnimatorQuery, RhaiDeferredOp, RhaiHostQuery};
use crate::types::{EntityHandle, RhaiVec3};
use ae_scripting::animator_name_hash;
use rhai::{Dynamic, Engine, EvalAltResult, NativeCallContext};

pub(super) fn register_animator(engine: &mut Engine) {
    register_params_and_queries(engine);
    register_playback_and_durations(engine);
    register_layer_state_queries(engine);
    register_montages_and_warps(engine);
}

fn parse_layer_id(fn_name: &str, layer_id: i64) -> Result<u32, Box<EvalAltResult>> {
    u32::try_from(layer_id).map_err(|_| runtime_err(format!("{fn_name} layer_id must be >= 0")))
}

fn register_params_and_queries(engine: &mut Engine) {
    engine.register_fn(
        "anim_set_bool",
        |ctx: NativeCallContext, e: EntityHandle, param: &str, value: bool| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimSetBool {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                    value,
                },
            )
        },
    );
    engine.register_fn(
        "anim_set_int",
        |ctx: NativeCallContext, e: EntityHandle, param: &str, value: i64| {
            let clamped =
                i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX });
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimSetInt {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                    value: clamped,
                },
            )
        },
    );
    engine.register_fn(
        "anim_set_float",
        |ctx: NativeCallContext, e: EntityHandle, param: &str, value: Dynamic| {
            let scalar = dyn_to_f32(value)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimSetFloat {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                    value: scalar,
                },
            )
        },
    );
    engine.register_fn(
        "anim_set_trigger",
        |ctx: NativeCallContext, e: EntityHandle, param: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimSetTrigger {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                },
            )
        },
    );
    engine.register_fn(
        "anim_reset_trigger",
        |ctx: NativeCallContext, e: EntityHandle, param: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimResetTrigger {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                },
            )
        },
    );

    engine.register_fn(
        "anim_get_bool",
        |ctx: NativeCallContext, e: EntityHandle, param: &str| {
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::AnimGetBool {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "anim_get_int",
        |ctx: NativeCallContext, e: EntityHandle, param: &str| {
            expect_i64(query_host(
                &ctx,
                RhaiHostQuery::AnimGetInt {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "anim_get_float",
        |ctx: NativeCallContext, e: EntityHandle, param: &str| {
            expect_f32(query_host(
                &ctx,
                RhaiHostQuery::AnimGetFloat {
                    entity_bits: e.bits,
                    param: param.to_owned(),
                },
            )?)
            .map(f64::from)
        },
    );
    engine.register_fn(
        "anim_get_curve",
        |ctx: NativeCallContext, e: EntityHandle, curve: &str| {
            expect_f32(query_host(
                &ctx,
                RhaiHostQuery::AnimGetCurve {
                    entity_bits: e.bits,
                    curve: curve.to_owned(),
                },
            )?)
            .map(f64::from)
        },
    );
    engine.register_fn(
        "anim_is_in_state",
        |ctx: NativeCallContext, e: EntityHandle, layer_id: i64, state_name: &str| {
            let lid = parse_layer_id("anim_is_in_state", layer_id)?;
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::AnimIsInState {
                    entity_bits: e.bits,
                    layer_id: lid,
                    state_name: state_name.to_owned(),
                },
            )?)
        },
    );
}

fn register_playback_and_durations(engine: &mut Engine) {
    engine.register_fn("anim_name_hash", |name: &str| -> i64 {
        animator_name_hash(name) as i64
    });
    engine.register_fn(
        "anim_set_speed",
        |ctx: NativeCallContext, e: EntityHandle, speed: Dynamic| {
            let scalar = dyn_to_f32(speed)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimSetSpeed {
                    entity_bits: e.bits,
                    speed: scalar,
                },
            )
        },
    );
    engine.register_fn(
        "anim_play",
        |ctx: NativeCallContext, e: EntityHandle, state_name: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimPlay {
                    entity_bits: e.bits,
                    layer_id: 0,
                    state_name: state_name.to_owned(),
                    normalized_time: 0.0,
                },
            )
        },
    );
    engine.register_fn(
        "anim_play",
        |ctx: NativeCallContext, e: EntityHandle, layer_id: i64, state_name: &str| {
            let lid = parse_layer_id("anim_play", layer_id)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimPlay {
                    entity_bits: e.bits,
                    layer_id: lid,
                    state_name: state_name.to_owned(),
                    normalized_time: 0.0,
                },
            )
        },
    );
    engine.register_fn(
        "anim_play",
        |ctx: NativeCallContext,
         e: EntityHandle,
         layer_id: i64,
         state_name: &str,
         normalized_time: Dynamic| {
            let lid = parse_layer_id("anim_play", layer_id)?;
            let norm = dyn_to_f32(normalized_time)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimPlay {
                    entity_bits: e.bits,
                    layer_id: lid,
                    state_name: state_name.to_owned(),
                    normalized_time: norm,
                },
            )
        },
    );
    engine.register_fn(
        "anim_crossfade",
        |ctx: NativeCallContext, e: EntityHandle, state_name: &str, duration_secs: Dynamic| {
            let dur = dyn_to_f32(duration_secs)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimCrossfade {
                    entity_bits: e.bits,
                    layer_id: 0,
                    state_name: state_name.to_owned(),
                    duration_secs: dur,
                },
            )
        },
    );
    engine.register_fn(
        "anim_crossfade",
        |ctx: NativeCallContext,
         e: EntityHandle,
         layer_id: i64,
         state_name: &str,
         duration_secs: Dynamic| {
            let lid = parse_layer_id("anim_crossfade", layer_id)?;
            let dur = dyn_to_f32(duration_secs)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimCrossfade {
                    entity_bits: e.bits,
                    layer_id: lid,
                    state_name: state_name.to_owned(),
                    duration_secs: dur,
                },
            )
        },
    );

    engine.register_fn(
        "anim_clip_duration",
        |ctx: NativeCallContext, e: EntityHandle, state_name: &str| {
            let q = RhaiAnimatorQuery::ClipDuration {
                entity_bits: e.bits,
                layer_id: 0,
                state_hash: animator_name_hash(state_name),
            };
            expect_f32(query_host(&ctx, RhaiHostQuery::Animator(q))?).map(f64::from)
        },
    );
    engine.register_fn(
        "anim_clip_duration",
        |ctx: NativeCallContext, e: EntityHandle, layer_id: i64, state_name: &str| {
            let lid = parse_layer_id("anim_clip_duration", layer_id)?;
            let q = RhaiAnimatorQuery::ClipDuration {
                entity_bits: e.bits,
                layer_id: lid,
                state_hash: animator_name_hash(state_name),
            };
            expect_f32(query_host(&ctx, RhaiHostQuery::Animator(q))?).map(f64::from)
        },
    );
    engine.register_fn(
        "anim_clip_duration_by_hash",
        |ctx: NativeCallContext, e: EntityHandle, layer_id: i64, state_hash: i64| {
            let lid = parse_layer_id("anim_clip_duration_by_hash", layer_id)?;
            let q = RhaiAnimatorQuery::ClipDuration {
                entity_bits: e.bits,
                layer_id: lid,
                state_hash: state_hash as u64,
            };
            expect_f32(query_host(&ctx, RhaiHostQuery::Animator(q))?).map(f64::from)
        },
    );
    engine.register_fn(
        "anim_state_effective_duration",
        |ctx: NativeCallContext, e: EntityHandle, state_name: &str| {
            let q = RhaiAnimatorQuery::StateEffectiveDuration {
                entity_bits: e.bits,
                layer_id: 0,
                state_hash: animator_name_hash(state_name),
            };
            expect_f32(query_host(&ctx, RhaiHostQuery::Animator(q))?).map(f64::from)
        },
    );
    engine.register_fn(
        "anim_state_effective_duration",
        |ctx: NativeCallContext, e: EntityHandle, layer_id: i64, state_name: &str| {
            let lid = parse_layer_id("anim_state_effective_duration", layer_id)?;
            let q = RhaiAnimatorQuery::StateEffectiveDuration {
                entity_bits: e.bits,
                layer_id: lid,
                state_hash: animator_name_hash(state_name),
            };
            expect_f32(query_host(&ctx, RhaiHostQuery::Animator(q))?).map(f64::from)
        },
    );
    engine.register_fn(
        "anim_state_effective_duration_by_hash",
        |ctx: NativeCallContext, e: EntityHandle, layer_id: i64, state_hash: i64| {
            let lid = parse_layer_id("anim_state_effective_duration_by_hash", layer_id)?;
            let q = RhaiAnimatorQuery::StateEffectiveDuration {
                entity_bits: e.bits,
                layer_id: lid,
                state_hash: state_hash as u64,
            };
            expect_f32(query_host(&ctx, RhaiHostQuery::Animator(q))?).map(f64::from)
        },
    );
}

macro_rules! reg_layer_query {
    ($engine:expr, $name:literal, $variant:ident, $decode:expr) => {{
        $engine.register_fn($name, move |ctx: NativeCallContext, e: EntityHandle| {
            $decode(query_host(
                &ctx,
                RhaiHostQuery::Animator(RhaiAnimatorQuery::$variant {
                    entity_bits: e.bits,
                    layer_id: 0,
                }),
            )?)
        });
        $engine.register_fn(
            $name,
            move |ctx: NativeCallContext, e: EntityHandle, layer_id: i64| {
                let lid = parse_layer_id($name, layer_id)?;
                $decode(query_host(
                    &ctx,
                    RhaiHostQuery::Animator(RhaiAnimatorQuery::$variant {
                        entity_bits: e.bits,
                        layer_id: lid,
                    }),
                )?)
            },
        );
    }};
}

fn decode_f32_as_f64(res: crate::bridge::RhaiHostQueryResult) -> Result<f64, Box<EvalAltResult>> {
    expect_f32(res).map(f64::from)
}

fn register_layer_state_queries(engine: &mut Engine) {
    reg_layer_query!(engine, "anim_state_name", StateName, expect_string);
    reg_layer_query!(engine, "anim_state_hash", StateHash, expect_i64);
    reg_layer_query!(engine, "anim_next_state_name", NextStateName, expect_string);
    reg_layer_query!(engine, "anim_next_state_hash", NextStateHash, expect_i64);
    reg_layer_query!(
        engine,
        "anim_normalized_time",
        NormalizedTime,
        decode_f32_as_f64
    );
    reg_layer_query!(
        engine,
        "anim_transition_progress",
        TransitionProgress,
        decode_f32_as_f64
    );
    reg_layer_query!(
        engine,
        "anim_is_transitioning",
        IsTransitioning,
        expect_bool
    );
    reg_layer_query!(engine, "anim_loop_count", LoopCount, expect_i64);
    reg_layer_query!(
        engine,
        "anim_total_normalized_time",
        TotalNormalizedTime,
        expect_f64
    );
    reg_layer_query!(engine, "anim_is_paused", IsPaused, expect_bool);
    reg_layer_query!(engine, "anim_is_finished", IsFinished, expect_bool);
}

fn register_montages_and_warps(engine: &mut Engine) {
    engine.register_fn(
        "montage_play",
        |ctx: NativeCallContext,
         e: EntityHandle,
         montage: &str,
         section: &str,
         play_rate: Dynamic| {
            let rate = dyn_to_f32(play_rate)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::MontagePlay {
                    entity_bits: e.bits,
                    montage: montage.to_owned(),
                    section: (!section.is_empty()).then(|| section.to_owned()),
                    play_rate: rate,
                },
            )
        },
    );
    engine.register_fn(
        "montage_play",
        |ctx: NativeCallContext, e: EntityHandle, montage: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::MontagePlay {
                    entity_bits: e.bits,
                    montage: montage.to_owned(),
                    section: None,
                    play_rate: 1.0,
                },
            )
        },
    );
    engine.register_fn(
        "montage_jump_to_section",
        |ctx: NativeCallContext, e: EntityHandle, montage: &str, section: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::MontageJumpToSection {
                    entity_bits: e.bits,
                    montage: montage.to_owned(),
                    section: section.to_owned(),
                },
            )
        },
    );
    engine.register_fn(
        "montage_set_next_section",
        |ctx: NativeCallContext, e: EntityHandle, montage: &str, from_sec: &str, next_sec: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::MontageSetNextSection {
                    entity_bits: e.bits,
                    montage: montage.to_owned(),
                    from_section: from_sec.to_owned(),
                    next_section: (!next_sec.is_empty()).then(|| next_sec.to_owned()),
                },
            )
        },
    );
    engine.register_fn(
        "montage_stop",
        |ctx: NativeCallContext, e: EntityHandle, montage: &str, blend_out: Dynamic| {
            let dur = dyn_to_f32(blend_out)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::MontageStop {
                    entity_bits: e.bits,
                    montage: montage.to_owned(),
                    blend_out: (dur >= 0.0).then_some(dur),
                },
            )
        },
    );
    engine.register_fn(
        "montage_stop",
        |ctx: NativeCallContext, e: EntityHandle, montage: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::MontageStop {
                    entity_bits: e.bits,
                    montage: montage.to_owned(),
                    blend_out: None,
                },
            )
        },
    );

    engine.register_fn(
        "anim_set_warp_target",
        |ctx: NativeCallContext, e: EntityHandle, target: &str, pos: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimSetWarpTarget {
                    entity_bits: e.bits,
                    target: target.to_owned(),
                    position: pos.to_array(),
                    rotation: None,
                },
            )
        },
    );
    engine.register_fn(
        "anim_set_warp_target",
        |ctx: NativeCallContext,
         e: EntityHandle,
         target: &str,
         pos: RhaiVec3,
         qx: Dynamic,
         qy: Dynamic,
         qz: Dynamic,
         qw: Dynamic| {
            let quat = [
                dyn_to_f32(qx)?,
                dyn_to_f32(qy)?,
                dyn_to_f32(qz)?,
                dyn_to_f32(qw)?,
            ];
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimSetWarpTarget {
                    entity_bits: e.bits,
                    target: target.to_owned(),
                    position: pos.to_array(),
                    rotation: Some(quat),
                },
            )
        },
    );
    engine.register_fn(
        "anim_clear_warp_target",
        |ctx: NativeCallContext, e: EntityHandle, target: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::AnimClearWarpTarget {
                    entity_bits: e.bits,
                    target: target.to_owned(),
                },
            )
        },
    );
}
