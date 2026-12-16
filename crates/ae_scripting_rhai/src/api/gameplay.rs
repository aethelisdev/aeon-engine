// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai physics, input, spawning, light/PBR/camera/HUD, audio, signal, timer, cross-script call,
//! debug drawing, timing, and caller-tracked logging registrations.

use super::helpers::{
    dyn_to_f32, dyn_to_vec3, dyn_to_vec4, expect_bool, expect_entity, expect_entity_array,
    expect_f32, expect_opt_f64, expect_opt_vec3, push_deferred, query_host, runtime_err,
    with_tag_ctx,
};
use super::input_names::{parse_key_code, parse_mouse_button};
use crate::bridge::{ActionQueryMode, RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult};
use crate::properties::property_value_to_dynamic;
use crate::timers::RhaiTimerTarget;
use crate::types::{EntityHandle, RhaiColorRgba, RhaiEntityGuid, RhaiRaycastHit, RhaiVec3};
use ae_scripting::{ScriptLogLevel, audio_channel_hash};
use rhai::{Dynamic, Engine, EvalAltResult, FnPtr, NativeCallContext};

pub(super) fn register_gameplay(engine: &mut Engine) {
    register_physics(engine);
    register_input(engine);
    register_spawning_and_queries(engine);
    register_scene_and_media(engine);
    register_messaging_and_timers(engine);
    register_debug_logs_and_time(engine);
}

fn register_physics(engine: &mut Engine) {
    engine.register_fn(
        "set_velocity",
        |ctx: NativeCallContext, e: EntityHandle, x: Dynamic, y: Dynamic, z: Dynamic| {
            let vel = dyn_to_vec3(x, y, z)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetLinearVelocity {
                    entity_bits: e.bits,
                    vel,
                },
            )
        },
    );
    engine.register_fn(
        "set_velocity",
        |ctx: NativeCallContext, e: EntityHandle, v: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetLinearVelocity {
                    entity_bits: e.bits,
                    vel: v.to_array(),
                },
            )
        },
    );
    engine.register_fn(
        "add_force",
        |ctx: NativeCallContext, e: EntityHandle, v: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::AddForce {
                    entity_bits: e.bits,
                    force: v.to_array(),
                },
            )
        },
    );
    engine.register_fn(
        "apply_impulse",
        |ctx: NativeCallContext, e: EntityHandle, v: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::ApplyImpulse {
                    entity_bits: e.bits,
                    impulse: v.to_array(),
                },
            )
        },
    );
    engine.register_fn(
        "set_angular_velocity",
        |ctx: NativeCallContext, e: EntityHandle, v: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetAngularVelocity {
                    entity_bits: e.bits,
                    ang_vel: v.to_array(),
                },
            )
        },
    );
    engine.register_fn(
        "move_character",
        |ctx: NativeCallContext, e: EntityHandle, desired: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::MoveCharacter {
                    entity_bits: e.bits,
                    desired: desired.to_array(),
                },
            )
        },
    );
    engine.register_fn(
        "get_linear_velocity",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetLinearVelocity(e.bits))?)
        },
    );
    engine.register_fn(
        "physics_raycast",
        |ctx: NativeCallContext,
         origin: RhaiVec3,
         direction: RhaiVec3,
         max_distance: Dynamic,
         exclude: EntityHandle,
         exclude_sensors: bool|
         -> Result<RhaiRaycastHit, Box<EvalAltResult>> {
            let max_dist = dyn_to_f32(max_distance)?;
            match query_host(
                &ctx,
                RhaiHostQuery::PhysicsRaycast {
                    origin: origin.to_array(),
                    direction: direction.to_array(),
                    max_distance: max_dist,
                    exclude_bits: exclude.is_valid().then_some(exclude.bits),
                    exclude_sensors,
                },
            )? {
                RhaiHostQueryResult::Raycast(hit) => Ok(hit),
                _ => Err(runtime_err(
                    "Unexpected host query response type (expected Raycast)",
                )),
            }
        },
    );
    engine.register_fn(
        "overlap_sphere",
        |ctx: NativeCallContext, center: RhaiVec3, radius: Dynamic, exclude_sensors: bool| {
            let r = dyn_to_f32(radius)?;
            expect_entity_array(query_host(
                &ctx,
                RhaiHostQuery::OverlapSphere {
                    center: center.to_array(),
                    radius: r,
                    exclude_sensors,
                },
            )?)
        },
    );
}

