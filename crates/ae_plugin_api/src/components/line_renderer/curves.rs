// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Allocation-free width curves and linear RGBA color gradients for [`crate::LineRenderer`].
//!
//! Enforces sorted `t ∈ [0.0, 1.0]` keyframes, finite sanitization, and deterministic boundary
//! clamping so CPU tessellation and visual editors evaluate identical curve values.

use crate::components::ui::element::sanitize_finite;
use serde::{Deserialize, Serialize};

/// Single keyframe inside a [`LineWidthCurve`] evaluated over normalized arc length `t ∈ [0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WidthKey {
    /// Normalized position along the line in `[0.0, 1.0]`.
    pub t: f32,
    /// Non-negative width multiplier at `t`.
    pub value: f32,
    /// Incoming cubic Hermite tangent slope (`dy / dt`).
    #[serde(default)]
    pub in_tangent: f32,
    /// Outgoing cubic Hermite tangent slope (`dy / dt`).
    #[serde(default)]
    pub out_tangent: f32,
}

impl WidthKey {
    /// Creates a linear-slope width keyframe with zeroed tangents.
    #[inline]
    #[must_use]
    pub const fn new(t: f32, value: f32) -> Self {
        Self {
            t,
            value,
            in_tangent: 0.0,
            out_tangent: 0.0,
        }
    }

    /// Clamps `t` to `[0.0, 1.0]`, `value` to non-negative finite range, and tangents to finite floats.
    #[inline]
    #[must_use]
    pub const fn sanitized(self) -> Self {
        let t = sanitize_finite(self.t, 0.0).clamp(0.0, 1.0);
        let v = sanitize_finite(self.value, 1.0);
        Self {
            t,
            value: if v < 0.0 { 0.0 } else { v },
            in_tangent: sanitize_finite(self.in_tangent, 0.0),
            out_tangent: sanitize_finite(self.out_tangent, 0.0),
        }
    }

    /// Sanitizes `t` into `[0.0, 1.0]` while keeping `value` signed (for angular twist curves).
    #[inline]
    #[must_use]
    pub const fn sanitized_signed(self) -> Self {
        Self {
            t: sanitize_finite(self.t, 0.0).clamp(0.0, 1.0),
            value: sanitize_finite(self.value, 0.0),
            in_tangent: sanitize_finite(self.in_tangent, 0.0),
            out_tangent: sanitize_finite(self.out_tangent, 0.0),
        }
    }
}

/// Normalized width profile evaluated across a [`crate::LineRenderer`] ribbon.
///
/// Uses cubic Hermite interpolation when either adjacent keyframe specifies a non-zero tangent,
/// and exact linear interpolation otherwise. Returns `1.0` when empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineWidthCurve {
    /// Sorted list of width keyframes spanning `[0.0, 1.0]`.
    #[serde(default)]
    pub keys: Vec<WidthKey>,
}

impl Default for LineWidthCurve {
    fn default() -> Self {
        Self::constant(1.0)
    }
}

impl LineWidthCurve {
    /// Constructs a constant width curve with a single key at `t = 0.0`.
    #[must_use]
    pub fn constant(value: f32) -> Self {
        Self {
            keys: vec![WidthKey::new(0.0, value).sanitized()],
        }
    }

    /// Constructs a two-key linear ramp between `start` (`t = 0.0`) and `end` (`t = 1.0`).
    #[must_use]
    pub fn endpoints(start: f32, end: f32) -> Self {
        Self {
            keys: vec![
                WidthKey::new(0.0, start).sanitized(),
                WidthKey::new(1.0, end).sanitized(),
            ],
        }
    }

