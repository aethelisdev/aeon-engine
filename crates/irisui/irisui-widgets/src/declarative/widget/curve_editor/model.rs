// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data model, preset templates, sanitization, and Hermite/linear sampling for [`super::CurveEditor`].
//!
//! Engine-agnostic so width curves, particle size-over-lifetime, trail falloff, and animation
//! weights share a single UI model and evaluation contract.

use super::super::curve_gradient_common::{sanitize_finite, sanitize_range, sanitize_unit};

/// Single keyframe inside a [`super::CurveEditor`] curve over normalized `t ∈ [0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveEditorKey {
    /// Normalized horizontal domain coordinate in `[0.0, 1.0]`.
    pub t: f32,
    /// Vertical curve value at `t`.
    pub value: f32,
    /// Incoming cubic Hermite tangent slope (`dy / dt`).
    pub in_tangent: f32,
    /// Outgoing cubic Hermite tangent slope (`dy / dt`).
    pub out_tangent: f32,
}

impl CurveEditorKey {
    /// Creates a linear-slope keyframe with zeroed Hermite tangents.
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

    /// Creates a keyframe with explicit incoming and outgoing Hermite tangent slopes.
    #[inline]
    #[must_use]
    pub const fn with_tangents(t: f32, value: f32, in_tangent: f32, out_tangent: f32) -> Self {
        Self {
            t,
            value,
            in_tangent,
            out_tangent,
        }
    }

    /// Clamps `t` to `[0.0, 1.0]`, clamps `value` to `[min_val, max_val]`, and sanitizes tangents.
    #[inline]
    #[must_use]
    pub fn sanitized(self, min_val: f32, max_val: f32) -> Self {
        let (lo, hi) = sanitize_range(min_val, max_val);
        let fallback_v = (lo + hi) * 0.5;
        Self {
            t: sanitize_unit(self.t, 0.0),
            value: sanitize_finite(self.value, fallback_v).clamp(lo, hi),
            in_tangent: sanitize_finite(self.in_tangent, 0.0),
            out_tangent: sanitize_finite(self.out_tangent, 0.0),
        }
    }
}

/// Built-in curve presets exposed by [`super::CurveEditor`] for fast authoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurvePreset {
    /// Flat constant line at `max_val`.
    Constant,
    /// Linear taper descending from `max_val` (`t = 0`) to `min_val` (`t = 1`).
    LinearTaper,
    /// Linear ramp ascending from `min_val` (`t = 0`) to `max_val` (`t = 1`).
    LinearRamp,
    /// Symmetric bell envelope peaking at `t = 0.5`.
    Bell,
    /// Smooth quadratic-like ease-in rising from `min_val` to `max_val`.
    EaseIn,
    /// Smooth ease-out rising quickly from `min_val` and flattening at `max_val`.
    EaseOut,
    /// Classic S-curve with zero endpoint slopes.
    EaseInOut,
}

impl CurvePreset {
    /// Complete ordered list of built-in presets displayed by default.
    pub const ALL: &'static [CurvePreset] = &[
        Self::Constant,
        Self::LinearTaper,
        Self::LinearRamp,
        Self::Bell,
        Self::EaseIn,
        Self::EaseOut,
        Self::EaseInOut,
    ];

    /// Compact English button label for this preset.
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Constant => "Const",
            Self::LinearTaper => "Taper",
            Self::LinearRamp => "Ramp",
            Self::Bell => "Bell",
            Self::EaseIn => "EaseIn",
            Self::EaseOut => "EaseOut",
            Self::EaseInOut => "EaseIO",
        }
    }

    /// Builds the preset keyframes into a fixed stack array `(keys, len)` with zero heap allocations.
    #[must_use]
    pub fn keys_stack(self, min_val: f32, max_val: f32) -> ([CurveEditorKey; 3], usize) {
        let (lo, hi) = sanitize_range(min_val, max_val);
        let span = hi - lo;
        let zero = CurveEditorKey::new(0.0, lo);
        match self {
            Self::Constant => (
                [
                    CurveEditorKey::new(0.0, hi),
                    CurveEditorKey::new(1.0, hi),
                    zero,
                ],
                2,
            ),
            Self::LinearTaper => (
                [
                    CurveEditorKey::new(0.0, hi),
                    CurveEditorKey::new(1.0, lo),
                    zero,
                ],
                2,
            ),
            Self::LinearRamp => (
                [
                    CurveEditorKey::new(0.0, lo),
                    CurveEditorKey::new(1.0, hi),
                    zero,
                ],
                2,
            ),
            Self::Bell => (
                [
                    CurveEditorKey::with_tangents(0.0, lo, 0.0, span * 2.0),
                    CurveEditorKey::with_tangents(0.5, hi, 0.0, 0.0),
                    CurveEditorKey::with_tangents(1.0, lo, -span * 2.0, 0.0),
                ],
                3,
            ),
            Self::EaseIn => (
                [
                    CurveEditorKey::with_tangents(0.0, lo, 0.0, 0.0),
                    CurveEditorKey::with_tangents(1.0, hi, span * 2.0, 0.0),
                    zero,
                ],
                2,
            ),
            Self::EaseOut => (
                [
                    CurveEditorKey::with_tangents(0.0, lo, 0.0, span * 2.0),
                    CurveEditorKey::with_tangents(1.0, hi, 0.0, 0.0),
                    zero,
                ],
                2,
            ),
            Self::EaseInOut => (
                [
                    CurveEditorKey::with_tangents(0.0, lo, 0.0, 0.0),
                    CurveEditorKey::with_tangents(0.5, lo + span * 0.5, span * 1.5, span * 1.5),
                    CurveEditorKey::with_tangents(1.0, hi, 0.0, 0.0),
                ],
                3,
            ),
        }
    }

    /// Replaces `out` with sanitized keyframes spanning `[min_val, max_val]` for this preset.
    pub fn apply(self, min_val: f32, max_val: f32, out: &mut Vec<CurveEditorKey>) {
        let (buf, len) = self.keys_stack(min_val, max_val);
        out.clear();
        out.extend_from_slice(&buf[..len]);
    }
}

