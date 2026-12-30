// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure coordinate mapping, hit-testing, and pointer event transitions for [`super::CurveEditor`].

use irisui_core::{Point, Rect, WidgetId, WidgetResponse};

use super::super::curve_gradient_common::{
    is_widget_drag_active, is_widget_drag_released, resolve_pointer_pos, sanitize_finite,
    sanitize_range, sanitize_unit, sort_and_track_index,
};
use super::model::{CurveEditorKey, CurveEditorState, sample_curve};
use crate::declarative::scope::core::UiScope;

/// Internal canvas plot padding in logical pixels keeping keyframe handles inside the frame.
pub(crate) const PLOT_PADDING: f32 = 8.0;

/// Resolves the inner plot rectangle inside `outer`, collapsing safely for tiny containers.
#[inline]
#[must_use]
pub(crate) fn plot_rect(outer: Rect) -> Rect {
    let pad_x = PLOT_PADDING.min((outer.width * 0.25).max(0.0));
    let pad_y = PLOT_PADDING.min((outer.height * 0.25).max(0.0));
    Rect::new(
        outer.x + pad_x,
        outer.y + pad_y,
        (outer.width - pad_x * 2.0).max(0.0),
        (outer.height - pad_y * 2.0).max(0.0),
    )
}

/// Projects normalized `(t, value)` into local or screen coordinates inside `plot`.
///
/// Handles zero-sized rects and non-finite inputs safely by returning `plot` origin.
#[inline]
#[must_use]
pub fn key_to_canvas(t: f32, value: f32, plot: Rect, min_val: f32, max_val: f32) -> Point {
    let (lo, hi) = sanitize_range(min_val, max_val);
    let nt = sanitize_unit(t, 0.0);
    let nv = (sanitize_finite(value, lo).clamp(lo, hi) - lo) / (hi - lo);
    Point::new(
        plot.x + nt * plot.width.max(0.0),
        plot.y + (1.0 - nv) * plot.height.max(0.0),
    )
}

