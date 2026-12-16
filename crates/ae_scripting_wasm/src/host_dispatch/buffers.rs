// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Owned VM host runtime buffers and zero-yield write-command validation helpers.

use crate::abi_contract::{read_guest_pod_vec, read_guest_utf8};
use crate::types::{
    BatchTransformEntry, BatchVelocityEntry, FrameContextSlab, FrameSlabAxisConfig,
    WasmSandboxLimits,
};
use ae_ecs::Entity;
use ae_input::InputManager;
use ae_scripting::{
    AnimatorWriteShadow, AudioReadCache, AudioScriptCommand, AudioWriteShadow, ExtensionCommand,
    ExtensionCommandQueue, HostScheduler, HostSignal, Physics2DWriteShadow, ScriptCommand,
    ScriptCustomCall, ScriptDebugShape, ScriptDirectOutput, ScriptHostContext, ScriptHostOutput,
    ScriptLogEntry, ScriptLogLevel, ScriptReadView, ShardSignalOp, ShardTimerOp, SpriteWriteShadow,
    SymbolId, SymbolInterner, WorkerOutputShard, sanitize_audio_pitch, sanitize_audio_volume,
};
use bytemuck::bytes_of;

/// Discriminant for uniform finite `[f32; 3]` deferred entity commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vec3CommandKind {
    /// Overwrites local `Position`.
    SetPosition,
    /// Adds delta to local `Position`.
    Translate,
    /// Overwrites local `Scale`.
    SetScale,
    /// Updates ECS + physics linear velocity.
    SetVelocity,
    /// Applies continuous physics force.
    AddForce,
    /// Applies instantaneous physics impulse.
    ApplyImpulse,
    /// Sets physics angular velocity.
    SetAngularVelocity,
    /// Sweeps a kinematic character controller.
    MoveCharacter,
}

/// Packed linear-memory offsets passed to [`HostStateBuffer::emit_guest_log_at`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestLogRequest {
    /// Severity discriminant (`0=Info, 1=Warn, 2=Error`).
    pub level_raw: i32,
    /// Guest message UTF-8 pointer.
    pub msg_ptr: i32,
    /// Guest message UTF-8 byte length.
    pub msg_len: i32,
    /// Guest optional source file UTF-8 pointer.
    pub file_ptr: i32,
    /// Guest optional source file byte length (`0` if omitted).
    pub file_len: i32,
    /// One-based source line number (`0` if unknown).
    pub line: u32,
}

/// Owned host state swapped into and out of a WASM `Store` in `O(1)` time per call without
/// `RefCell`, global singletons, or heap cloning.
#[derive(Debug, Default)]
pub struct HostStateBuffer {
    /// Host symbol table synchronized around each guest call.
    pub symbols: SymbolInterner,
    /// Host-owned timers and signal subscriptions preserved across reloads.
    pub scheduler: HostScheduler,
    /// Deferred FIFO world/physics/UI/audio commands emitted during execution.
    pub commands: Vec<ScriptCommand>,
    /// Type-bucketed deferred extension commands emitted during execution.
    pub ext_commands: ExtensionCommandQueue,
    /// Intra-callback write-through shadow overlay for synchronous same-frame 2D physics reads.
    pub physics_2d_shadow: Physics2DWriteShadow,
    /// Intra-callback write-through shadow overlay for synchronous same-frame `SpriteRenderer` reads.
    pub sprite_shadow: SpriteWriteShadow,
    /// Intra-callback write-through shadow overlay for synchronous same-frame animator speed/float reads.
    pub animator_shadow: AnimatorWriteShadow,
    /// Intra-callback write-through shadow overlay for synchronous same-frame audio channel state.
    pub audio_shadow: AudioWriteShadow,
    /// Single-frame debug wireframe primitives emitted during execution.
    pub debug_shapes: Vec<ScriptDebugShape>,
    /// Structured logs emitted during execution.
    pub logs: Vec<ScriptLogEntry>,
    /// Deferred cross-script custom function calls emitted during execution.
    pub pending_calls: Vec<ScriptCustomCall>,
    /// Thread-local worker output buffer swapped in when running in Phase 1 parallel mode.
    pub shard: WorkerOutputShard,
    /// `true` while executing against a sharded [`ScriptHostOutput::Sharded`] worker context.
    pub sharded: bool,
    /// Active caller entity packed bits.
    pub self_entity_bits: u64,
    /// Active caller attachment identifier.
    pub self_attachment_id: u64,
}