/// Persistent UI interaction state owned by the consumer for a [`super::CurveEditor`] instance.
///
/// Contains zero global state and can be stored directly inside panel or inspector state structs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CurveEditorState {
    /// Currently selected keyframe index inside the sorted `keys` slice.
    pub selected_key: Option<usize>,
    /// Keyframe index actively being dragged with pointer capture.
    pub dragging_key: Option<usize>,
    /// Whether the active drag actually moved the keyframe (prevents no-op click commits).
    pub(crate) dragging_dirty: bool,
}

impl CurveEditorState {
    /// Clears active selection and drag tracking indices.
    #[inline]
    pub fn reset_interaction(&mut self) {
        self.selected_key = None;
        self.dragging_key = None;
        self.dragging_dirty = false;
    }

    /// Clamps persisted indices safely after external key-list mutations.
    #[inline]
    pub fn clamp_to_len(&mut self, len: usize) {
        if len == 0 {
            self.reset_interaction();
            return;
        }
        if self.selected_key.is_some_and(|i| i >= len) {
            self.selected_key = None;
        }
        if self.dragging_key.is_some_and(|i| i >= len) {
            self.dragging_key = None;
            self.dragging_dirty = false;
        }
    }
}

/// Sanitizes every keyframe against `[min_val, max_val]` and sorts deterministically by `t`.
pub fn sanitize_and_sort_keys(keys: &mut [CurveEditorKey], min_val: f32, max_val: f32) {
    for key in keys.iter_mut() {
        *key = key.sanitized(min_val, max_val);
    }
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
}

/// Evaluates a sorted curve slice at normalized coordinate `t` with zero heap allocations.
///
/// Uses cubic Hermite interpolation when either adjacent key carries a non-zero tangent slope,
/// and linear interpolation otherwise. Returns `1.0_f32.clamp(min_val, max_val)` for empty slices
/// to align with runtime width curves (`1.0` default) while keeping values inside the plot range.
/// Hermite overshoot is clamped to `[min_val, max_val]` for bounded UI plotting.
#[must_use]
pub fn sample_curve(keys: &[CurveEditorKey], t: f32, min_val: f32, max_val: f32) -> f32 {
    let (lo, hi) = sanitize_range(min_val, max_val);
    let clamped_t = sanitize_unit(t, 0.0);
    let empty_default = if lo < 0.0 && hi > 0.0 {
        0.0
    } else {
        1.0_f32.clamp(lo, hi)
    };
    let Some(first) = keys.first() else {
        return empty_default;
    };
    let Some(last) = keys.last() else {
        return empty_default;
    };
    let first_s = first.sanitized(lo, hi);
    let last_s = last.sanitized(lo, hi);
    if keys.len() == 1 || clamped_t <= first_s.t {
        return first_s.value;
    }
    if clamped_t >= last_s.t {
        return last_s.value;
    }

    let idx = keys.partition_point(|k| k.sanitized(lo, hi).t <= clamped_t);
    if idx == 0 {
        return first_s.value;
    }
    if idx >= keys.len() {
        return last_s.value;
    }
    let k0 = keys[idx - 1].sanitized(lo, hi);
    let k1 = keys[idx].sanitized(lo, hi);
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
    sanitize_finite(sampled, k0.value).clamp(lo, hi)
}