    /// Sanitizes every keyframe and sorts deterministically by `t`.
    pub fn sanitize(&mut self) {
        for key in &mut self.keys {
            *key = key.sanitized();
        }
        self.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    /// Evaluates the curve at normalized coordinate `t` with zero heap allocations.
    ///
    /// Clamps `t` to `[0.0, 1.0]`, handles empty/single-key curves, and never returns negative
    /// or non-finite values. Assumes `keys` is sorted (call [`Self::sanitize`] after mutations).
    #[must_use]
    pub fn sample(&self, t: f32) -> f32 {
        sample_hermite_keys(&self.keys, t, 1.0, true)
    }
}

/// Signed cubic Hermite twist angle curve (radians) evaluated along `t ∈ [0.0, 1.0]`.
///
/// Shares [`sample_hermite_keys`] with [`LineWidthCurve`] while permitting negative angles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineTwistCurve {
    /// Sorted keyframes `[t ∈ [0.0, 1.0], value = twist_rad]`.
    pub keys: Vec<WidthKey>,
}

impl Default for LineTwistCurve {
    fn default() -> Self {
        Self {
            keys: vec![WidthKey::new(0.0, 0.0), WidthKey::new(1.0, 0.0)],
        }
    }
}

impl LineTwistCurve {
    /// Sanitizes and sorts all twist keyframes while preserving signed radian values.
    pub fn sanitize(&mut self) {
        for key in &mut self.keys {
            *key = key.sanitized_signed();
        }
        self.keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    /// Samples signed twist angle in radians at normalized arc length `t ∈ [0.0, 1.0]`.
    #[must_use]
    pub fn sample(&self, t: f32) -> f32 {
        sample_hermite_keys(&self.keys, t, 0.0, false)
    }
}

fn sample_hermite_keys(keys: &[WidthKey], t: f32, default_value: f32, clamp_non_neg: bool) -> f32 {
    let san = |k: WidthKey| {
        if clamp_non_neg {
            k.sanitized()
        } else {
            k.sanitized_signed()
        }
    };
    let clamped_t = sanitize_finite(t, 0.0).clamp(0.0, 1.0);
    let Some(first) = keys.first() else {
        return default_value;
    };
    let Some(last) = keys.last() else {
        return default_value;
    };
    let first_s = san(*first);
    let last_s = san(*last);
    if keys.len() == 1 || clamped_t <= first_s.t {
        return first_s.value;
    }
    if clamped_t >= last_s.t {
        return last_s.value;
    }
    let idx = keys.partition_point(|k| san(*k).t <= clamped_t);
    if idx == 0 {
        return first_s.value;
    }
    if idx >= keys.len() {
        return last_s.value;
    }
    let k0 = san(keys[idx - 1]);
    let k1 = san(keys[idx]);
    let dt = k1.t - k0.t;
    if dt <= 1e-6 {
        return k0.value;
    }
    let u = (clamped_t - k0.t) / dt;
    let sampled = if k0.out_tangent == 0.0 && k1.in_tangent == 0.0 {
        k0.value + (k1.value - k0.value) * u
    } else {
        let u2 = u * u;
        let u3 = u2 * u;
        let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
        let h10 = u3 - 2.0 * u2 + u;
        let h01 = -2.0 * u3 + 3.0 * u2;
        let h11 = u3 - u2;
        h00 * k0.value + h10 * dt * k0.out_tangent + h01 * k1.value + h11 * dt * k1.in_tangent
    };
    let fin = sanitize_finite(sampled, k0.value);
    if clamp_non_neg { fin.max(0.0) } else { fin }
}

/// Linear RGBA stop inside a [`LineColorGradient`] at normalized position `t ∈ [0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorStop {
    /// Normalized position along the line in `[0.0, 1.0]`.
    pub t: f32,
    /// Linear RGBA color (`rgb >= 0.0` allowing HDR values, `a` clamped to `[0.0, 1.0]`).
    pub color: [f32; 4],
}

impl ColorStop {
    /// Creates a color stop at normalized coordinate `t`.
    #[inline]
    #[must_use]
    pub const fn new(t: f32, color: [f32; 4]) -> Self {
        Self { t, color }
    }

