// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared finite-value clamping, pointer-state resolution, and sort-index tracking helpers
//! for [`super::curve_editor`] and [`super::gradient_editor`].

use std::cmp::Ordering;

use irisui_core::{Point, Rect, Size, WidgetId, WidgetResponse};

use crate::declarative::scope::core::UiScope;

/// Replaces non-finite floats with `fallback`.
#[inline]
#[must_use]
pub(crate) const fn sanitize_finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Sanitizes `value` and clamps it into `[0.0, 1.0]`.
#[inline]
#[must_use]
pub(crate) const fn sanitize_unit(value: f32, fallback: f32) -> f32 {
    let v = sanitize_finite(value, fallback);
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

/// Normalizes a value range `(min_val, max_val)` so both bounds are finite and `max_val > min_val`.
///
/// If bounds are inverted, equal, or non-finite, falls back to `[0.0, 1.0]` (or expands equal finite
/// bounds by `+1.0`).
#[inline]
#[must_use]
pub(crate) fn sanitize_range(min_val: f32, max_val: f32) -> (f32, f32) {
    let lo = sanitize_finite(min_val, 0.0);
    let hi = sanitize_finite(max_val, 1.0);
    if hi > lo + 1e-6 {
        (lo, hi)
    } else if (hi - lo).abs() <= 1e-6 {
        (lo, lo + 1.0)
    } else {
        (hi, lo)
    }
}

/// Sanitizes a requested logical widget dimension against non-finite inputs and a minimum floor.
#[inline]
#[must_use]
pub(crate) fn sanitize_extent(value: f32, min_extent: f32, fallback: f32) -> f32 {
    let v = sanitize_finite(value, fallback);
    v.max(min_extent)
}

/// Sorts `items` deterministically using `cmp` while returning the post-sort index of `tracked`.
///
/// Prevents dragging or selection handles from jumping onto a neighbor when a keyframe or stop is
/// dragged past another entry.
pub(crate) fn sort_and_track_index<T, F>(
    items: &mut [T],
    tracked: Option<usize>,
    cmp: F,
) -> Option<usize>
where
    F: Fn(&T, &T) -> Ordering,
{
    let len = items.len();
    if len == 0 {
        return None;
    }
    if let Some(target) = tracked.filter(|&i| i < len) {
        let mut order: Vec<usize> = (0..len).collect();
        order.sort_by(|&a, &b| cmp(&items[a], &items[b]).then_with(|| a.cmp(&b)));
        let new_pos = order.iter().position(|&orig| orig == target);
        // Apply permutation in-place via swaps to avoid cloning `T`.
        let mut current: Vec<usize> = (0..len).collect();
        let mut inv: Vec<usize> = (0..len).collect();
        for dst in 0..len {
            let wanted = order[dst];
            let src = inv[wanted];
            if src != dst {
                items.swap(dst, src);
                let displaced = current[dst];
                current.swap(dst, src);
                inv[wanted] = dst;
                inv[displaced] = src;
            }
        }
        new_pos
    } else {
        items.sort_by(cmp);
        None
    }
}

/// Resolves the best available screen-space rectangle for an interactive canvas widget.
///
/// Prefers the retained `tag_rect`, then a non-empty `computed_rect`, and falls back to the
/// parent scope's screen origin combined with `fallback_size` on first-frame or headless test passes.
pub(crate) fn resolve_canvas_rect(
    scope: &UiScope<'_>,
    node_id: WidgetId,
    tag: u64,
    fallback_size: Size,
) -> Rect {
    scope
        .tree
        .tag_rect(tag)
        .filter(|r| r.width > 0.0 && r.height > 0.0)
        .or_else(|| {
            scope
                .tree
                .get(node_id)
                .map(|n| n.computed_rect)
                .filter(|r| r.width > 0.0 && r.height > 0.0)
        })
        .unwrap_or_else(|| {
            let origin = scope.parent_screen_origin();
            Rect::new(
                origin.x,
                origin.y,
                fallback_size.width.max(0.0),
                fallback_size.height.max(0.0),
            )
        })
}

/// Returns `true` while the pointer is actively dragging, pressing, or capturing `node_id`/`tag`.
#[inline]
pub(crate) fn is_widget_drag_active(
    scope: &UiScope<'_>,
    resp: &WidgetResponse,
    node_id: WidgetId,
    tag: u64,
) -> bool {
    let es = &scope.tree.event_state;
    resp.dragged()
        || scope.is_pressed(node_id)
        || es.pointer_capture == Some(node_id)
        || (tag != 0 && es.pointer_capture_tag == Some(tag))
}

/// Returns `true` if a drag gesture bound to `node_id` or `tag` ended during this frame.
#[inline]
pub(crate) fn is_widget_drag_released(
    scope: &UiScope<'_>,
    resp: &WidgetResponse,
    node_id: WidgetId,
    tag: u64,
) -> bool {
    let es = &scope.tree.event_state;
    resp.drag_released()
        || es.frame_drag_released_id == Some(node_id)
        || (tag != 0 && es.frame_drag_released_tag == Some(tag))
}

/// Resolves the most relevant pointer screen coordinate for the active frame interaction.
#[inline]
pub(crate) fn resolve_pointer_pos(scope: &UiScope<'_>, resp: &WidgetResponse) -> Option<Point> {
    let es = &scope.tree.event_state;
    resp.pointer_pos
        .or(es.last_pointer_pos)
        .or(es.frame_clicked_pos)
        .filter(|p| p.x.is_finite() && p.y.is_finite())
}

/// Clamps linear RGB values into `[0.0, 1.0]` for LDR UI swatch display without mutating source HDR data.
#[inline]
#[must_use]
pub(crate) fn linear_rgba_to_display_color(rgba: [f32; 4]) -> irisui_core::Color {
    irisui_core::Color::rgba(
        sanitize_unit(rgba[0], 1.0),
        sanitize_unit(rgba[1], 1.0),
        sanitize_unit(rgba[2], 1.0),
        sanitize_unit(rgba[3], 1.0),
    )
}