fn register_input(engine: &mut Engine) {
    engine.register_fn(
        "is_action_pressed",
        |ctx: NativeCallContext, action: &str| {
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::ActionState {
                    action: action.to_owned(),
                    mode: ActionQueryMode::Pressed,
                },
            )?)
        },
    );
    engine.register_fn(
        "is_action_just_pressed",
        |ctx: NativeCallContext, action: &str| {
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::ActionState {
                    action: action.to_owned(),
                    mode: ActionQueryMode::JustPressed,
                },
            )?)
        },
    );
    engine.register_fn(
        "is_action_just_released",
        |ctx: NativeCallContext, action: &str| {
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::ActionState {
                    action: action.to_owned(),
                    mode: ActionQueryMode::JustReleased,
                },
            )?)
        },
    );
    engine.register_fn("get_axis", |ctx: NativeCallContext, axis: &str| {
        expect_f32(query_host(&ctx, RhaiHostQuery::GetAxis(axis.to_owned()))?).map(f64::from)
    });
    engine.register_fn(
        "is_key_pressed",
        |ctx: NativeCallContext, key_name: &str| {
            let Some(key) = parse_key_code(key_name) else {
                return Ok(false);
            };
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::KeyState {
                    key,
                    just_pressed: false,
                },
            )?)
        },
    );
    engine.register_fn(
        "is_key_just_pressed",
        |ctx: NativeCallContext, key_name: &str| {
            let Some(key) = parse_key_code(key_name) else {
                return Ok(false);
            };
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::KeyState {
                    key,
                    just_pressed: true,
                },
            )?)
        },
    );
    engine.register_fn(
        "is_mouse_button_pressed",
        |ctx: NativeCallContext, btn_name: &str| {
            let Some(btn) = parse_mouse_button(btn_name) else {
                return Ok(false);
            };
            expect_bool(query_host(&ctx, RhaiHostQuery::MouseButtonPressed(btn))?)
        },
    );
    engine.register_fn("mouse_delta", |ctx: NativeCallContext| {
        match query_host(&ctx, RhaiHostQuery::MouseDelta)? {
            RhaiHostQueryResult::Vec2([dx, dy]) => Ok(RhaiVec3::new(dx, dy, 0.0)),
            _ => Err(runtime_err(
                "Unexpected host query response type (expected Vec2)",
            )),
        }
    });
}

fn register_spawning_and_queries(engine: &mut Engine) {
    engine.register_fn("is_alive", |ctx: NativeCallContext, e: EntityHandle| {
        expect_bool(query_host(&ctx, RhaiHostQuery::IsAlive(e.bits))?)
    });
    engine.register_fn("spawn_empty", |ctx: NativeCallContext| {
        expect_entity(query_host(&ctx, RhaiHostQuery::SpawnEmpty)?)
    });
    engine.register_fn(
        "spawn_prefab",
        |ctx: NativeCallContext, path: &str, pos: RhaiVec3| {
            expect_entity(query_host(
                &ctx,
                RhaiHostQuery::SpawnPrefab {
                    path: path.to_owned(),
                    position: pos.to_array(),
                    rotation_quat: None,
                },
            )?)
        },
    );
    engine.register_fn(
        "spawn_prefab_with_rotation",
        |ctx: NativeCallContext,
         path: &str,
         pos: RhaiVec3,
         qx: Dynamic,
         qy: Dynamic,
         qz: Dynamic,
         qw: Dynamic| {
            let quat = dyn_to_vec4(qx, qy, qz, qw)?;
            expect_entity(query_host(
                &ctx,
                RhaiHostQuery::SpawnPrefab {
                    path: path.to_owned(),
                    position: pos.to_array(),
                    rotation_quat: Some(quat),
                },
            )?)
        },
    );
    engine.register_fn("find_player", |ctx: NativeCallContext| {
        expect_entity(query_host(&ctx, RhaiHostQuery::FindPlayer)?)
    });
    engine.register_fn(
        "find_by_guid",
        |ctx: NativeCallContext, guid: RhaiEntityGuid| {
            expect_entity(query_host(&ctx, RhaiHostQuery::FindByGuid(guid.raw))?)
        },
    );
    engine.register_fn("find_by_tag", |ctx: NativeCallContext, tag: &str| {
        expect_entity_array(query_host(&ctx, RhaiHostQuery::FindByTag(tag.to_owned()))?)
    });
    engine.register_fn(
        "get_script_property",
        |ctx: NativeCallContext,
         e: EntityHandle,
         prop_name: &str|
         -> Result<Dynamic, Box<EvalAltResult>> {
            match query_host(
                &ctx,
                RhaiHostQuery::GetScriptProperty {
                    entity_bits: e.bits,
                    prop_name: prop_name.to_owned(),
                },
            )? {
                RhaiHostQueryResult::Property(Some(val)) => Ok(property_value_to_dynamic(&val)),
                RhaiHostQueryResult::Property(None) => Ok(Dynamic::UNIT),
                _ => Err(runtime_err(
                    "Unexpected host query response type (expected Property)",
                )),
            }
        },
    );
}

