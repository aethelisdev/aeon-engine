// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Typed deferred command operations, synchronous host query envelopes, and causal FIFO
//! sink flushing directly onto [`ae_scripting::ScriptHostContext`].

use super::animator::RhaiAnimatorQuery;
use super::physics_2d::RhaiPhysics2DQuery;
use super::sprite::RhaiSpriteQuery;
use crate::timers::{RhaiTimerAction, RhaiTimerRegistry};
use crate::types::{BatchTransform, RhaiRaycastHit, RhaiRaycastHit2D};
use ae_input::{KeyCode, MouseButton};
use ae_plugin_api::{ScriptPropertyValue, SpriteDrawMode};
use ae_scripting::{
    AnimatorWriteShadow, AudioScriptCommand, AudioWriteShadow, Physics2DScriptCommand,
    Physics2DWriteShadow, ScriptHostContext, ScriptLogLevel, SpriteScriptCommand,
    SpriteWriteShadow, SymbolId, animator_name_hash, sanitize_audio_pitch, sanitize_audio_volume,
};

/// Selector for [`RhaiHostQuery::ActionState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionQueryMode {
    /// Held continuously this frame.
    Pressed,
    /// Transitioned to pressed this frame.
    JustPressed,
    /// Transitioned to released this frame.
    JustReleased,
}