/// Unprojects a screen/local pointer coordinate `pos` into clamped `(t, value)` coordinates.
///
/// Guards against zero-width/zero-height plots and non-finite coordinates without producing `NaN`.
#[inline]
#[must_use]
pub fn canvas_to_key(pos: Point, plot: Rect, min_val: f32, max_val: f32) -> (f32, f32) {
    let (lo, hi) = sanitize_range(min_val, max_val);
    let w = plot.width;
    let h = plot.height;
    let nt = if w > 1e-4 && pos.x.is_finite() {
        ((pos.x - plot.x) / w).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let nv = if h > 1e-4 && pos.y.is_finite() {
        (1.0 - (pos.y - plot.y) / h).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (nt, lo + nv * (hi - lo))
}

/// Returns the index of the nearest keyframe within `hit_radius` pixels of `pos`.
#[must_use]
pub fn hit_test_key(
    keys: &[CurveEditorKey],
    pos: Point,
    plot: Rect,
    min_val: f32,
    max_val: f32,
    hit_radius: f32,
) -> Option<usize> {
    if !pos.x.is_finite() || !pos.y.is_finite() {
        return None;
    }
    let radius = sanitize_finite(hit_radius, 8.0).max(1.0);
    let max_dist_sq = radius * radius;
    let mut best: Option<(usize, f32)> = None;
    for (idx, key) in keys.iter().enumerate() {
        let p = key_to_canvas(key.t, key.value, plot, min_val, max_val);
        let dx = pos.x - p.x;
        let dy = pos.y - p.y;
        let d_sq = dx * dx + dy * dy;
        if d_sq <= max_dist_sq && best.is_none_or(|(_, best_sq)| d_sq < best_sq) {
            best = Some((idx, d_sq));
        }
    }
    best.map(|(idx, _)| idx)
}

/// Descriptor carrying interaction parameters for one `CurveEditor` frame pass.
pub(crate) struct CurveInteractionParams {
    pub(crate) canvas_id: WidgetId,
    pub(crate) canvas_tag: u64,
    pub(crate) outer_rect: Rect,
    pub(crate) min_val: f32,
    pub(crate) max_val: f32,
    pub(crate) min_keys: usize,
    pub(crate) hit_radius: f32,
}

/// Outcome returned after applying pointer events to a curve's keyframes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CurveInteractionOutcome {
    pub(crate) changed: bool,
    pub(crate) committed: bool,
}

/// Processes click, double-click (insert), secondary-click (delete), drag, and release transitions.
pub(crate) fn process_curve_interaction(
    scope: &UiScope<'_>,
    resp: &WidgetResponse,
    params: &CurveInteractionParams,
    keys: &mut Vec<CurveEditorKey>,
    state: &mut CurveEditorState,
) -> CurveInteractionOutcome {
    let plot = plot_rect(params.outer_rect);
    let mut outcome = CurveInteractionOutcome::default();
    let pointer = resolve_pointer_pos(scope, resp, params.canvas_id, params.canvas_tag);

    // 1. Secondary click deletes the targeted key while honoring `min_keys`.
    if resp.secondary_clicked()
        && let Some(pos) = pointer
        && let Some(idx) = hit_test_key(
            keys,
            pos,
            plot,
            params.min_val,
            params.max_val,
            params.hit_radius,
        )
        && keys.len() > params.min_keys
    {
        keys.remove(idx);
        state.selected_key = None;
        state.dragging_key = None;
        state.dragging_dirty = false;
        outcome.changed = true;
        outcome.committed = true;
        return outcome;
    }

    // 2. Double-click inserts a new key at the pointer's `(t, value)` position.
    //    On Hermite curves, initialize tangents from a central finite difference to prevent kinks.
    if resp.double_clicked()
        && let Some(pos) = pointer
    {
        let (nt, nv) = canvas_to_key(pos, plot, params.min_val, params.max_val);
        let new_val = if hit_test_key(
            keys,
            pos,
            plot,
            params.min_val,
            params.max_val,
            params.hit_radius,
        )
        .is_some()
        {
            sample_curve(keys, nt, params.min_val, params.max_val)
        } else {
            nv
        };
        let has_hermite = keys
            .iter()
            .any(|k| k.in_tangent.abs() > 1e-5 || k.out_tangent.abs() > 1e-5);
        let new_key = if has_hermite && keys.len() >= 2 {
            let eps = 0.01_f32;
            let t0 = (nt - eps).max(0.0);
            let t1 = (nt + eps).min(1.0);
            let dt = t1 - t0;
            let slope = if dt > 1e-5 {
                (sample_curve(keys, t1, params.min_val, params.max_val)
                    - sample_curve(keys, t0, params.min_val, params.max_val))
                    / dt
            } else {
                0.0
            };
            CurveEditorKey::with_tangents(nt, new_val, slope, slope)
        } else {
            CurveEditorKey::new(nt, new_val)
        };
        keys.push(new_key.sanitized(params.min_val, params.max_val));
        let inserted_idx = keys.len() - 1;
        let tracked = sort_and_track_index(keys, Some(inserted_idx), |a, b| a.t.total_cmp(&b.t));
        state.selected_key = tracked;
        state.dragging_key = None;
        state.dragging_dirty = false;
        outcome.changed = true;
        outcome.committed = true;
        return outcome;
    }

    // 3. Primary click selects an existing key (or deselects empty area).
    if resp.clicked()
        && let Some(pos) = pointer
    {
        state.selected_key = hit_test_key(
            keys,
            pos,
            plot,
            params.min_val,
            params.max_val,
            params.hit_radius,
        );
    }

    // 4. Active left-button drag moves the captured key (auto-acquiring the nearest key on start).
    let active = is_widget_drag_active(scope, resp, params.canvas_id, params.canvas_tag);
    if active {
        if let Some(pos) = pointer {
            if state.dragging_key.is_none() {
                let hit = hit_test_key(
                    keys,
                    pos,
                    plot,
                    params.min_val,
                    params.max_val,
                    params.hit_radius,
                );
                state.dragging_key = hit;
                state.dragging_dirty = false;
                if hit.is_some() {
                    state.selected_key = hit;
                }
            }
            if let Some(drag_idx) = state.dragging_key.filter(|&i| i < keys.len()) {
                let (nt, nv) = canvas_to_key(pos, plot, params.min_val, params.max_val);
                let old = keys[drag_idx];
                if (old.t - nt).abs() > 1e-4 || (old.value - nv).abs() > 1e-4 {
                    keys[drag_idx] = CurveEditorKey {
                        t: nt,
                        value: nv,
                        in_tangent: old.in_tangent,
                        out_tangent: old.out_tangent,
                    }
                    .sanitized(params.min_val, params.max_val);
                    let new_idx =
                        sort_and_track_index(keys, Some(drag_idx), |a, b| a.t.total_cmp(&b.t));
                    state.dragging_key = new_idx;
                    state.selected_key = new_idx;
                    state.dragging_dirty = true;
                    outcome.changed = true;
                }
            }
        }
        if is_widget_drag_released(scope, resp, params.canvas_id, params.canvas_tag) {
            if state.dragging_dirty {
                outcome.committed = true;
            }
            state.dragging_key = None;
            state.dragging_dirty = false;
        }
    } else if state.dragging_key.is_some()
        || is_widget_drag_released(scope, resp, params.canvas_id, params.canvas_tag)
    {
        // Always release stuck drags when pointer is no longer active (plain click, lost release,
        // or pointer move clearing `frame_drag_released_*` in the same frame).
        if state.dragging_dirty {
            outcome.committed = true;
        }
        state.dragging_key = None;
        state.dragging_dirty = false;
    }

    outcome
}