fn register_scene_and_media(engine: &mut Engine) {
    engine.register_fn(
        "set_light_params",
        |ctx: NativeCallContext, e: EntityHandle, color: RhaiVec3, intensity: Dynamic| {
            let intensity_f32 = dyn_to_f32(intensity)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetLightParams {
                    entity_bits: e.bits,
                    color: color.to_array(),
                    intensity: intensity_f32,
                },
            )
        },
    );
    engine.register_fn(
        "get_light_params",
        |ctx: NativeCallContext, e: EntityHandle| match query_host(
            &ctx,
            RhaiHostQuery::GetLightParams(e.bits),
        )? {
            RhaiHostQueryResult::OptLight(Some((rgb, intensity))) => Ok(Dynamic::from(
                RhaiColorRgba::new(rgb[0], rgb[1], rgb[2], intensity),
            )),
            RhaiHostQueryResult::OptLight(None) => Ok(Dynamic::UNIT),
            _ => Err(runtime_err(
                "Unexpected host query response type (expected OptLight)",
            )),
        },
    );
    engine.register_fn(
        "set_camera_fov",
        |ctx: NativeCallContext, e: EntityHandle, fov_y: Dynamic| {
            let fov = dyn_to_f32(fov_y)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetCameraFov {
                    entity_bits: e.bits,
                    fov_y: fov,
                },
            )
        },
    );
    engine.register_fn(
        "get_camera_fov",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_f64(query_host(&ctx, RhaiHostQuery::GetCameraFov(e.bits))?)
        },
    );
    engine.register_fn(
        "set_pbr_params",
        |ctx: NativeCallContext,
         e: EntityHandle,
         base_color: RhaiColorRgba,
         metallic: Dynamic,
         roughness: Dynamic,
         emissive: RhaiVec3,
         emissive_intensity: Dynamic| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetPbrParams {
                    entity_bits: e.bits,
                    base_color: base_color.to_array(),
                    metallic: dyn_to_f32(metallic)?,
                    roughness: dyn_to_f32(roughness)?,
                    emissive: emissive.to_array(),
                    emissive_intensity: dyn_to_f32(emissive_intensity)?,
                },
            )
        },
    );
    engine.register_fn(
        "set_ui_text",
        |ctx: NativeCallContext, e: EntityHandle, text: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetUiText {
                    entity_bits: e.bits,
                    text: text.to_owned(),
                },
            )
        },
    );
    engine.register_fn(
        "set_ui_progress",
        |ctx: NativeCallContext, e: EntityHandle, value: Dynamic| {
            let val = dyn_to_f32(value)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetUiProgress {
                    entity_bits: e.bits,
                    value: val,
                },
            )
        },
    );
    engine.register_fn(
        "play_audio",
        |ctx: NativeCallContext, clip_path: &str, volume: Dynamic, pitch: Dynamic| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::PlayAudio {
                    clip_path: clip_path.to_owned(),
                    volume: dyn_to_f32(volume)?,
                    pitch: dyn_to_f32(pitch)?,
                },
            )
        },
    );
    engine.register_fn(
        "play_audio_channel",
        |ctx: NativeCallContext,
         channel: &str,
         clip_path: &str,
         volume: Dynamic,
         pitch: Dynamic,
         looped: bool| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::PlayAudioChannel {
                    channel_id: audio_channel_hash(channel),
                    clip_path: clip_path.to_owned(),
                    volume: dyn_to_f32(volume)?,
                    pitch: dyn_to_f32(pitch)?,
                    looping: looped,
                },
            )
        },
    );
    engine.register_fn(
        "stop_audio_channel",
        |ctx: NativeCallContext, channel: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::StopAudioChannel {
                    channel_id: audio_channel_hash(channel),
                },
            )
        },
    );
    engine.register_fn(
        "set_audio_channel_volume",
        |ctx: NativeCallContext, channel: &str, volume: Dynamic| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetAudioChannelVolume {
                    channel_id: audio_channel_hash(channel),
                    volume: dyn_to_f32(volume)?,
                },
            )
        },
    );
    engine.register_fn(
        "set_audio_channel_pitch",
        |ctx: NativeCallContext, channel: &str, pitch: Dynamic| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetAudioChannelPitch {
                    channel_id: audio_channel_hash(channel),
                    pitch: dyn_to_f32(pitch)?,
                },
            )
        },
    );
    engine.register_fn(
        "is_audio_channel_playing",
        |ctx: NativeCallContext, channel: &str| {
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::IsAudioChannelPlaying(audio_channel_hash(channel)),
            )?)
        },
    );
    engine.register_fn(
        "emit_named_event",
        |ctx: NativeCallContext, event_name: &str, payload: Dynamic| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::EmitNamedEvent {
                    event_name: event_name.to_owned(),
                    payload_f32: dyn_to_f32(payload)?,
                },
            )
        },
    );
    engine.register_fn(
        "set_cursor_locked",
        |ctx: NativeCallContext, locked: bool| {
            push_deferred(&ctx, RhaiDeferredOp::SetCursorLocked(locked))
        },
    );
}