/// Deferred write/log/messaging operations accumulated safely inside a callback and drained in
/// strict FIFO order into [`ScriptHostContext`] (reusing engine validation and sharding).
#[derive(Debug, Clone)]
pub enum RhaiDeferredOp {
    /// Overwrites local `Position`.
    SetPosition { entity_bits: u64, pos: [f32; 3] },
    /// Adds delta to local `Position`.
    Translate { entity_bits: u64, delta: [f32; 3] },
    /// Overwrites normalized `Rotation` quaternion `[x, y, z, w]`.
    SetRotationQuat { entity_bits: u64, quat: [f32; 4] },
    /// Overwrites `Rotation` from `[pitch_deg, yaw_deg, roll_deg]`.
    SetRotationEulerDeg {
        entity_bits: u64,
        euler_deg: [f32; 3],
    },
    /// Overwrites local `Scale`.
    SetScale { entity_bits: u64, scale: [f32; 3] },
    /// Parents `child_bits` under `parent_bits`.
    SetParent { child_bits: u64, parent_bits: u64 },
    /// Detaches `child_bits` to root hierarchy.
    Unparent { child_bits: u64 },
    /// Despawns `entity_bits` at phase end.
    Despawn { entity_bits: u64 },
    /// Toggles `Hidden` visibility component.
    SetVisible { entity_bits: u64, visible: bool },
    /// Updates ECS + physics linear velocity.
    SetLinearVelocity { entity_bits: u64, vel: [f32; 3] },
    /// Applies continuous physics force.
    AddForce { entity_bits: u64, force: [f32; 3] },
    /// Applies instantaneous physics impulse.
    ApplyImpulse { entity_bits: u64, impulse: [f32; 3] },
    /// Sets physics angular velocity.
    SetAngularVelocity { entity_bits: u64, ang_vel: [f32; 3] },
    /// Moves a kinematic character controller by desired translation.
    MoveCharacter { entity_bits: u64, desired: [f32; 3] },
    /// Updates light color and HDR intensity.
    SetLightParams {
        entity_bits: u64,
        color: [f32; 3],
        intensity: f32,
    },
    /// Updates PBR scalar material factors.
    SetPbrParams {
        entity_bits: u64,
        base_color: [f32; 4],
        metallic: f32,
        roughness: f32,
        emissive: [f32; 3],
        emissive_intensity: f32,
    },
    /// Updates camera vertical FOV in degrees.
    SetCameraFov { entity_bits: u64, fov_y: f32 },
    /// Updates in-game HUD `UiText::text`.
    SetUiText { entity_bits: u64, text: String },
    /// Updates in-game HUD `UiProgressBar::value`.
    SetUiProgress { entity_bits: u64, value: f32 },
    /// Plays one-shot audio clip by virtual asset path.
    PlayAudio {
        clip_path: String,
        volume: f32,
        pitch: f32,
    },
    /// Starts or replaces playback on hashed channel `channel_id`.
    PlayAudioChannel {
        channel_id: u64,
        clip_path: String,
        volume: f32,
        pitch: f32,
        looping: bool,
    },
    /// Stops active playback on hashed channel `channel_id`.
    StopAudioChannel { channel_id: u64 },
    /// Updates active gain on hashed channel `channel_id`.
    SetAudioChannelVolume { channel_id: u64, volume: f32 },
    /// Updates active speed/pitch on hashed channel `channel_id`.
    SetAudioChannelPitch { channel_id: u64, pitch: f32 },
    /// Broadcasts a named `CustomGameplayEvent`.
    EmitNamedEvent {
        event_name: String,
        payload_f32: f32,
    },
    /// Locks or unlocks window cursor confinement.
    SetCursorLocked(bool),
    /// Sends a targeted or broadcast (`target_bits == 0`) gameplay signal.
    SendSignal {
        target_bits: u64,
        signal_name: String,
        payload: [f32; 4],
    },
    /// Subscribes current attachment to broadcast `signal_name`.
    SubscribeSignal(String),
    /// Unsubscribes current attachment from `signal_name`.
    UnsubscribeSignal(String),
    /// Schedules/resets a named host timer (`HostScheduler`).
    ScheduleTimer {
        timer_name: String,
        delay_sec: f32,
        repeat: bool,
    },
    /// Cancels a named host timer.
    CancelTimer(String),
    /// Emits a single-frame wireframe line segment.
    DebugLine {
        start: [f32; 3],
        end: [f32; 3],
        color: [f32; 3],
    },
    /// Emits a single-frame 3-ring wireframe sphere.
    DebugSphere {
        center: [f32; 3],
        radius: f32,
        color: [f32; 3],
    },
    /// Emits a structured caller-tracked log entry.
    Log {
        level: ScriptLogLevel,
        message: String,
        source_file: Option<String>,
        source_line: Option<u32>,
    },
    /// Bulk transform updates (`batch_set_transforms`).
    BatchSetTransforms(Vec<BatchTransform>),
    /// Sets boolean animator parameter.
    AnimSetBool {
        entity_bits: u64,
        param: String,
        value: bool,
    },
    /// Sets integer animator parameter.
    AnimSetInt {
        entity_bits: u64,
        param: String,
        value: i32,
    },
    /// Sets damped float animator parameter.
    AnimSetFloat {
        entity_bits: u64,
        param: String,
        value: f32,
    },
    /// Arms trigger animator parameter.
    AnimSetTrigger { entity_bits: u64, param: String },
    /// Disarms trigger animator parameter.
    AnimResetTrigger { entity_bits: u64, param: String },
    /// Sets animator global playback speed multiplier.
    AnimSetSpeed { entity_bits: u64, speed: f32 },
    /// Immediately plays a named state on `layer_id` from `normalized_time`.
    AnimPlay {
        entity_bits: u64,
        layer_id: u32,
        state_name: String,
        normalized_time: f32,
    },
    /// Crossfades `layer_id` smoothly toward `state_name` over `duration_secs`.
    AnimCrossfade {
        entity_bits: u64,
        layer_id: u32,
        state_name: String,
        duration_secs: f32,
    },
    /// Plays or queues montage playback.
    MontagePlay {
        entity_bits: u64,
        montage: String,
        section: Option<String>,
        play_rate: f32,
    },
    /// Jumps an active montage directly to `section`.
    MontageJumpToSection {
        entity_bits: u64,
        montage: String,
        section: String,
    },
    /// Redirects next section following `from_section`.
    MontageSetNextSection {
        entity_bits: u64,
        montage: String,
        from_section: String,
        next_section: Option<String>,
    },
    /// Stops an active montage cleanly.
    MontageStop {
        entity_bits: u64,
        montage: String,
        blend_out: Option<f32>,
    },
    /// Updates a world-space `MotionWarping` target.
    AnimSetWarpTarget {
        entity_bits: u64,
        target: String,
        position: [f32; 3],
        rotation: Option<[f32; 4]>,
    },
    /// Clears a named `MotionWarping` target.
    AnimClearWarpTarget { entity_bits: u64, target: String },
    /// Deferred 2D physics command routed into [`ae_scripting::ExtensionCommandQueue`].
    Physics2D(Physics2DScriptCommand),
    /// Deferred `SpriteRenderer` command routed into [`ae_scripting::ExtensionCommandQueue`].
    Sprite(SpriteScriptCommand),
}

