// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Normalized `[0.0..1.0]` easing curves including analytical cubic-bezier solving (`UiEasing`).

use serde::{Deserialize, Serialize};

/// Interpolation curve shaping normalized animation progress `t` in `[0.0..1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum UiEasing {
    /// Constant rate interpolation (`y = t`).
    Linear,
    /// Discrete step hold (`0.0` until `t >= 1.0`, then `1.0`).
    Step,
    /// Quadratic ease-in (`t^2`).
    QuadIn,
    /// Quadratic ease-out.
    QuadOut,
    /// Quadratic ease-in-out.
    QuadInOut,
    /// Cubic ease-in (`t^3`).
    CubicIn,
    /// Cubic ease-out.
    #[default]
    CubicOut,
    /// Cubic ease-in-out.
    CubicInOut,
    /// Overshooting ease-out curve.
    BackOut,
    /// Symmetric overshooting ease-in-out curve.
    BackInOut,
    /// Parametric CSS/keyframe cubic bezier curve with control handles `(x1, y1)` and `(x2, y2)`.
    CubicBezier {
        /// First control handle X coordinate (clamped into `[0.0, 1.0]`).
        x1: f32,
        /// First control handle Y coordinate.
        y1: f32,
        /// Second control handle X coordinate (clamped into `[0.0, 1.0]`).
        x2: f32,
        /// Second control handle Y coordinate.
        y2: f32,
    },
}

/// Evaluates `easing` at normalized progress `t`, clamping `NaN` / non-finite / out-of-range inputs
/// safely so callers never observe `NaN` or infinite factors.
#[must_use]
pub fn eval_easing(easing: UiEasing, t: f32) -> f32 {
    if !t.is_finite() {
        return 0.0;
    }
    let u = t.clamp(0.0, 1.0);
    match easing {
        UiEasing::Linear => u,
        UiEasing::Step => {
            if u >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        UiEasing::QuadIn => u * u,
        UiEasing::QuadOut => 1.0 - (1.0 - u) * (1.0 - u),
        UiEasing::QuadInOut => {
            if u < 0.5 {
                2.0 * u * u
            } else {
                1.0 - (-2.0 * u + 2.0).powi(2) * 0.5
            }
        }
        UiEasing::CubicIn => u * u * u,
        UiEasing::CubicOut => 1.0 - (1.0 - u).powi(3),
        UiEasing::CubicInOut => {
            if u < 0.5 {
                4.0 * u * u * u
            } else {
                1.0 - (-2.0 * u + 2.0).powi(3) * 0.5
            }
        }
        UiEasing::BackOut => {
            const C1: f32 = 1.701_58;
            const C3: f32 = C1 + 1.0;
            let k = u - 1.0;
            1.0 + C3 * k * k * k + C1 * k * k
        }
        UiEasing::BackInOut => {
            const C1: f32 = 1.701_58;
            const C2: f32 = C1 * 1.525;
            if u < 0.5 {
                let s = 2.0 * u;
                (s * s * ((C2 + 1.0) * s - C2)) * 0.5
            } else {
                let s = 2.0 * u - 2.0;
                (s * s * ((C2 + 1.0) * s + C2) + 2.0) * 0.5
            }
        }
        UiEasing::CubicBezier { x1, y1, x2, y2 } => eval_cubic_bezier(x1, y1, x2, y2, u),
    }
}

fn eval_cubic_bezier(raw_x1: f32, raw_y1: f32, raw_x2: f32, raw_y2: f32, x: f32) -> f32 {
    if !raw_x1.is_finite() || !raw_y1.is_finite() || !raw_x2.is_finite() || !raw_y2.is_finite() {
        return x;
    }
    let x1 = raw_x1.clamp(0.0, 1.0);
    let x2 = raw_x2.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }

    // Bisection solver on monotonic X(s) guarantees deterministic convergence with zero blow-ups.
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    let mut s = x;
    for _ in 0..16 {
        s = 0.5 * (lo + hi);
        let sx = sample_bezier_component(x1, x2, s);
        if (sx - x).abs() <= 1e-5 {
            break;
        }
        if sx < x {
            lo = s;
        } else {
            hi = s;
        }
    }
    sample_bezier_component(raw_y1, raw_y2, s)
}

#[inline]
fn sample_bezier_component(p1: f32, p2: f32, s: f32) -> f32 {
    let inv = 1.0 - s;
    3.0 * inv * inv * s * p1 + 3.0 * inv * s * s * p2 + s * s * s
}