fn register_messaging_and_timers(engine: &mut Engine) {
    engine.register_fn(
        "send_signal",
        |ctx: NativeCallContext,
         target: EntityHandle,
         signal_name: &str,
         p0: Dynamic,
         p1: Dynamic,
         p2: Dynamic,
         p3: Dynamic| {
            let payload = dyn_to_vec4(p0, p1, p2, p3)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SendSignal {
                    target_bits: target.bits,
                    signal_name: signal_name.to_owned(),
                    payload,
                },
            )
        },
    );
    engine.register_fn(
        "broadcast_signal",
        |ctx: NativeCallContext,
         signal_name: &str,
         p0: Dynamic,
         p1: Dynamic,
         p2: Dynamic,
         p3: Dynamic| {
            let payload = dyn_to_vec4(p0, p1, p2, p3)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SendSignal {
                    target_bits: 0,
                    signal_name: signal_name.to_owned(),
                    payload,
                },
            )
        },
    );
    engine.register_fn(
        "subscribe_signal",
        |ctx: NativeCallContext, signal_name: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SubscribeSignal(signal_name.to_owned()),
            )
        },
    );
    engine.register_fn(
        "unsubscribe_signal",
        |ctx: NativeCallContext, signal_name: &str| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::UnsubscribeSignal(signal_name.to_owned()),
            )
        },
    );
    engine.register_fn(
        "after",
        |ctx: NativeCallContext, delay_sec: Dynamic, cb: FnPtr| {
            let delay = dyn_to_f32(delay_sec)?;
            with_tag_ctx(&ctx, |t| {
                Ok(t.schedule_callback_timer(RhaiTimerTarget::Closure(cb), delay, false))
            })
        },
    );
    engine.register_fn(
        "after",
        |ctx: NativeCallContext, delay_sec: Dynamic, fn_name: &str| {
            let delay = dyn_to_f32(delay_sec)?;
            with_tag_ctx(&ctx, |t| {
                Ok(t.schedule_callback_timer(
                    RhaiTimerTarget::ScriptFn(fn_name.to_owned()),
                    delay,
                    false,
                ))
            })
        },
    );
    engine.register_fn(
        "every",
        |ctx: NativeCallContext, interval_sec: Dynamic, cb: FnPtr| {
            let delay = dyn_to_f32(interval_sec)?;
            with_tag_ctx(&ctx, |t| {
                Ok(t.schedule_callback_timer(RhaiTimerTarget::Closure(cb), delay, true))
            })
        },
    );
    engine.register_fn(
        "every",
        |ctx: NativeCallContext, interval_sec: Dynamic, fn_name: &str| {
            let delay = dyn_to_f32(interval_sec)?;
            with_tag_ctx(&ctx, |t| {
                Ok(t.schedule_callback_timer(
                    RhaiTimerTarget::ScriptFn(fn_name.to_owned()),
                    delay,
                    true,
                ))
            })
        },
    );
    engine.register_fn(
        "schedule_timer",
        |ctx: NativeCallContext, timer_name: &str, delay_sec: Dynamic, repeat: bool| {
            let delay = dyn_to_f32(delay_sec)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::ScheduleTimer {
                    timer_name: timer_name.to_owned(),
                    delay_sec: delay,
                    repeat,
                },
            )
        },
    );
    engine.register_fn(
        "cancel_timer",
        |ctx: NativeCallContext, timer_token: &str| {
            with_tag_ctx(&ctx, |t| {
                t.cancel_callback_timer(timer_token);
                Ok(())
            })
        },
    );
    engine.register_fn(
        "call_script",
        |ctx: NativeCallContext,
         target: EntityHandle,
         script_path: &str,
         fn_name: &str,
         payload: &str| {
            expect_bool(query_host(
                &ctx,
                RhaiHostQuery::CallScript {
                    target_bits: target.bits,
                    script_path: script_path.to_owned(),
                    fn_name: fn_name.to_owned(),
                    payload: payload.as_bytes().to_vec(),
                },
            )?)
        },
    );
}