    /// Sanitizes `t` into `[0.0, 1.0]`, clamps RGB to `>= 0.0`, and clamps alpha to `[0.0, 1.0]`.
    #[inline]
    #[must_use]
    pub const fn sanitized(self) -> Self {
        let r = sanitize_finite(self.color[0], 1.0);
        let g = sanitize_finite(self.color[1], 1.0);
        let b = sanitize_finite(self.color[2], 1.0);
        let a = sanitize_finite(self.color[3], 1.0);
        Self {
            t: sanitize_finite(self.t, 0.0).clamp(0.0, 1.0),
            color: [
                if r < 0.0 { 0.0 } else { r },
                if g < 0.0 { 0.0 } else { g },
                if b < 0.0 { 0.0 } else { b },
                if a < 0.0 {
                    0.0
                } else if a > 1.0 {
                    1.0
                } else {
                    a
                },
            ],
        }
    }
}

/// Linear RGBA gradient evaluated along a [`crate::LineRenderer`] ribbon.
///
/// Defaults to opaque white (`[1.0, 1.0, 1.0, 1.0]`). Empty gradients return opaque white.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineColorGradient {
    /// Sorted list of color stops spanning `[0.0, 1.0]`.
    #[serde(default)]
    pub stops: Vec<ColorStop>,
}

impl Default for LineColorGradient {
    fn default() -> Self {
        Self::solid([1.0, 1.0, 1.0, 1.0])
    }
}

impl LineColorGradient {
    /// Constructs a uniform gradient holding a single constant color.
    #[must_use]
    pub fn solid(rgba: [f32; 4]) -> Self {
        Self {
            stops: vec![ColorStop::new(0.0, rgba).sanitized()],
        }
    }

    /// Constructs a two-stop linear gradient between `start` (`t = 0.0`) and `end` (`t = 1.0`).
    #[must_use]
    pub fn endpoints(start: [f32; 4], end: [f32; 4]) -> Self {
        Self {
            stops: vec![
                ColorStop::new(0.0, start).sanitized(),
                ColorStop::new(1.0, end).sanitized(),
            ],
        }
    }

    /// Sanitizes every stop and sorts deterministically by `t`.
    pub fn sanitize(&mut self) {
        for stop in &mut self.stops {
            *stop = stop.sanitized();
        }
        self.stops.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    /// Evaluates the gradient at normalized coordinate `t` with zero heap allocations.
    #[must_use]
    pub fn sample(&self, t: f32) -> [f32; 4] {
        let clamped_t = sanitize_finite(t, 0.0).clamp(0.0, 1.0);
        let Some(first) = self.stops.first() else {
            return [1.0, 1.0, 1.0, 1.0];
        };
        let Some(last) = self.stops.last() else {
            return [1.0, 1.0, 1.0, 1.0];
        };
        let first_s = first.sanitized();
        let last_s = last.sanitized();
        if self.stops.len() == 1 || clamped_t <= first_s.t {
            return first_s.color;
        }
        if clamped_t >= last_s.t {
            return last_s.color;
        }

        let idx = self.stops.partition_point(|s| s.sanitized().t <= clamped_t);
        if idx == 0 {
            return first_s.color;
        }
        if idx >= self.stops.len() {
            return last_s.color;
        }
        let s0 = self.stops[idx - 1].sanitized();
        let s1 = self.stops[idx].sanitized();
        let dt = s1.t - s0.t;
        if dt <= 1e-6 {
            return s0.color;
        }
        let u = (clamped_t - s0.t) / dt;
        [
            s0.color[0] + (s1.color[0] - s0.color[0]) * u,
            s0.color[1] + (s1.color[1] - s0.color[1]) * u,
            s0.color[2] + (s1.color[2] - s0.color[2]) * u,
            s0.color[3] + (s1.color[3] - s0.color[3]) * u,
        ]
    }
}