/// Synchronous read query, reserved entity spawn, or cross-script call issued to host context.
#[derive(Debug, Clone)]
pub enum RhaiHostQuery {
    IsAlive(u64),
    GetPosition(u64),
    GetWorldPosition(u64),
    GetRotationQuat(u64),
    GetRotationEuler(u64),
    GetForward(u64),
    GetRight(u64),
    GetUp(u64),
    GetScale(u64),
    GetParent(u64),
    GetChildren(u64),
    GetLinearVelocity(u64),
    GetLightParams(u64),
    GetCameraFov(u64),
    LookAt {
        entity_bits: u64,
        target: [f32; 3],
        up_hint: [f32; 3],
    },
    PhysicsRaycast {
        origin: [f32; 3],
        direction: [f32; 3],
        max_distance: f32,
        exclude_bits: Option<u64>,
        exclude_sensors: bool,
    },
    OverlapSphere {
        center: [f32; 3],
        radius: f32,
        exclude_sensors: bool,
    },
    FindPlayer,
    FindByGuid(u128),
    FindByTag(String),
    GetScriptProperty {
        entity_bits: u64,
        prop_name: String,
    },
    ActionState {
        action: String,
        mode: ActionQueryMode,
    },
    GetAxis(String),
    KeyState {
        key: KeyCode,
        just_pressed: bool,
    },
    MouseButtonPressed(MouseButton),
    MouseDelta,
    SpawnEmpty,
    SpawnPrefab {
        path: String,
        position: [f32; 3],
        rotation_quat: Option<[f32; 4]>,
    },
    BatchGetTransforms(Vec<u64>),
    CallScript {
        target_bits: u64,
        script_path: String,
        fn_name: String,
        payload: Vec<u8>,
    },
    AnimGetBool {
        entity_bits: u64,
        param: String,
    },
    AnimGetInt {
        entity_bits: u64,
        param: String,
    },
    AnimGetFloat {
        entity_bits: u64,
        param: String,
    },
    AnimGetCurve {
        entity_bits: u64,
        curve: String,
    },
    AnimIsInState {
        entity_bits: u64,
        layer_id: u32,
        state_name: String,
    },
    /// Queries whether hashed runtime audio channel `u64` is playing.
    IsAudioChannelPlaying(u64),
    Animator(RhaiAnimatorQuery),
    Physics2D(RhaiPhysics2DQuery),
    Sprite(RhaiSpriteQuery),
}

/// Typed host response returned synchronously over the scoped query channel.
#[derive(Debug, Clone)]
pub enum RhaiHostQueryResult {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f32),
    Float64(f64),
    Text(String),
    OptFloat(Option<f32>),
    Vec2([f32; 2]),
    OptVec2(Option<[f32; 2]>),
    OptVec3(Option<[f32; 3]>),
    OptVec4(Option<[f32; 4]>),
    OptLight(Option<([f32; 3], f32)>),
    EntityBits(u64),
    EntityList(Vec<u64>),
    OverlapResult {
        hits: Vec<u64>,
        total_count: u32,
        truncated: bool,
    },
    OptBool(Option<bool>),
    OptInt(Option<i32>),
    OptSpriteDrawMode(Option<SpriteDrawMode>),
    Raycast(RhaiRaycastHit),
    Raycast2D(RhaiRaycastHit2D),
    Property(Option<ScriptPropertyValue>),
    BatchTransforms(Vec<BatchTransform>),
}