fn register_debug_logs_and_time(engine: &mut Engine) {
    engine.register_fn(
        "debug_draw_line",
        |ctx: NativeCallContext, start: RhaiVec3, end: RhaiVec3, color: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::DebugLine {
                    start: start.to_array(),
                    end: end.to_array(),
                    color: color.to_array(),
                },
            )
        },
    );
    engine.register_fn(
        "debug_draw_sphere",
        |ctx: NativeCallContext, center: RhaiVec3, radius: Dynamic, color: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::DebugSphere {
                    center: center.to_array(),
                    radius: dyn_to_f32(radius)?,
                    color: color.to_array(),
                },
            )
        },
    );

    register_log_fn(engine, "log_info", ScriptLogLevel::Info);
    register_log_fn(engine, "log_warn", ScriptLogLevel::Warn);
    register_log_fn(engine, "log_error", ScriptLogLevel::Error);

    engine.register_fn("time_dt", |ctx: NativeCallContext| {
        with_tag_ctx(&ctx, |t| Ok(f64::from(t.time.dt)))
    });
    engine.register_fn("time_fixed_dt", |ctx: NativeCallContext| {
        with_tag_ctx(&ctx, |t| Ok(f64::from(t.time.fixed_dt)))
    });
    engine.register_fn("time_elapsed", |ctx: NativeCallContext| {
        with_tag_ctx(&ctx, |t| Ok(f64::from(t.time.elapsed_time)))
    });
    engine.register_fn("frame_count", |ctx: NativeCallContext| {
        with_tag_ctx(&ctx, |t| Ok(t.time.frame_count as i64))
    });
    engine.register_fn("self_entity", |ctx: NativeCallContext| {
        with_tag_ctx(&ctx, |t| Ok(t.self_entity))
    });
}

fn register_log_fn(engine: &mut Engine, fn_name: &str, level: ScriptLogLevel) {
    engine.register_fn(fn_name, move |ctx: NativeCallContext, message: &str| {
        let source_file = ctx
            .call_source()
            .or_else(|| ctx.fn_source())
            .map(ToOwned::to_owned);
        let source_line = ctx
            .call_position()
            .line()
            .and_then(|l| u32::try_from(l).ok());
        push_deferred(
            &ctx,
            RhaiDeferredOp::Log {
                level,
                message: message.to_owned(),
                source_file,
                source_line,
            },
        )
    });
}
