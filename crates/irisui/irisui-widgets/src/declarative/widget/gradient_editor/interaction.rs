// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Horizontal coordinate mapping, stop hit-testing, and pointer event transitions for [`super::GradientEditor`].

use irisui_core::{Point, Rect, WidgetId, WidgetResponse};

use super::super::curve_gradient_common::{
    is_widget_drag_active, is_widget_drag_released, resolve_pointer_pos, sanitize_finite,
    sanitize_unit, sort_and_track_index,
};
use super::model::{GradientEditorState, GradientEditorStop, sample_gradient};
use crate::declarative::scope::core::UiScope;

/// Horizontal padding keeping edge stop marker tabs fully inside the widget frame.
pub(crate) const BAR_PAD_X: f32 = 6.0;

/// Resolves the padded horizontal ramp rectangle inside `outer`.
#[inline]
#[must_use]
pub(crate) fn ramp_rect(outer: Rect) -> Rect {
    let pad_x = BAR_PAD_X.min((outer.width * 0.2).max(0.0));
    Rect::new(
        outer.x + pad_x,
        outer.y,
        (outer.width - pad_x * 2.0).max(0.0),
        outer.height.max(0.0),
    )
}

/// Maps normalized gradient position `t ∈ [0.0, 1.0]` to an X coordinate along `bar`.
#[inline]
#[must_use]
pub fn stop_t_to_x(t: f32, bar: Rect) -> f32 {
    bar.x + sanitize_unit(t, 0.0) * bar.width.max(0.0)
}

/// Maps pointer coordinate `x` to a clamped normalized gradient position in `[0.0, 1.0]`.
///
/// Guards against zero-width bars and non-finite coordinates without producing `NaN`.
#[inline]
#[must_use]
pub fn x_to_stop_t(x: f32, bar: Rect) -> f32 {
    if bar.width > 1e-4 && x.is_finite() {
        ((x - bar.x) / bar.width).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Returns the index of the nearest stop handle within `hit_radius` horizontal pixels of `pos`
/// and inside the vertical bounds of `bar` expanded by `hit_radius` (when `bar.height > 0.0`).
#[must_use]
pub fn hit_test_stop(
    stops: &[GradientEditorStop],
    pos: Point,
    bar: Rect,
    hit_radius: f32,
) -> Option<usize> {
    if !pos.x.is_finite() || !pos.y.is_finite() {
        return None;
    }
    let radius = sanitize_finite(hit_radius, 9.0).max(1.0);
    if bar.height > 0.0 && (pos.y < bar.y - radius || pos.y > bar.y + bar.height + radius) {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for (idx, stop) in stops.iter().enumerate() {
        let dx = (pos.x - stop_t_to_x(stop.t, bar)).abs();
        if dx <= radius && best.is_none_or(|(_, best_dx)| dx < best_dx) {
            best = Some((idx, dx));
        }
    }
    best.map(|(idx, _)| idx)
}

/// Interaction parameters for one [`super::GradientEditor`] frame pass.
pub(crate) struct GradientInteractionParams {
    pub(crate) widget_id: WidgetId,
    pub(crate) widget_tag: u64,
    pub(crate) outer_rect: Rect,
    pub(crate) min_stops: usize,
    pub(crate) hit_radius: f32,
}

/// Outcome returned after applying pointer events to a gradient stop list.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GradientInteractionOutcome {
    pub(crate) changed: bool,
    pub(crate) committed: bool,
}

/// Handles click-to-select/add, drag-to-reposition, secondary-click delete, and release commit.
///
/// Clicking directly over an existing stop selects it; clicking an empty position on the strip
/// inserts a new stop initialized to the live sampled RGBA color at that position. Double-clicks
/// are intentionally treated as normal primary clicks (first click adds/selects, second selects).
pub(crate) fn process_gradient_interaction(
    scope: &UiScope<'_>,
    resp: &WidgetResponse,
    params: &GradientInteractionParams,
    stops: &mut Vec<GradientEditorStop>,
    state: &mut GradientEditorState,
) -> GradientInteractionOutcome {
    let bar = ramp_rect(params.outer_rect);
    let mut outcome = GradientInteractionOutcome::default();
    let pointer = resolve_pointer_pos(scope, resp, params.widget_id, params.widget_tag);

    // 1. Secondary click deletes the targeted stop while respecting `min_stops`.
    if resp.secondary_clicked()
        && let Some(pos) = pointer
        && let Some(idx) = hit_test_stop(stops, pos, bar, params.hit_radius)
        && stops.len() > params.min_stops
    {
        stops.remove(idx);
        state.selected_stop = None;
        state.dragging_stop = None;
        state.dragging_dirty = false;
        outcome.changed = true;
        outcome.committed = true;
        return outcome;
    }

    // 2. Primary click selects an existing stop, or inserts a new sampled stop on the empty strip.
    if resp.clicked()
        && let Some(pos) = pointer
    {
        if let Some(hit) = hit_test_stop(stops, pos, bar, params.hit_radius) {
            state.selected_stop = Some(hit);
        } else {
            let nt = x_to_stop_t(pos.x, bar);
            let sampled = sample_gradient(stops, nt);
            stops.push(GradientEditorStop::new(nt, sampled).sanitized());
            let inserted_idx = stops.len() - 1;
            let tracked =
                sort_and_track_index(stops, Some(inserted_idx), |a, b| a.t.total_cmp(&b.t));
            state.selected_stop = tracked;
            state.dragging_stop = None;
            state.dragging_dirty = false;
            outcome.changed = true;
            outcome.committed = true;
        }
    }

    // 3. Active left-button drag moves the captured stop horizontally across resorts.
    let active = is_widget_drag_active(scope, resp, params.widget_id, params.widget_tag);
    if active {
        if let Some(pos) = pointer {
            if state.dragging_stop.is_none() {
                let hit = hit_test_stop(stops, pos, bar, params.hit_radius);
                state.dragging_stop = hit;
                state.dragging_dirty = false;
                if hit.is_some() {
                    state.selected_stop = hit;
                }
            }
            if let Some(drag_idx) = state.dragging_stop.filter(|&i| i < stops.len()) {
                let nt = x_to_stop_t(pos.x, bar);
                let old = stops[drag_idx];
                if (old.t - nt).abs() > 1e-4 {
                    stops[drag_idx] = GradientEditorStop::new(nt, old.color).sanitized();
                    let new_idx =
                        sort_and_track_index(stops, Some(drag_idx), |a, b| a.t.total_cmp(&b.t));
                    state.dragging_stop = new_idx;
                    state.selected_stop = new_idx;
                    state.dragging_dirty = true;
                    outcome.changed = true;
                }
            }
        }
        if is_widget_drag_released(scope, resp, params.widget_id, params.widget_tag) {
            if state.dragging_dirty {
                outcome.committed = true;
            }
            state.dragging_stop = None;
            state.dragging_dirty = false;
        }
    } else if state.dragging_stop.is_some()
        || is_widget_drag_released(scope, resp, params.widget_id, params.widget_tag)
    {
        // Clear stuck drag state on plain click release, outside release, or missed release event.
        if state.dragging_dirty {
            outcome.committed = true;
        }
        state.dragging_stop = None;
        state.dragging_dirty = false;
    }

    outcome
}