/// Reusable per-instance deferred command collector preserving heap allocation across frames.
#[derive(Debug, Default)]
pub struct RhaiCommandSink {
    ops: Vec<RhaiDeferredOp>,
    timer_actions: Vec<RhaiTimerAction>,
    physics_2d_shadow: Physics2DWriteShadow,
    sprite_shadow: SpriteWriteShadow,
    animator_shadow: AnimatorWriteShadow,
    audio_shadow: AudioWriteShadow,
    overlap_last_total_count: u32,
    overlap_last_truncated: bool,
}

impl RhaiCommandSink {
    /// Buffers one deferred operation for causal flushing onto [`ScriptHostContext`].
    pub fn push(&mut self, op: RhaiDeferredOp) {
        match op {
            RhaiDeferredOp::Physics2D(ref cmd) => self.physics_2d_shadow.record_command(cmd),
            RhaiDeferredOp::Sprite(ref cmd) => self.sprite_shadow.record_command(cmd),
            RhaiDeferredOp::AnimSetFloat {
                entity_bits,
                ref param,
                value,
            } => self
                .animator_shadow
                .record_float(entity_bits, animator_name_hash(param), value),
            RhaiDeferredOp::AnimSetSpeed { entity_bits, speed } => {
                self.animator_shadow.record_speed(entity_bits, speed);
            }
            RhaiDeferredOp::PlayAudioChannel {
                channel_id,
                ref clip_path,
                volume,
                pitch,
                looping,
            } if channel_id != 0
                && !clip_path.trim().is_empty()
                && sanitize_audio_volume(volume).is_some()
                && sanitize_audio_pitch(pitch).is_some() =>
            {
                self.audio_shadow
                    .record_command(&AudioScriptCommand::PlayChannel {
                        channel_id,
                        clip_sym: SymbolId::INVALID,
                        volume,
                        pitch,
                        looping,
                    });
            }
            RhaiDeferredOp::StopAudioChannel { channel_id } if channel_id != 0 => {
                self.audio_shadow
                    .record_command(&AudioScriptCommand::StopChannel { channel_id });
            }
            _ => {}
        }
        self.ops.push(op);
    }

    /// Resets per-lane overlap truncation telemetry before validating inputs on each `overlap_*_2d`.
    pub fn reset_overlap_telemetry(&mut self) {
        self.overlap_last_total_count = 0;
        self.overlap_last_truncated = false;
    }

    /// Records total matches and truncation flag produced by the latest overlap query in this lane.
    pub fn set_overlap_telemetry(&mut self, total_count: u32, truncated: bool) {
        self.overlap_last_total_count = total_count;
        self.overlap_last_truncated = truncated;
    }

    /// Returns `(last_total_count, last_truncated)` recorded in this instance lane.
    #[must_use]
    pub const fn overlap_telemetry(&self) -> (u32, bool) {
        (self.overlap_last_total_count, self.overlap_last_truncated)
    }

    /// Returns mutable access to the per-lane 2D physics write-through shadow.
    pub fn physics_2d_shadow_mut(&mut self) -> &mut Physics2DWriteShadow {
        &mut self.physics_2d_shadow
    }

    /// Returns a clone of accumulated intra-tick 2D physics write-through overrides.
    #[must_use]
    pub fn clone_physics_2d_shadow(&self) -> Physics2DWriteShadow {
        self.physics_2d_shadow.clone()
    }

    /// Clears the per-tick 2D physics write-through shadow after tick flush or mode reset.
    pub fn clear_physics_2d_shadow(&mut self) {
        self.physics_2d_shadow.clear();
    }

    /// Returns mutable access to the per-lane sprite write-through shadow.
    pub fn sprite_shadow_mut(&mut self) -> &mut SpriteWriteShadow {
        &mut self.sprite_shadow
    }

    /// Clears the per-tick sprite write-through shadow after tick flush or mode reset.
    pub fn clear_sprite_shadow(&mut self) {
        self.sprite_shadow.clear();
    }