impl HostStateBuffer {
    /// Swaps host-owned runtime collections into `self` prior to executing a guest callback.
    pub fn swap_from_ctx(&mut self, ctx: &mut ScriptHostContext<'_>) {
        match &mut ctx.output {
            ScriptHostOutput::Direct(out) => {
                self.sharded = false;
                core::mem::swap(&mut self.symbols, out.symbols);
                core::mem::swap(&mut self.scheduler, out.scheduler);
                core::mem::swap(&mut self.commands, out.commands);
                core::mem::swap(&mut self.ext_commands, out.ext_commands);
                core::mem::swap(&mut self.debug_shapes, out.debug_shapes);
                core::mem::swap(&mut self.logs, out.logs);
                core::mem::swap(&mut self.pending_calls, out.pending_calls);
            }
            ScriptHostOutput::Sharded(shard) => {
                self.sharded = true;
                core::mem::swap(&mut self.shard, shard);
            }
        }
        self.self_entity_bits = ctx.read.self_entity_bits;
        self.self_attachment_id = ctx.read.self_attachment_id;
    }

    /// Restores host-owned runtime collections back into `ctx` after guest completion or trap.
    pub fn swap_back_to_ctx(&mut self, ctx: &mut ScriptHostContext<'_>) {
        match &mut ctx.output {
            ScriptHostOutput::Direct(out) => {
                core::mem::swap(&mut self.symbols, out.symbols);
                core::mem::swap(&mut self.scheduler, out.scheduler);
                core::mem::swap(&mut self.commands, out.commands);
                core::mem::swap(&mut self.ext_commands, out.ext_commands);
                core::mem::swap(&mut self.debug_shapes, out.debug_shapes);
                core::mem::swap(&mut self.logs, out.logs);
                core::mem::swap(&mut self.pending_calls, out.pending_calls);
            }
            ScriptHostOutput::Sharded(shard) => {
                core::mem::swap(&mut self.shard, shard);
            }
        }
        self.sharded = false;
        self.self_entity_bits = ctx.read.self_entity_bits;
        self.self_attachment_id = ctx.read.self_attachment_id;
    }

    /// Clears per-frame 2D physics, sprite, animator, and audio write-through shadows after end-of-tick flush & cache sync.
    pub fn clear_frame_shadows(&mut self) {
        self.physics_2d_shadow.clear();
        self.sprite_shadow.clear();
        self.animator_shadow.clear();
        self.audio_shadow.clear();
    }

