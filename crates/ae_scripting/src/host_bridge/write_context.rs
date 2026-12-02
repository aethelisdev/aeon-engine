// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Mutable script host context: interning, reserved spawns, deferred ECS/physics/UI mutations,
//! host-owned timers/signals, single-frame debug primitives, and caller-tracked logging.

use super::commands::{ScriptCommand, ScriptReadView};
use crate::scheduler::{HostScheduler, HostSignal};
use crate::symbols::{SymbolId, SymbolInterner};
use crate::types::{
    MAX_CUSTOM_CALL_PAYLOAD_BYTES, ScriptCustomCall, ScriptDebugShape, ScriptLogEntry,
    ScriptLogLevel,
};
use ae_ecs::Entity;

/// Mutable scripting host context bridging backend VMs to all engine subsystems cleanly.
pub struct ScriptHostContext<'a> {
    /// Immutable engine state snapshot view.
    pub read: ScriptReadView<'a>,
    /// Host symbol interner eliminating per-frame string allocations.
    pub symbols: &'a mut SymbolInterner,
    /// Host-owned continuous timer and signal scheduler.
    pub scheduler: &'a mut HostScheduler,
    /// FIFO deferred command buffer flushed at phase end.
    pub commands: &'a mut Vec<ScriptCommand>,
    /// Single-frame 3D wireframe debug primitive buffer.
    pub debug_shapes: &'a mut Vec<ScriptDebugShape>,
    /// Structured caller-tracked logs forwarded to Editor Console / runtime logger.
    pub logs: &'a mut Vec<ScriptLogEntry>,
    /// Deferred cross-script custom function invocations drained safely between phases.
    pub pending_calls: &'a mut Vec<ScriptCustomCall>,
}

pub(super) fn entity_from_bits(bits: u64) -> Option<Entity> {
    Entity::from_bits(bits)
}

pub(super) const fn is_finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

pub(super) const fn is_finite4(v: [f32; 4]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite() && v[3].is_finite()
}

pub(super) fn normalize_finite_quat(quat: [f32; 4]) -> Option<[f32; 4]> {
    if !is_finite4(quat) {
        return None;
    }
    let raw = glam::Quat::from_xyzw(quat[0], quat[1], quat[2], quat[3]);
    let normalized = if raw.length_squared() > 1e-12 {
        raw.normalize()
    } else {
        glam::Quat::IDENTITY
    };
    Some([normalized.x, normalized.y, normalized.z, normalized.w])
}

impl<'a> ScriptHostContext<'a> {
    /// Interns `text` into a reusable integer [`SymbolId`].
    #[inline]
    pub fn intern(&mut self, text: &str) -> SymbolId {
        self.symbols.intern(text)
    }

    /// Reserves a real generational `Entity` immediately and enqueues empty initialization,
    /// allowing subsequent commands in the exact same frame to configure or message it.
    pub fn spawn_empty(&mut self) -> u64 {
        let entity = self.read.world.reserve_entity_deferred();
        self.commands.push(ScriptCommand::SpawnEmpty { entity });
        entity.to_bits().get()
    }

    /// Reserves a real root `Entity` immediately and enqueues `.aeprefab` instantiation at `position`.
    ///
    /// Returns `0` safely if `path_sym` is invalid or `position` contains non-finite coordinates.
    pub fn spawn_prefab(&mut self, path_sym: SymbolId, position: [f32; 3]) -> u64 {
        self.spawn_prefab_internal(path_sym, position, None)
    }

    /// Reserves a real root `Entity` immediately and enqueues `.aeprefab` instantiation at
    /// `position` with initial world quaternion `rotation_quat` (`[x, y, z, w]`).
    ///
    /// Returns `0` safely if `path_sym` is invalid or any transform component is non-finite.
    pub fn spawn_prefab_with_rotation(
        &mut self,
        path_sym: SymbolId,
        position: [f32; 3],
        rotation_quat: [f32; 4],
    ) -> u64 {
        let Some(normalized) = normalize_finite_quat(rotation_quat) else {
            return 0;
        };
        self.spawn_prefab_internal(path_sym, position, Some(normalized))
    }

    fn spawn_prefab_internal(
        &mut self,
        path_sym: SymbolId,
        position: [f32; 3],
        rotation: Option<[f32; 4]>,
    ) -> u64 {
        if path_sym.is_invalid() || !is_finite3(position) {
            return 0;
        }
        let entity = self.read.world.reserve_entity_deferred();
        self.commands.push(ScriptCommand::SpawnPrefab {
            entity,
            path_sym,
            position,
            rotation,
        });
        entity.to_bits().get()
    }

