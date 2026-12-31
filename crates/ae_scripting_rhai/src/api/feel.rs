// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai bindings for combat-feel primitives: simulation time scaling, unscaled hitstop impact
//! freezes, and deterministic directional camera shake.

use super::helpers::{dyn_num_raw, expect_f32, push_deferred, query_host};
use crate::bridge::{RhaiDeferredOp, RhaiHostQuery};
use ae_scripting::{
    FeelScriptCommand, sanitize_camera_shake, sanitize_hitstop, sanitize_time_scale,
};
use rhai::{Dynamic, Engine, EvalAltResult, NativeCallContext};

pub(super) fn register_feel(engine: &mut Engine) {
    engine.register_fn(
        "set_time_scale",
        |ctx: NativeCallContext, scale: Dynamic| -> Result<bool, Box<EvalAltResult>> {
            let Some(clean) = sanitize_time_scale(dyn_num_raw(scale)?) else {
                return Ok(false);
            };
            push_deferred(
                &ctx,
                RhaiDeferredOp::Feel(FeelScriptCommand::SetTimeScale(clean)),
            )?;
            Ok(true)
        },
    );

    engine.register_fn("get_time_scale", |ctx: NativeCallContext| {
        expect_f32(query_host(&ctx, RhaiHostQuery::GetTimeScale)?)
    });

    engine.register_fn(
        "trigger_hitstop",
        |ctx: NativeCallContext, dur: Dynamic| -> Result<bool, Box<EvalAltResult>> {
            let Some((duration_secs, scale)) = sanitize_hitstop(dyn_num_raw(dur)?, 0.0) else {
                return Ok(false);
            };
            push_deferred(
                &ctx,
                RhaiDeferredOp::Feel(FeelScriptCommand::TriggerHitstop {
                    duration_secs,
                    scale,
                }),
            )?;
            Ok(true)
        },
    );

    engine.register_fn(
        "trigger_hitstop",
        |ctx: NativeCallContext,
         dur: Dynamic,
         scale: Dynamic|
         -> Result<bool, Box<EvalAltResult>> {
            let Some((duration_secs, clean_scale)) =
                sanitize_hitstop(dyn_num_raw(dur)?, dyn_num_raw(scale)?)
            else {
                return Ok(false);
            };
            push_deferred(
                &ctx,
                RhaiDeferredOp::Feel(FeelScriptCommand::TriggerHitstop {
                    duration_secs,
                    scale: clean_scale,
                }),
            )?;
            Ok(true)
        },
    );

    engine.register_fn(
        "camera_shake",
        |ctx: NativeCallContext,
         intensity: Dynamic,
         duration: Dynamic|
         -> Result<bool, Box<EvalAltResult>> {
            let Some((amp, dur, dir)) =
                sanitize_camera_shake(dyn_num_raw(intensity)?, dyn_num_raw(duration)?, [0.0, 0.0])
            else {
                return Ok(false);
            };
            push_deferred(
                &ctx,
                RhaiDeferredOp::Feel(FeelScriptCommand::CameraShake {
                    intensity: amp,
                    duration_secs: dur,
                    dir,
                }),
            )?;
            Ok(true)
        },
    );

    engine.register_fn(
        "camera_shake",
        |ctx: NativeCallContext,
         intensity: Dynamic,
         duration: Dynamic,
         dir_x: Dynamic,
         dir_y: Dynamic|
         -> Result<bool, Box<EvalAltResult>> {
            let Some((amp, dur, dir)) = sanitize_camera_shake(
                dyn_num_raw(intensity)?,
                dyn_num_raw(duration)?,
                [dyn_num_raw(dir_x)?, dyn_num_raw(dir_y)?],
            ) else {
                return Ok(false);
            };
            push_deferred(
                &ctx,
                RhaiDeferredOp::Feel(FeelScriptCommand::CameraShake {
                    intensity: amp,
                    duration_secs: dur,
                    dir,
                }),
            )?;
            Ok(true)
        },
    );
}
