// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Float curve evaluation, tangent interpolation, blend curve easing, and warp window metadata.

use crate::asset::BlendCurve;
use crate::ids::{CurveId, StableCurveId, WarpTargetId};
use serde::{Deserialize, Serialize};

/// Keyframe tangent interpolation mode for custom float curves and F-Curve editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TangentMode {
    /// Smooth Catmull-Rom / auto-computed slope across neighboring keys.
    #[default]
    Auto,
    /// Straight-line interpolation between adjacent keys.
    Linear,
    /// Stepped hold preserving the previous key's value until the next timestamp.
    Constant,
    /// Explicit user-authored incoming and outgoing slopes.
    Free,
}

/// Single keyframe inside a [`FloatCurveAsset`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FloatCurveKey {
    /// Normalized timestamp in `[0.0, 1.0]`.
    pub time_norm: f32,
    /// Scalar curve value at `time_norm`.
    pub value: f32,
    /// Incoming slope (`d value / d norm_time`) for [`TangentMode::Free`].
    pub in_tangent: f32,
    /// Outgoing slope (`d value / d norm_time`) for [`TangentMode::Free`].
    pub out_tangent: f32,
    /// Interpolation policy leaving this keyframe.
    pub tangent_mode: TangentMode,
}

/// Serializable custom float curve channel attached to a state or montage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloatCurveAsset {
    /// Persistent GUID matching a controller curve channel.
    pub guid: StableCurveId,
    /// Curve channel name (used as fallback hash when `guid` is invalid).
    pub name: String,
    /// Ordered keyframes sampled over clip playback.
    pub keys: Vec<FloatCurveKey>,
}

/// Compiled string-free float curve evaluated during [`crate::AnimatorInstance`] stepping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledFloatCurve {
    /// Dense target curve channel index.
    pub curve_id: CurveId,
    /// Sorted keyframes ascending by `time_norm`.
    pub keys: Vec<FloatCurveKey>,
}

impl CompiledFloatCurve {
    /// Evaluates the curve deterministically at normalized timestamp `t in [0.0, 1.0]`.
    #[must_use]
    pub fn sample(&self, norm_time: f32) -> f32 {
        if self.keys.is_empty() {
            return 0.0;
        }
        let t = if norm_time.is_finite() {
            norm_time.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.keys.len() == 1 || t <= self.keys[0].time_norm {
            return self.keys[0].value;
        }
        let last = self.keys.len() - 1;
        if t >= self.keys[last].time_norm {
            return self.keys[last].value;
        }

        let idx = self
            .keys
            .partition_point(|k| k.time_norm <= t)
            .saturating_sub(1)
            .min(last - 1);
        let k0 = self.keys[idx];
        let k1 = self.keys[idx + 1];
        let dt = k1.time_norm - k0.time_norm;
        if dt <= 1e-6 {
            return k0.value;
        }
        let u = ((t - k0.time_norm) / dt).clamp(0.0, 1.0);
        match k0.tangent_mode {
            TangentMode::Constant => k0.value,
            TangentMode::Linear => k0.value + (k1.value - k0.value) * u,
            TangentMode::Auto | TangentMode::Free => {
                let (m0, m1) = if k0.tangent_mode == TangentMode::Auto {
                    let slope = (k1.value - k0.value) / dt;
                    (slope, slope)
                } else {
                    (k0.out_tangent, k1.in_tangent)
                };
                hermite_cubic(k0.value, k1.value, m0 * dt, m1 * dt, u)
            }
        }
    }
}

/// Serializable motion warping window attached to a state or montage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WarpWindowAsset {
    /// Target identifier string (e.g., `"AttackTarget"` or `"LedgePoint"`).
    pub target_name: String,
    /// Normalized start timestamp in `[0.0, 1.0]`.
    pub start_norm: f32,
    /// Normalized end timestamp in `[start_norm, 1.0]`.
    pub end_norm: f32,
    /// Whether root translation warps toward the target.
    pub warp_translation: bool,
    /// Whether root yaw rotation aligns toward the target.
    pub warp_rotation: bool,
}

/// Compiled string-free motion warping window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledWarpWindow {
    /// Dense warp target identifier.
    pub target_id: WarpTargetId,
    /// Normalized start timestamp.
    pub start_norm: f32,
    /// Normalized end timestamp.
    pub end_norm: f32,
    /// Whether translation warping is enabled.
    pub warp_translation: bool,
    /// Whether rotation warping is enabled.
    pub warp_rotation: bool,
}

/// Evaluates an easing curve at normalized transition progress `t in [0.0, 1.0]`.
#[must_use]
pub fn evaluate_blend_curve(curve: BlendCurve, t: f32) -> f32 {
    let clamped = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    match curve {
        BlendCurve::Linear => clamped,
        BlendCurve::EaseInOut => clamped * clamped * (3.0 - 2.0 * clamped),
        BlendCurve::CustomCurve([x1, y1, x2, y2]) => {
            eval_cubic_bezier_y(clamped, x1, y1, x2, y2).clamp(0.0, 1.0)
        }
    }
}

fn hermite_cubic(p0: f32, p1: f32, m0: f32, m1: f32, u: f32) -> f32 {
    let u2 = u * u;
    let u3 = u2 * u;
    let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
    let h10 = u3 - 2.0 * u2 + u;
    let h01 = -2.0 * u3 + 3.0 * u2;
    let h11 = u3 - u2;
    h00 * p0 + h10 * m0 + h01 * p1 + h11 * m1
}

fn eval_cubic_bezier_y(target_x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let cx1 = if x1.is_finite() {
        x1.clamp(0.0, 1.0)
    } else {
        0.25
    };
    let cx2 = if x2.is_finite() {
        x2.clamp(0.0, 1.0)
    } else {
        0.75
    };
    let cy1 = if y1.is_finite() { y1 } else { 0.1 };
    let cy2 = if y2.is_finite() { y2 } else { 1.0 };

    // Solve monotonic Bezier parameter `u` for `x(u) = target_x` via 6 binary-search steps.
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let mid = 0.5 * (lo + hi);
        let x = cubic_bezier_1d(mid, cx1, cx2);
        if x < target_x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let u = 0.5 * (lo + hi);
    cubic_bezier_1d(u, cy1, cy2)
}

fn cubic_bezier_1d(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}