    pub(super) fn resolve_sym<'a>(
        &'a self,
        global_symbols: Option<&'a SymbolInterner>,
        sym: SymbolId,
    ) -> Option<&'a str> {
        if self.sharded {
            self.shard
                .resolve_local(sym)
                .or_else(|| global_symbols.and_then(|g| g.resolve(sym)))
        } else {
            self.symbols
                .resolve(sym)
                .or_else(|| global_symbols.and_then(|g| g.resolve(sym)))
        }
    }

    pub(super) fn resolve_buffered_sym(&self, sym: SymbolId) -> Option<&str> {
        if self.sharded {
            self.shard.resolve_local(sym)
        } else {
            self.symbols.resolve(sym)
        }
    }

    pub(super) fn intern_str(&mut self, text: &str) -> SymbolId {
        if self.sharded {
            self.shard.intern_local_only(text)
        } else {
            self.symbols.intern(text)
        }
    }

    /// Records a single host-originated log entry cleanly across Direct/Sharded modes.
    pub fn push_log_message(&mut self, level: ScriptLogLevel, message: &str) {
        let entry = ScriptLogEntry {
            level,
            entity_bits: self.self_entity_bits,
            attachment_id: self.self_attachment_id,
            message: message.to_owned(),
            source_file: None,
            source_line: None,
        };
        if self.sharded {
            self.shard.push_log(entry);
        } else {
            self.logs.push(entry);
        }
    }

    pub(super) fn push_cmd(&mut self, cmd: ScriptCommand) {
        if self.sharded {
            self.shard.push_command(cmd);
        } else {
            self.commands.push(cmd);
        }
    }

    pub(super) fn push_ext_cmd<T: ExtensionCommand>(&mut self, cmd: T) {
        if self.sharded {
            self.shard.push_ext_command(Box::new(cmd));
        } else {
            Box::new(cmd).push_resolved(&self.symbols, &mut self.ext_commands);
        }
    }

    fn push_debug_shape(&mut self, shape: ScriptDebugShape) {
        if self.sharded {
            self.shard.push_debug_shape(shape);
        } else {
            self.debug_shapes.push(shape);
        }
    }

    fn push_log(&mut self, entry: ScriptLogEntry) {
        if self.sharded {
            self.shard.push_log(entry);
        } else {
            self.logs.push(entry);
        }
    }

    /// Appends an error log attributed to the currently executing attachment.
    pub fn push_error_log(&mut self, message: impl Into<String>, file: Option<String>) {
        self.push_log(ScriptLogEntry {
            level: ScriptLogLevel::Error,
            entity_bits: self.self_entity_bits,
            attachment_id: self.self_attachment_id,
            message: message.into(),
            source_file: file,
            source_line: None,
        });
    }

    pub(super) fn as_host_context<'a>(
        &'a mut self,
        read: ScriptReadView<'a>,
    ) -> ScriptHostContext<'a> {
        if self.sharded {
            ScriptHostContext::sharded(read, &mut self.shard)
        } else {
            ScriptHostContext::direct(
                read,
                ScriptDirectOutput {
                    symbols: &mut self.symbols,
                    scheduler: &mut self.scheduler,
                    commands: &mut self.commands,
                    ext_commands: &mut self.ext_commands,
                    debug_shapes: &mut self.debug_shapes,
                    logs: &mut self.logs,
                    pending_calls: &mut self.pending_calls,
                },
            )
        }
    }

    /// Queues a validated `[f32; 3]` entity command uniformly across transform and physics intents.
    pub fn queue_vec3_cmd(&mut self, kind: Vec3CommandKind, entity_bits: u64, v: [f32; 3]) {
        if !is_finite3(v) {
            return;
        }
        let Some(entity) = Entity::from_bits(entity_bits) else {
            return;
        };
        let cmd = match kind {
            Vec3CommandKind::SetPosition => ScriptCommand::SetPosition { entity, pos: v },
            Vec3CommandKind::Translate => ScriptCommand::Translate { entity, delta: v },
            Vec3CommandKind::SetScale => ScriptCommand::SetScale { entity, scale: v },
            Vec3CommandKind::SetVelocity => ScriptCommand::SetVelocity { entity, vel: v },
            Vec3CommandKind::AddForce => ScriptCommand::AddForce { entity, force: v },
            Vec3CommandKind::ApplyImpulse => ScriptCommand::ApplyImpulse { entity, impulse: v },
            Vec3CommandKind::SetAngularVelocity => {
                ScriptCommand::SetAngularVelocity { entity, ang_vel: v }
            }
            Vec3CommandKind::MoveCharacter => ScriptCommand::MoveCharacter {
                entity,
                desired_translation: v,
            },
        };
        self.push_cmd(cmd);
    }

    /// Queues overwriting local `Rotation` quaternion `[x, y, z, w]`.
    pub fn queue_rotation_quat(&mut self, entity_bits: u64, quat: [f32; 4]) {
        if !is_finite4(quat) {
            return;
        }
        let Some(entity) = Entity::from_bits(entity_bits) else {
            return;
        };
        self.push_cmd(ScriptCommand::SetRotationQuat {
            entity,
            quat: normalize_quat(quat),
        });
    }

    /// Queues Euler `[pitch, yaw, roll]` (degrees) local rotation.
    pub fn queue_euler_rotation(&mut self, entity_bits: u64, euler_deg: [f32; 3]) {
        if !is_finite3(euler_deg) {
            return;
        }
        let q = glam::Quat::from_euler(
            glam::EulerRot::YXZ,
            euler_deg[1].to_radians(),
            euler_deg[0].to_radians(),
            euler_deg[2].to_radians(),
        )
        .normalize();
        self.queue_rotation_quat(entity_bits, [q.x, q.y, q.z, q.w]);
    }

    /// Queues despawning `entity_bits`.
    pub fn queue_despawn(&mut self, entity_bits: u64) {
        if let Some(entity) = Entity::from_bits(entity_bits) {
            self.push_cmd(ScriptCommand::Despawn { entity });
        }
    }

    /// Queues hierarchy reparenting (`parent_bits == 0` detaches child).
    pub fn queue_reparent(&mut self, child_bits: u64, parent_bits: u64) {
        let Some(child) = Entity::from_bits(child_bits) else {
            return;
        };
        if parent_bits == 0 {
            self.push_cmd(ScriptCommand::Unparent { child });
        } else if let Some(parent) = Entity::from_bits(parent_bits)
            && child != parent
        {
            self.push_cmd(ScriptCommand::SetParent { child, parent });
        }
    }

    /// Queues toggling `Hidden` visibility state.
    pub fn queue_set_visible(&mut self, entity_bits: u64, visible: bool) {
        if let Some(entity) = Entity::from_bits(entity_bits) {
            self.push_cmd(ScriptCommand::SetVisible { entity, visible });
        }
    }

    /// Queues updating point/directional/spot `Light` color & intensity.
    pub fn queue_light_params(&mut self, entity_bits: u64, color: [f32; 3], intensity: f32) {
        if !is_finite3(color) || !intensity.is_finite() {
            return;
        }
        if let Some(entity) = Entity::from_bits(entity_bits) {
            self.push_cmd(ScriptCommand::SetLightParams {
                entity,
                color: [color[0].max(0.0), color[1].max(0.0), color[2].max(0.0)],
                intensity: intensity.max(0.0),
            });
        }
    }

    /// Queues updating `PbrMaterial` scalar factors.
    pub fn queue_pbr_params(
        &mut self,
        entity_bits: u64,
        base_color: [f32; 4],
        metallic: f32,
        roughness: f32,
        emissive: [f32; 3],
        emissive_intensity: f32,
    ) {
        if !is_finite4(base_color)
            || !metallic.is_finite()
            || !roughness.is_finite()
            || !is_finite3(emissive)
            || !emissive_intensity.is_finite()
        {
            return;
        }
        if let Some(entity) = Entity::from_bits(entity_bits) {
            self.push_cmd(ScriptCommand::SetPbrScalarParams {
                entity,
                base_color,
                metallic: metallic.clamp(0.0, 1.0),
                roughness: roughness.clamp(0.04, 1.0),
                emissive_color: emissive,
                emissive_intensity: emissive_intensity.max(0.0),
            });
        }
    }

    /// Queues updating `CameraRig::fov_y`.
    pub fn queue_camera_fov(&mut self, entity_bits: u64, fov_y: f32) {
        if fov_y.is_finite()
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_cmd(ScriptCommand::SetCameraFov {
                entity,
                fov_y: fov_y.clamp(10.0, 160.0),
            });
        }
    }

    /// Queues updating `UiText::text` read from guest memory.
    pub fn queue_guest_ui_text(
        &mut self,
        mem: &[u8],
        entity_bits: u64,
        ptr: i32,
        len: i32,
        max_len: usize,
    ) {
        let Some(entity) = Entity::from_bits(entity_bits) else {
            return;
        };
        if let Ok(text) = read_guest_utf8(mem, ptr, len, max_len) {
            self.push_cmd(ScriptCommand::SetUiText {
                entity,
                text: text.to_owned(),
            });
        }
    }

    /// Queues updating `UiProgressBar::value`.
    pub fn queue_ui_progress(&mut self, entity_bits: u64, value: f32) {
        if value.is_finite()
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_cmd(ScriptCommand::SetUiProgress { entity, value });
        }
    }

    /// Queues playing audio asset `clip_sym`.
    pub fn queue_play_audio(&mut self, clip_sym: u32, volume: f32, pitch: f32) {
        let sym = SymbolId(clip_sym);
        if !sym.is_invalid() && volume.is_finite() && pitch.is_finite() {
            self.push_cmd(ScriptCommand::PlayAudio {
                clip_sym: sym,
                volume: volume.clamp(0.0, 4.0),
                pitch: pitch.clamp(0.1, 4.0),
            });
        }
    }

    /// Queues playing/replacing deterministic audio channel `channel_id` and records shadow state.
    pub fn queue_audio_play_channel(
        &mut self,
        channel_id: u64,
        clip_sym: u32,
        volume: f32,
        pitch: f32,
        looping: bool,
    ) {
        let sym = SymbolId(clip_sym);
        let Some(clean_vol) = sanitize_audio_volume(volume) else {
            return;
        };
        let Some(clean_pitch) = sanitize_audio_pitch(pitch) else {
            return;
        };
        if channel_id != 0 && !sym.is_invalid() {
            let cmd = AudioScriptCommand::PlayChannel {
                channel_id,
                clip_sym: sym,
                volume: clean_vol,
                pitch: clean_pitch,
                looping,
            };
            self.audio_shadow.record_command(&cmd);
            self.push_ext_cmd(cmd);
        }
    }

    /// Queues stopping active playback on `channel_id` and records shadow state.
    pub fn queue_audio_stop_channel(&mut self, channel_id: u64) {
        if channel_id != 0 {
            let cmd = AudioScriptCommand::StopChannel { channel_id };
            self.audio_shadow.record_command(&cmd);
            self.push_ext_cmd(cmd);
        }
    }

    /// Queues updating active volume on `channel_id`.
    pub fn queue_audio_set_channel_volume(&mut self, channel_id: u64, volume: f32) {
        if channel_id != 0
            && let Some(clean_vol) = sanitize_audio_volume(volume)
        {
            self.push_ext_cmd(AudioScriptCommand::SetChannelVolume {
                channel_id,
                volume: clean_vol,
            });
        }
    }

    /// Queues updating active pitch/speed on `channel_id`.
    pub fn queue_audio_set_channel_pitch(&mut self, channel_id: u64, pitch: f32) {
        if channel_id != 0
            && let Some(clean_pitch) = sanitize_audio_pitch(pitch)
        {
            self.push_ext_cmd(AudioScriptCommand::SetChannelPitch {
                channel_id,
                pitch: clean_pitch,
            });
        }
    }

    /// Evaluates whether `channel_id` is currently active honoring intra-tick `audio_shadow`.
    #[must_use]
    pub fn resolve_audio_channel_playing(
        &self,
        read: &ScriptReadView<'_>,
        channel_id: u64,
    ) -> bool {
        let cache = read.extensions.and_then(|e| e.get::<AudioReadCache>());
        let sh = (!self.audio_shadow.is_empty()).then_some(&self.audio_shadow);
        ae_scripting::resolve_audio_channel_playing(channel_id, cache, sh)
    }

    /// Queues a `CustomGameplayEvent` broadcast onto `DynamicEventBus`.
    pub fn queue_named_event(&mut self, event_sym: u32, payload_f32: f32) {
        let sym = SymbolId(event_sym);
        if !sym.is_invalid() && payload_f32.is_finite() {
            self.push_cmd(ScriptCommand::EmitNamedEvent {
                event_sym: sym,
                payload_f32,
            });
        }
    }

    /// Queues cursor lock/unlock update.
    pub fn queue_cursor_locked(&mut self, locked: bool) {
        self.push_cmd(ScriptCommand::SetCursorLocked(locked));
    }

    /// Queues targeted or broadcast script signal (`target_bits == 0` broadcasts).
    pub fn queue_signal(&mut self, target_bits: u64, signal_sym: u32, payload: [f32; 4]) {
        if is_finite4(payload) {
            let signal = HostSignal {
                sender_bits: self.self_entity_bits,
                target_bits: (target_bits != 0).then_some(target_bits),
                signal_sym: SymbolId(signal_sym),
                payload,
            };
            if self.sharded {
                self.shard.push_signal_op(ShardSignalOp::Push(signal));
            } else {
                self.scheduler.push_signal(signal);
            }
        }
    }

    /// Subscribes or unsubscribes current script attachment from broadcast signal.
    pub fn set_signal_subscription(&mut self, signal_sym: u32, subscribed: bool) {
        let sym = SymbolId(signal_sym);
        if self.sharded {
            let op = if subscribed {
                ShardSignalOp::Subscribe {
                    entity_bits: self.self_entity_bits,
                    attachment_id: self.self_attachment_id,
                    signal_sym: sym,
                }
            } else {
                ShardSignalOp::Unsubscribe {
                    entity_bits: self.self_entity_bits,
                    attachment_id: self.self_attachment_id,
                    signal_sym: sym,
                }
            };
            self.shard.push_signal_op(op);
        } else if subscribed {
            self.scheduler
                .subscribe_signal(self.self_entity_bits, self.self_attachment_id, sym);
        } else {
            self.scheduler
                .unsubscribe_signal(self.self_entity_bits, self.self_attachment_id, sym);
        }
    }

    /// Schedules, resets, or cancels a host timer on the current script attachment.
    pub fn schedule_timer(&mut self, timer_sym: u32, delay_sec: f32, repeat: bool) {
        let sym = SymbolId(timer_sym);
        if self.sharded {
            self.shard.push_timer_op(ShardTimerOp::Schedule {
                entity_bits: self.self_entity_bits,
                attachment_id: self.self_attachment_id,
                timer_sym: sym,
                delay_sec,
                repeat,
            });
        } else {
            self.scheduler.schedule_timer(
                self.self_entity_bits,
                self.self_attachment_id,
                sym,
                delay_sec,
                repeat,
            );
        }
    }

    /// Cancels an active timer on the current script attachment.
    pub fn cancel_timer(&mut self, timer_sym: u32) {
        let sym = SymbolId(timer_sym);
        if self.sharded {
            self.shard.push_timer_op(ShardTimerOp::Cancel {
                entity_bits: self.self_entity_bits,
                attachment_id: self.self_attachment_id,
                timer_sym: sym,
            });
        } else {
            self.scheduler
                .cancel_timer(self.self_entity_bits, self.self_attachment_id, sym);
        }
    }

    /// Pushes a single-frame debug wireframe line segment.
    pub fn queue_debug_line(&mut self, start: [f32; 3], end: [f32; 3], color: [f32; 3]) {
        if is_finite3(start) && is_finite3(end) && is_finite3(color) {
            self.push_debug_shape(ScriptDebugShape::Line { start, end, color });
        }
    }

    /// Pushes a single-frame 3-ring debug wireframe sphere.
    pub fn queue_debug_sphere(&mut self, center: [f32; 3], radius: f32, color: [f32; 3]) {
        if is_finite3(center) && radius.is_finite() && radius > 0.0 && is_finite3(color) {
            self.push_debug_shape(ScriptDebugShape::Sphere {
                center,
                radius,
                color,
            });
        }
    }

    /// Interns a guest UTF-8 string into either shard-local or direct host symbols.
    #[must_use]
    pub fn intern_guest_symbol(&mut self, mem: &[u8], ptr: i32, len: i32, max_len: usize) -> u32 {
        match read_guest_utf8(mem, ptr, len, max_len) {
            Ok(text) if self.sharded => self.shard.intern_local_only(text).0,
            Ok(text) => self.symbols.intern(text).0,
            Err(_) => SymbolId::INVALID.0,
        }
    }

    /// Emits a caller-located log entry from guest linear memory.
    pub fn emit_guest_log_at(&mut self, mem: &[u8], req: GuestLogRequest, max_len: usize) {
        let Ok(msg) = read_guest_utf8(mem, req.msg_ptr, req.msg_len, max_len) else {
            return;
        };
        let source_file = if req.file_len > 0 {
            read_guest_utf8(mem, req.file_ptr, req.file_len, max_len)
                .ok()
                .map(str::to_owned)
        } else {
            None
        };
        let level = match req.level_raw {
            1 => ScriptLogLevel::Warn,
            2 => ScriptLogLevel::Error,
            _ => ScriptLogLevel::Info,
        };
        self.push_log(ScriptLogEntry {
            level,
            entity_bits: self.self_entity_bits,
            attachment_id: self.self_attachment_id,
            message: msg.to_owned(),
            source_file,
            source_line: (req.line > 0).then_some(req.line),
        });
    }

    /// Applies `ae_batch_set_transforms(in_ptr, count)` cleanly against `mem`.
    #[must_use]
    pub fn apply_batch_set_transforms(
        &mut self,
        mem: &[u8],
        in_ptr: i32,
        count: i32,
        limits: &WasmSandboxLimits,
    ) -> i32 {
        let Ok(entries) =
            read_guest_pod_vec::<BatchTransformEntry>(mem, in_ptr, count, limits.max_batch_items)
        else {
            return -1;
        };
        let mut queued = 0i32;
        for entry in entries {
            let Some(entity) = Entity::from_bits(entry.entity_bits) else {
                continue;
            };
            if !is_finite3(entry.position)
                || !is_finite4(entry.rotation_quat)
                || !is_finite3(entry.scale)
            {
                continue;
            }
            self.push_cmd(ScriptCommand::SetPosition {
                entity,
                pos: entry.position,
            });
            self.push_cmd(ScriptCommand::SetRotationQuat {
                entity,
                quat: normalize_quat(entry.rotation_quat),
            });
            self.push_cmd(ScriptCommand::SetScale {
                entity,
                scale: entry.scale,
            });
            queued = queued.saturating_add(1);
        }
        queued
    }

    /// Applies `ae_batch_set_velocities(in_ptr, count)` cleanly against `mem`.
    #[must_use]
    pub fn apply_batch_set_velocities(
        &mut self,
        mem: &[u8],
        in_ptr: i32,
        count: i32,
        limits: &WasmSandboxLimits,
    ) -> i32 {
        let Ok(entries) =
            read_guest_pod_vec::<BatchVelocityEntry>(mem, in_ptr, count, limits.max_batch_items)
        else {
            return -1;
        };
        let mut queued = 0i32;
        for entry in entries {
            let Some(entity) = Entity::from_bits(entry.entity_bits) else {
                continue;
            };
            if !is_finite3(entry.velocity) {
                continue;
            }
            self.push_cmd(ScriptCommand::SetVelocity {
                entity,
                vel: entry.velocity,
            });
            queued = queued.saturating_add(1);
        }
        queued
    }
}