    /// Queues entity destruction at phase end.
    pub fn despawn(&mut self, entity_bits: u64) {
        if let Some(entity) = entity_from_bits(entity_bits) {
            self.commands.push(ScriptCommand::Despawn { entity });
        }
    }

    /// Queues overwriting local `Position`.
    pub fn set_position(&mut self, entity_bits: u64, pos: [f32; 3]) {
        if is_finite3(pos)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::SetPosition { entity, pos });
        }
    }

    /// Queues translating `Position` by `delta`.
    pub fn translate(&mut self, entity_bits: u64, delta: [f32; 3]) {
        if is_finite3(delta)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::Translate { entity, delta });
        }
    }

    /// Queues setting local `Rotation` from `[pitch_deg, yaw_deg, roll_deg]` (`YXZ` Euler).
    pub fn set_rotation_euler_deg(&mut self, entity_bits: u64, euler_deg: [f32; 3]) {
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
        self.set_rotation_quat(entity_bits, [q.x, q.y, q.z, q.w]);
    }

    /// Queues setting local `Rotation` quaternion `[x, y, z, w]`.
    pub fn set_rotation_quat(&mut self, entity_bits: u64, quat: [f32; 4]) {
        let Some(normalized) = normalize_finite_quat(quat) else {
            return;
        };
        if let Some(entity) = entity_from_bits(entity_bits) {
            self.commands.push(ScriptCommand::SetRotationQuat {
                entity,
                quat: normalized,
            });
        }
    }

    /// Queues rotating `entity_bits` so local `-Z` faces `target_pos` around `up_hint`.
    pub fn look_at(&mut self, entity_bits: u64, target_pos: [f32; 3], up_hint: [f32; 3]) {
        if !is_finite3(target_pos) || !is_finite3(up_hint) {
            return;
        }
        let Some(pos) = self.get_world_position(entity_bits) else {
            return;
        };
        let forward = glam::Vec3::from_array(target_pos) - glam::Vec3::from_array(pos);
        if forward.length_squared() < 1e-8 {
            return;
        }
        let fwd_dir = forward.normalize();
        let up = glam::Vec3::from_array(up_hint).normalize_or_zero();
        let up_clean = if up.length_squared() < 1e-6 || fwd_dir.cross(up).length_squared() < 1e-8 {
            if fwd_dir.y.abs() > 0.99 {
                glam::Vec3::Z
            } else {
                glam::Vec3::Y
            }
        } else {
            up
        };
        let right = fwd_dir.cross(up_clean).normalize();
        let ortho_up = right.cross(fwd_dir).normalize();
        let basis = glam::Mat3::from_cols(right, ortho_up, -fwd_dir);
        let q = glam::Quat::from_mat3(&basis).normalize();
        self.set_rotation_quat(entity_bits, [q.x, q.y, q.z, q.w]);
    }

    /// Queues setting local `Scale`.
    pub fn set_scale(&mut self, entity_bits: u64, scale: [f32; 3]) {
        if is_finite3(scale)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::SetScale { entity, scale });
        }
    }

    /// Queues parenting `child_bits` under `parent_bits`.
    pub fn set_parent(&mut self, child_bits: u64, parent_bits: u64) {
        if let (Some(child), Some(parent)) =
            (entity_from_bits(child_bits), entity_from_bits(parent_bits))
            && child != parent
        {
            self.commands
                .push(ScriptCommand::SetParent { child, parent });
        }
    }

    /// Queues detaching `child_bits` from its parent.
    pub fn unparent(&mut self, child_bits: u64) {
        if let Some(child) = entity_from_bits(child_bits) {
            self.commands.push(ScriptCommand::Unparent { child });
        }
    }

    /// Queues linear velocity assignment on ECS `Velocity` and Rapier body.
    pub fn set_velocity(&mut self, entity_bits: u64, vel: [f32; 3]) {
        if is_finite3(vel)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::SetVelocity { entity, vel });
        }
    }

    /// Queues continuous force accumulation on a dynamic rigid body.
    pub fn add_force(&mut self, entity_bits: u64, force: [f32; 3]) {
        if is_finite3(force)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::AddForce { entity, force });
        }
    }

    /// Queues instantaneous impulse on a dynamic rigid body.
    pub fn apply_impulse(&mut self, entity_bits: u64, impulse: [f32; 3]) {
        if is_finite3(impulse)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::ApplyImpulse { entity, impulse });
        }
    }

    /// Queues angular velocity assignment on a rigid body.
    pub fn set_angular_velocity(&mut self, entity_bits: u64, ang_vel: [f32; 3]) {
        if is_finite3(ang_vel)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::SetAngularVelocity { entity, ang_vel });
        }
    }

    /// Queues kinematic character sweep translation (`PhysicsWorld::move_character`).
    pub fn move_character(&mut self, entity_bits: u64, desired_translation: [f32; 3]) {
        if is_finite3(desired_translation)
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands.push(ScriptCommand::MoveCharacter {
                entity,
                desired_translation,
            });
        }
    }

    /// Queues toggling `Hidden` visibility state.
    pub fn set_visible(&mut self, entity_bits: u64, visible: bool) {
        if let Some(entity) = entity_from_bits(entity_bits) {
            self.commands
                .push(ScriptCommand::SetVisible { entity, visible });
        }
    }

    /// Queues updating a point light's RGB tint and intensity.
    pub fn set_light_params(&mut self, entity_bits: u64, color: [f32; 3], intensity: f32) {
        if is_finite3(color)
            && intensity.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands.push(ScriptCommand::SetLightParams {
                entity,
                color: [color[0].max(0.0), color[1].max(0.0), color[2].max(0.0)],
                intensity: intensity.max(0.0),
            });
        }
    }

    /// Queues updating scalar `PbrMaterial` parameters.
    pub fn set_pbr_params(
        &mut self,
        entity_bits: u64,
        base_color: [f32; 4],
        metallic: f32,
        roughness: f32,
        emissive_color: [f32; 3],
        emissive_intensity: f32,
    ) {
        if is_finite4(base_color)
            && metallic.is_finite()
            && roughness.is_finite()
            && is_finite3(emissive_color)
            && emissive_intensity.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands.push(ScriptCommand::SetPbrScalarParams {
                entity,
                base_color,
                metallic: metallic.clamp(0.0, 1.0),
                roughness: roughness.clamp(0.04, 1.0),
                emissive_color,
                emissive_intensity: emissive_intensity.max(0.0),
            });
        }
    }

    /// Queues updating `CameraRig::fov_y` in degrees.
    pub fn set_camera_fov(&mut self, entity_bits: u64, fov_y: f32) {
        if fov_y.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands.push(ScriptCommand::SetCameraFov {
                entity,
                fov_y: fov_y.clamp(10.0, 160.0),
            });
        }
    }

    /// Queues updating `UiText::text` on HUD entity `entity_bits`.
    pub fn set_ui_text(&mut self, entity_bits: u64, text: impl Into<String>) {
        if let Some(entity) = entity_from_bits(entity_bits) {
            self.commands.push(ScriptCommand::SetUiText {
                entity,
                text: text.into(),
            });
        }
    }

    /// Queues updating `UiProgressBar::value` on HUD entity `entity_bits`.
    pub fn set_ui_progress(&mut self, entity_bits: u64, value: f32) {
        if value.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.commands
                .push(ScriptCommand::SetUiProgress { entity, value });
        }
    }

    /// Queues playback of an audio clip identified by `clip_sym`.
    pub fn play_audio(&mut self, clip_sym: SymbolId, volume: f32, pitch: f32) {
        if !clip_sym.is_invalid() && volume.is_finite() && pitch.is_finite() {
            self.commands.push(ScriptCommand::PlayAudio {
                clip_sym,
                volume: volume.clamp(0.0, 4.0),
                pitch: pitch.clamp(0.1, 4.0),
            });
        }
    }

    /// Queues a `NamedEvent` broadcast onto `DynamicEventBus`.
    pub fn emit_named_event(&mut self, event_sym: SymbolId, payload_f32: f32) {
        if !event_sym.is_invalid() && payload_f32.is_finite() {
            self.commands.push(ScriptCommand::EmitNamedEvent {
                event_sym,
                payload_f32,
            });
        }
    }

    /// Queues cursor lock/unlock update.
    pub fn set_cursor_locked(&mut self, locked: bool) {
        self.commands.push(ScriptCommand::SetCursorLocked(locked));
    }

    /// Enqueues a targeted signal delivered to `target_entity_bits` without resetting across reloads.
    pub fn send_signal(
        &mut self,
        target_entity_bits: u64,
        signal_sym: SymbolId,
        payload: [f32; 4],
    ) {
        if target_entity_bits != 0 && is_finite4(payload) {
            self.scheduler.push_signal(HostSignal {
                sender_bits: self.read.self_entity_bits,
                target_bits: Some(target_entity_bits),
                signal_sym,
                payload,
            });
        }
    }

    /// Enqueues a broadcast signal delivered to all subscribed script attachments.
    pub fn broadcast_signal(&mut self, signal_sym: SymbolId, payload: [f32; 4]) {
        if is_finite4(payload) {
            self.scheduler.push_signal(HostSignal {
                sender_bits: self.read.self_entity_bits,
                target_bits: None,
                signal_sym,
                payload,
            });
        }
    }

    /// Subscribes the currently executing script attachment to broadcast `signal_sym`.
    pub fn subscribe_signal(&mut self, signal_sym: SymbolId) {
        self.scheduler
            .subscribe_signal(self.read.self_attachment_id, signal_sym);
    }

    /// Unsubscribes the currently executing script attachment from `signal_sym`.
    pub fn unsubscribe_signal(&mut self, signal_sym: SymbolId) {
        self.scheduler
            .unsubscribe_signal(self.read.self_attachment_id, signal_sym);
    }

    /// Schedules or resets a host-owned timer preserved across code hot-reloads.
    pub fn schedule_timer(&mut self, timer_sym: SymbolId, delay_sec: f32, repeat: bool) {
        self.scheduler.schedule_timer(
            self.read.self_entity_bits,
            self.read.self_attachment_id,
            timer_sym,
            delay_sec,
            repeat,
        );
    }

    /// Cancels an active timer owned by the current script attachment.
    pub fn cancel_timer(&mut self, timer_sym: SymbolId) {
        self.scheduler.cancel_timer(
            self.read.self_entity_bits,
            self.read.self_attachment_id,
            timer_sym,
        );
    }

    /// Enqueues a deferred cross-script function call targeting `target_entity_bits`.
    ///
    /// Pass `SymbolId::INVALID` for `script_sym` to invoke `fn_sym` on all enabled attachments
    /// on `target_entity_bits`, or an exact interned script path symbol to filter to a single script.
    /// Rejects invalid entities, invalid function symbols, or payloads exceeding `64 KiB`.
    pub fn call_script_fn(
        &mut self,
        target_entity_bits: u64,
        script_sym: SymbolId,
        fn_sym: SymbolId,
        payload: &[u8],
    ) -> bool {
        if target_entity_bits == 0
            || fn_sym.is_invalid()
            || payload.len() > MAX_CUSTOM_CALL_PAYLOAD_BYTES
            || !self.is_alive(target_entity_bits)
        {
            return false;
        }
        self.pending_calls.push(ScriptCustomCall {
            target_entity_bits,
            script_sym,
            fn_sym,
            payload: payload.to_vec(),
        });
        true
    }

    /// Requests a single-frame debug wireframe line segment rendered during this frame.
    pub fn debug_draw_line(&mut self, start: [f32; 3], end: [f32; 3], color: [f32; 3]) {
        if is_finite3(start) && is_finite3(end) && is_finite3(color) {
            self.debug_shapes
                .push(ScriptDebugShape::Line { start, end, color });
        }
    }

    /// Requests a single-frame 3-ring debug wireframe sphere rendered during this frame.
    pub fn debug_draw_sphere(&mut self, center: [f32; 3], radius: f32, color: [f32; 3]) {
        if is_finite3(center) && radius.is_finite() && radius > 0.0 && is_finite3(color) {
            self.debug_shapes.push(ScriptDebugShape::Sphere {
                center,
                radius,
                color,
            });
        }
    }

    /// Emits a structured log entry with explicit caller source location.
    pub fn log_at(
        &mut self,
        level: ScriptLogLevel,
        message: impl Into<String>,
        source_file: Option<String>,
        source_line: Option<u32>,
    ) {
        let msg = message.into();
        match (&source_file, source_line, level) {
            (Some(file), Some(line), ScriptLogLevel::Error) => {
                log::error!("[Script {file}:{line}] {msg}");
            }
            (Some(file), Some(line), ScriptLogLevel::Warn) => {
                log::warn!("[Script {file}:{line}] {msg}");
            }
            (Some(file), Some(line), ScriptLogLevel::Info) => {
                log::info!("[Script {file}:{line}] {msg}");
            }
            (_, _, ScriptLogLevel::Error) => log::error!("[Script] {msg}"),
            (_, _, ScriptLogLevel::Warn) => log::warn!("[Script] {msg}"),
            (_, _, ScriptLogLevel::Info) => log::info!("[Script] {msg}"),
        }
        self.logs.push(ScriptLogEntry {
            level,
            entity_bits: self.read.self_entity_bits,
            attachment_id: self.read.self_attachment_id,
            message: msg,
            source_file,
            source_line,
        });
    }

    /// Logs an informational message capturing the Rust caller location automatically.
    #[track_caller]
    pub fn log_info(&mut self, message: impl Into<String>) {
        let loc = core::panic::Location::caller();
        self.log_at(
            ScriptLogLevel::Info,
            message,
            Some(loc.file().to_string()),
            Some(loc.line()),
        );
    }
}