    /// Returns read-only access to per-lane audio channel write-through shadow.
    #[must_use]
    pub fn audio_shadow(&self) -> &AudioWriteShadow {
        &self.audio_shadow
    }

    /// Clears the per-tick audio channel write-through shadow after tick flush or mode reset.
    pub fn clear_audio_shadow(&mut self) {
        self.audio_shadow.clear();
    }

    /// Returns read access to the per-lane animator write-through shadow.
    #[must_use]
    pub const fn animator_shadow(&self) -> &AnimatorWriteShadow {
        &self.animator_shadow
    }

    /// Clears the per-tick animator write-through shadow after tick flush or mode reset.
    pub fn clear_animator_shadow(&mut self) {
        self.animator_shadow.clear();
    }

    /// Buffers a closure/named-function timer registration or cancellation for [`RhaiTimerRegistry`].
    pub fn push_timer_action(&mut self, action: RhaiTimerAction) {
        self.timer_actions.push(action);
    }

    /// Applies queued timer registry updates directly onto `registry` while retaining heap capacity.
    pub fn apply_timer_actions_into(&mut self, registry: &mut RhaiTimerRegistry) {
        if !self.timer_actions.is_empty() {
            registry.apply_actions(self.timer_actions.drain(..));
        }
    }

    /// Clears all buffered commands without touching host context (e.g. cleanup safeguard).
    pub fn clear(&mut self) {
        self.ops.clear();
        self.timer_actions.clear();
    }

    /// Drains all buffered operations in strict FIFO order into `ctx`, reusing all shared
    /// [`ScriptHostContext`] bounds checks, quaternion normalization, and `Direct`/`Sharded` paths.
    pub fn flush_into(&mut self, ctx: &mut ScriptHostContext<'_>) {
        for op in self.ops.drain(..) {
            apply_deferred_op(op, ctx);
        }
    }
}