/// Builds a compact [`FrameContextSlab`] snapshot for direct linear-memory injection before a call.
#[must_use]
pub fn populate_frame_slab(
    read: &ScriptReadView<'_>,
    axes: &FrameSlabAxisConfig,
) -> FrameContextSlab {
    let (move_xy, look_xy, mouse_delta_xy) = match read.input {
        Some(input) => {
            let mx = input.get_axis(axes.move_x_axis);
            let my = input.get_axis(axes.move_y_axis);
            let lx = input.get_axis(axes.look_x_axis);
            let ly = input.get_axis(axes.look_y_axis);
            let (dx, dy) = InputManager::mouse_delta(input);
            ([mx, my], [lx, ly], [dx, dy])
        }
        None => ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0]),
    };

    FrameContextSlab {
        dt: read.delta_time,
        fixed_dt: read.fixed_delta_time,
        elapsed_time: read.total_time,
        _pad0: 0,
        frame_count: read.frame_count,
        move_xy,
        look_xy,
        mouse_delta_xy,
    }
}

/// Returns raw byte view of [`FrameContextSlab`] for single-copy guest injection.
#[must_use]
pub fn frame_slab_bytes(slab: &FrameContextSlab) -> &[u8] {
    bytes_of(slab)
}

const fn is_finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

const fn is_finite4(v: [f32; 4]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite() && v[3].is_finite()
}

fn normalize_quat(q: [f32; 4]) -> [f32; 4] {
    let raw = glam::Quat::from_xyzw(q[0], q[1], q[2], q[3]);
    let norm = if raw.length_squared() > 1e-12 {
        raw.normalize()
    } else {
        glam::Quat::IDENTITY
    };
    [norm.x, norm.y, norm.z, norm.w]
}
