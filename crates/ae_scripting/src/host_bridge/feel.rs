// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Generic extension commands and read cache for combat-feel primitives:
//! simulation time scaling, unscaled hitstop impact freezes, and directional camera shake.

/// Deferred combat-feel commands drained through [`crate::ExtensionCommandQueue`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeelScriptCommand {
    /// Sets persistent simulation time scale multiplier clamped into `[0.0, 4.0]`.
    SetTimeScale(f32),
    /// Triggers a temporary unscaled hitstop freeze lasting `duration_secs` real seconds.
    TriggerHitstop {
        /// Real-time freeze duration in seconds (`(0.0, 1.0]`).
        duration_secs: f32,
        /// Temporary time scale during freeze (`[0.0, 1.0]`).
        scale: f32,
    },
    /// Triggers a deterministic decaying directional camera shake impulse.
    CameraShake {
        /// Base shake magnitude in world/camera units (`(0.0, 50.0]`).
        intensity: f32,
        /// Real-time decay duration in seconds (`(0.0, 5.0]`).
        duration_secs: f32,
        /// Optional directional bias `[dx, dy]`.
        dir: [f32; 2],
    },
}

impl crate::ExtensionCommand for FeelScriptCommand {
    fn remap_symbols(&mut self, _resolve: &mut dyn FnMut(crate::SymbolId) -> crate::SymbolId) {}

    fn push_resolved(
        self: Box<Self>,
        _symbols: &crate::SymbolInterner,
        queue: &mut crate::ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}

/// Read-only per-frame combat-feel snapshot registered in [`crate::ExtensionReadRegistry`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeelReadCache {
    /// Current effective simulation time scale multiplier.
    pub time_scale: f32,
}

impl Default for FeelReadCache {
    fn default() -> Self {
        Self { time_scale: 1.0 }
    }
}

/// Validates and clamps a script-supplied time scale into `[0.0, 4.0]`.
#[must_use]
pub const fn sanitize_time_scale(raw: f32) -> Option<f32> {
    if !raw.is_finite() || raw < 0.0 {
        None
    } else if raw > 4.0 {
        Some(4.0)
    } else {
        Some(raw)
    }
}

/// Validates and clamps hitstop `(duration_secs, scale)` inputs.
#[must_use]
pub const fn sanitize_hitstop(duration_secs: f32, scale: f32) -> Option<(f32, f32)> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 || !scale.is_finite() || scale < 0.0 {
        return None;
    }
    let dur = if duration_secs > 1.0 {
        1.0
    } else {
        duration_secs
    };
    let sc = if scale > 1.0 { 1.0 } else { scale };
    Some((dur, sc))
}

/// Validates and clamps camera shake `(intensity, duration_secs, dir)` inputs.
#[must_use]
pub const fn sanitize_camera_shake(
    intensity: f32,
    duration_secs: f32,
    dir: [f32; 2],
) -> Option<(f32, f32, [f32; 2])> {
    if !intensity.is_finite()
        || intensity <= 0.0
        || !duration_secs.is_finite()
        || duration_secs <= 0.0
        || !dir[0].is_finite()
        || !dir[1].is_finite()
    {
        return None;
    }
    let amp = if intensity > 50.0 { 50.0 } else { intensity };
    let dur = if duration_secs > 5.0 {
        5.0
    } else {
        duration_secs
    };
    Some((amp, dur, dir))
}
