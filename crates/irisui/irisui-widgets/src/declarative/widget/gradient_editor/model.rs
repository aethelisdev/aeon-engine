// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data model, sanitization, and linear RGBA sampling for [`super::GradientEditor`].
//!
//! Preserves HDR linear RGB values (`>= 0.0`) inside stops while clamping only display previews.

use super::super::curve_gradient_common::{sanitize_finite, sanitize_unit};

/// Single linear RGBA stop inside a [`super::GradientEditor`] ramp over `t ∈ [0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientEditorStop {
    /// Normalized horizontal position along the ramp in `[0.0, 1.0]`.
    pub t: f32,
    /// Linear RGBA color (`rgb >= 0.0` preserving HDR intensities, `a` clamped to `[0.0, 1.0]`).
    pub color: [f32; 4],
}

impl GradientEditorStop {
    /// Creates a gradient stop at normalized coordinate `t`.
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
        Self {
            t: sanitize_unit(self.t, 0.0),
            color: [
                if r < 0.0 { 0.0 } else { r },
                if g < 0.0 { 0.0 } else { g },
                if b < 0.0 { 0.0 } else { b },
                sanitize_unit(self.color[3], 1.0),
            ],
        }
    }
}

/// Persistent UI interaction state owned by the consumer for a [`super::GradientEditor`] instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GradientEditorState {
    /// Currently selected color stop index inside the sorted `stops` slice.
    pub selected_stop: Option<usize>,
    /// Stop index actively being dragged with pointer capture.
    pub dragging_stop: Option<usize>,
    /// Whether the active drag actually moved the stop (prevents no-op click commits).
    pub(crate) dragging_dirty: bool,
}

impl GradientEditorState {
    /// Clears active selection and drag tracking indices.
    #[inline]
    pub fn reset_interaction(&mut self) {
        self.selected_stop = None;
        self.dragging_stop = None;
        self.dragging_dirty = false;
    }

    /// Clamps persisted indices safely after external stop-list mutations.
    #[inline]
    pub fn clamp_to_len(&mut self, len: usize) {
        if len == 0 {
            self.reset_interaction();
            return;
        }
        if self.selected_stop.is_some_and(|i| i >= len) {
            self.selected_stop = None;
        }
        if self.dragging_stop.is_some_and(|i| i >= len) {
            self.dragging_stop = None;
            self.dragging_dirty = false;
        }
    }
}

/// Sanitizes every stop and sorts deterministically by `t`.
pub fn sanitize_and_sort_stops(stops: &mut [GradientEditorStop]) {
    for stop in stops.iter_mut() {
        *stop = stop.sanitized();
    }
    stops.sort_by(|a, b| a.t.total_cmp(&b.t));
}

/// Evaluates a sorted linear RGBA gradient slice at `t ∈ [0.0, 1.0]` with zero heap allocations.
///
/// Returns opaque white for empty slices, preserves HDR RGB channels, and handles duplicate `t`
/// coordinates and non-finite inputs safely.
#[must_use]
pub fn sample_gradient(stops: &[GradientEditorStop], t: f32) -> [f32; 4] {
    let clamped_t = sanitize_unit(t, 0.0);
    let Some(first) = stops.first() else {
        return [1.0, 1.0, 1.0, 1.0];
    };
    let Some(last) = stops.last() else {
        return [1.0, 1.0, 1.0, 1.0];
    };
    let first_s = first.sanitized();
    let last_s = last.sanitized();
    if stops.len() == 1 || clamped_t <= first_s.t {
        return first_s.color;
    }
    if clamped_t >= last_s.t {
        return last_s.color;
    }

    let idx = stops.partition_point(|s| s.sanitized().t <= clamped_t);
    if idx == 0 {
        return first_s.color;
    }
    if idx >= stops.len() {
        return last_s.color;
    }
    let s0 = stops[idx - 1].sanitized();
    let s1 = stops[idx].sanitized();
    let dt = s1.t - s0.t;
    if dt <= 1e-6 {
        return s0.color;
    }
    let u = (clamped_t - s0.t) / dt;
    [
        s0.color[0] + (s1.color[0] - s0.color[0]) * u,
        s0.color[1] + (s1.color[1] - s0.color[1]) * u,
        s0.color[2] + (s1.color[2] - s0.color[2]) * u,
        (s0.color[3] + (s1.color[3] - s0.color[3]) * u).clamp(0.0, 1.0),
    ]
}