fn apply_deferred_op(op: RhaiDeferredOp, ctx: &mut ScriptHostContext<'_>) {
    match op {
        RhaiDeferredOp::SetPosition { entity_bits, pos } => ctx.set_position(entity_bits, pos),
        RhaiDeferredOp::Translate { entity_bits, delta } => ctx.translate(entity_bits, delta),
        RhaiDeferredOp::SetRotationQuat { entity_bits, quat } => {
            ctx.set_rotation_quat(entity_bits, quat);
        }
        RhaiDeferredOp::SetRotationEulerDeg {
            entity_bits,
            euler_deg,
        } => ctx.set_rotation_euler_deg(entity_bits, euler_deg),
        RhaiDeferredOp::SetScale { entity_bits, scale } => ctx.set_scale(entity_bits, scale),
        RhaiDeferredOp::SetParent {
            child_bits,
            parent_bits,
        } => ctx.set_parent(child_bits, parent_bits),
        RhaiDeferredOp::Unparent { child_bits } => ctx.unparent(child_bits),
        RhaiDeferredOp::Despawn { entity_bits } => ctx.despawn(entity_bits),
        RhaiDeferredOp::SetVisible {
            entity_bits,
            visible,
        } => ctx.set_visible(entity_bits, visible),
        RhaiDeferredOp::SetLinearVelocity { entity_bits, vel } => {
            ctx.set_velocity(entity_bits, vel);
        }
        RhaiDeferredOp::AddForce { entity_bits, force } => ctx.add_force(entity_bits, force),
        RhaiDeferredOp::ApplyImpulse {
            entity_bits,
            impulse,
        } => ctx.apply_impulse(entity_bits, impulse),
        RhaiDeferredOp::SetAngularVelocity {
            entity_bits,
            ang_vel,
        } => ctx.set_angular_velocity(entity_bits, ang_vel),
        RhaiDeferredOp::MoveCharacter {
            entity_bits,
            desired,
        } => ctx.move_character(entity_bits, desired),
        RhaiDeferredOp::SetLightParams {
            entity_bits,
            color,
            intensity,
        } => ctx.set_light_params(entity_bits, color, intensity),
        RhaiDeferredOp::SetPbrParams {
            entity_bits,
            base_color,
            metallic,
            roughness,
            emissive,
            emissive_intensity,
        } => ctx.set_pbr_params(
            entity_bits,
            base_color,
            metallic,
            roughness,
            emissive,
            emissive_intensity,
        ),
        RhaiDeferredOp::SetCameraFov { entity_bits, fov_y } => {
            ctx.set_camera_fov(entity_bits, fov_y);
        }
        RhaiDeferredOp::SetUiText { entity_bits, text } => ctx.set_ui_text(entity_bits, text),
        RhaiDeferredOp::SetUiProgress { entity_bits, value } => {
            ctx.set_ui_progress(entity_bits, value);
        }
        RhaiDeferredOp::PlayAudio {
            clip_path,
            volume,
            pitch,
        } => {
            let sym = ctx.intern(&clip_path);
            ctx.play_audio(sym, volume, pitch);
        }
        RhaiDeferredOp::PlayAudioChannel {
            channel_id,
            clip_path,
            volume,
            pitch,
            looping,
        } => {
            if !clip_path.trim().is_empty() && channel_id != 0 {
                let sym = ctx.intern(&clip_path);
                ctx.audio_play_channel(channel_id, sym, volume, pitch, looping);
            }
        }
        RhaiDeferredOp::StopAudioChannel { channel_id } => {
            ctx.audio_stop_channel(channel_id);
        }
        RhaiDeferredOp::SetAudioChannelVolume { channel_id, volume } => {
            ctx.audio_set_channel_volume(channel_id, volume);
        }
        RhaiDeferredOp::SetAudioChannelPitch { channel_id, pitch } => {
            ctx.audio_set_channel_pitch(channel_id, pitch);
        }
        RhaiDeferredOp::EmitNamedEvent {
            event_name,
            payload_f32,
        } => {
            let sym = ctx.intern(&event_name);
            ctx.emit_named_event(sym, payload_f32);
        }
        RhaiDeferredOp::SetCursorLocked(locked) => ctx.set_cursor_locked(locked),
        RhaiDeferredOp::SendSignal {
            target_bits,
            signal_name,
            payload,
        } => {
            let sym = ctx.intern(&signal_name);
            if target_bits == 0 {
                ctx.broadcast_signal(sym, payload);
            } else {
                ctx.send_signal(target_bits, sym, payload);
            }
        }
        RhaiDeferredOp::SubscribeSignal(signal_name) => {
            let sym = ctx.intern(&signal_name);
            ctx.subscribe_signal(sym);
        }
        RhaiDeferredOp::UnsubscribeSignal(signal_name) => {
            let sym = ctx.intern(&signal_name);
            ctx.unsubscribe_signal(sym);
        }
        RhaiDeferredOp::ScheduleTimer {
            timer_name,
            delay_sec,
            repeat,
        } => {
            let sym = ctx.intern(&timer_name);
            ctx.schedule_timer(sym, delay_sec, repeat);
        }
        RhaiDeferredOp::CancelTimer(timer_name) => {
            let sym = ctx.intern(&timer_name);
            ctx.cancel_timer(sym);
        }
        RhaiDeferredOp::DebugLine { start, end, color } => ctx.debug_draw_line(start, end, color),
        RhaiDeferredOp::DebugSphere {
            center,
            radius,
            color,
        } => ctx.debug_draw_sphere(center, radius, color),
        RhaiDeferredOp::Log {
            level,
            message,
            source_file,
            source_line,
        } => ctx.log_at(level, message, source_file, source_line),
        RhaiDeferredOp::BatchSetTransforms(batch) => {
            for item in batch {
                if item.entity.is_valid() {
                    ctx.set_position(item.entity.bits, item.position.to_array());
                    ctx.set_rotation_quat(item.entity.bits, item.rotation_quat);
                    ctx.set_scale(item.entity.bits, item.scale.to_array());
                }
            }
        }
        RhaiDeferredOp::AnimSetBool {
            entity_bits,
            param,
            value,
        } => {
            let sym = ctx.intern(&param);
            ctx.anim_set_bool(entity_bits, sym, value);
        }
        RhaiDeferredOp::AnimSetInt {
            entity_bits,
            param,
            value,
        } => {
            let sym = ctx.intern(&param);
            ctx.anim_set_int(entity_bits, sym, value);
        }
        RhaiDeferredOp::AnimSetFloat {
            entity_bits,
            param,
            value,
        } => {
            let sym = ctx.intern(&param);
            ctx.anim_set_float(entity_bits, sym, value);
        }
        RhaiDeferredOp::AnimSetTrigger { entity_bits, param } => {
            let sym = ctx.intern(&param);
            ctx.anim_set_trigger(entity_bits, sym);
        }
        RhaiDeferredOp::AnimResetTrigger { entity_bits, param } => {
            let sym = ctx.intern(&param);
            ctx.anim_reset_trigger(entity_bits, sym);
        }
        RhaiDeferredOp::AnimSetSpeed { entity_bits, speed } => {
            ctx.anim_set_speed(entity_bits, speed, None);
        }
        RhaiDeferredOp::AnimPlay {
            entity_bits,
            layer_id,
            state_name,
            normalized_time,
        } => {
            if !state_name.is_empty() {
                let sym = ctx.intern(&state_name);
                let hash = animator_name_hash(&state_name);
                ctx.anim_play(entity_bits, layer_id, sym, hash, normalized_time);
            } else {
                ctx.anim_play(entity_bits, layer_id, SymbolId::INVALID, 0, normalized_time);
            }
        }
        RhaiDeferredOp::AnimCrossfade {
            entity_bits,
            layer_id,
            state_name,
            duration_secs,
        } => {
            if !state_name.is_empty() {
                let sym = ctx.intern(&state_name);
                let hash = animator_name_hash(&state_name);
                ctx.anim_crossfade(entity_bits, layer_id, sym, hash, duration_secs);
            } else {
                ctx.anim_crossfade(entity_bits, layer_id, SymbolId::INVALID, 0, duration_secs);
            }
        }
        RhaiDeferredOp::MontagePlay {
            entity_bits,
            montage,
            section,
            play_rate,
        } => {
            let m_sym = ctx.intern(&montage);
            let s_sym = section
                .as_deref()
                .map_or(ae_scripting::SymbolId::INVALID, |s| ctx.intern(s));
            ctx.montage_play(entity_bits, m_sym, s_sym, play_rate);
        }
        RhaiDeferredOp::MontageJumpToSection {
            entity_bits,
            montage,
            section,
        } => {
            let m_sym = ctx.intern(&montage);
            let s_sym = ctx.intern(&section);
            ctx.montage_jump_to_section(entity_bits, m_sym, s_sym);
        }
        RhaiDeferredOp::MontageSetNextSection {
            entity_bits,
            montage,
            from_section,
            next_section,
        } => {
            let m_sym = ctx.intern(&montage);
            let f_sym = ctx.intern(&from_section);
            let n_sym = next_section
                .as_deref()
                .map_or(ae_scripting::SymbolId::INVALID, |s| ctx.intern(s));
            ctx.montage_set_next_section(entity_bits, m_sym, f_sym, n_sym);
        }
        RhaiDeferredOp::MontageStop {
            entity_bits,
            montage,
            blend_out,
        } => {
            let m_sym = ctx.intern(&montage);
            ctx.montage_stop(entity_bits, m_sym, blend_out);
        }
        RhaiDeferredOp::AnimSetWarpTarget {
            entity_bits,
            target,
            position,
            rotation,
        } => {
            let t_sym = ctx.intern(&target);
            ctx.anim_set_warp_target(entity_bits, t_sym, position, rotation);
        }
        RhaiDeferredOp::AnimClearWarpTarget {
            entity_bits,
            target,
        } => {
            let t_sym = ctx.intern(&target);
            ctx.anim_clear_warp_target(entity_bits, t_sym);
        }
        RhaiDeferredOp::Physics2D(cmd) => ctx.push_extension_command(cmd),
        RhaiDeferredOp::Sprite(cmd) => ctx.push_extension_command(cmd),
    }
}
