// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared finite-value clamping, pointer-state resolution, sRGB conversion, and zero-allocation
//! sort-index tracking helpers for [`super::curve_editor`] and [`super::gradient_editor`].

use std::cmp::Ordering;

use irisui_core::{Color, MouseButton, Point, Rect, Size, WidgetId, WidgetResponse};

use crate::declarative::scope::core::UiScope;
use crate::declarative::types::combine_seeds;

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
    sanitize_finite(value, fallback).max(min_extent)
}

/// Resolves a deterministic widget root tag, avoiding collisions between multiple untagged
/// sibling editors inside the same [`UiScope`].
///
/// Explicit `.tag(...)` always wins for stable retention across sibling reordering. When omitted,
/// hashes `name` combined with the parent container's current child count so two untagged editors
/// in the same scope never overwrite each other's `tag_rects` or preset buttons.
#[inline]
pub(crate) fn resolve_default_widget_tag(
    scope: &UiScope<'_>,
    name: &str,
    explicit_tag: Option<u64>,
) -> u64 {
    explicit_tag.unwrap_or_else(|| {
        let sibling_index = scope.tree.get(scope.parent).map_or(0, |n| n.children.len());
        combine_seeds(scope.tag_for(name), sibling_index as u64)
    })
}

/// Stably sorts `items` in-place via insertion sort with zero heap allocations while returning the
/// post-sort index of `tracked`.
///
/// Prevents dragging or selection handles from jumping onto a neighbor when a keyframe or stop is
/// dragged past another entry. Linear in the common nearly-sorted drag case.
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
    let mut pos = tracked.filter(|&i| i < len);
    for i in 1..len {
        let mut j = i;
        while j > 0 && cmp(&items[j], &items[j - 1]).is_lt() {
            items.swap(j, j - 1);
            if let Some(t) = pos {
                if t == j {
                    pos = Some(j - 1);
                } else if t == j - 1 {
                    pos = Some(j);
                }
            }
            j -= 1;
        }
    }
    pos
}

/// Resolves the best available screen-space rectangle for an interactive canvas widget.
///
/// Prefers the retained `tag_rect`, then a non-empty `computed_rect`, and falls back to the
/// parent scope's screen origin combined with `fallback_size` before layout runs. Note that the
/// pre-layout fallback does not account for uncomputed sibling offsets.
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

/// Returns `true` only while the primary (left) pointer button is actively dragging or pressing
/// `node_id`/`tag`. Secondary and middle button holds never initiate drag edits.
#[inline]
pub(crate) fn is_widget_drag_active(
    scope: &UiScope<'_>,
    resp: &WidgetResponse,
    node_id: WidgetId,
    tag: u64,
) -> bool {
    let es = &scope.tree.event_state;
    if matches!(
        es.pressed_button,
        Some(MouseButton::Right | MouseButton::Middle)
    ) {
        return false;
    }
    let captured =
        es.pointer_capture == Some(node_id) || (tag != 0 && es.pointer_capture_tag == Some(tag));
    let left_pressed = scope.is_pressed(node_id) && es.pressed_button == Some(MouseButton::Left);
    resp.dragged() || captured || left_pressed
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

/// Resolves the most relevant finite pointer screen coordinate for `node_id`/`tag`.
///
/// Prefers live `last_pointer_pos` over stale `frame_clicked_pos` only while this widget itself
/// holds pointer capture or press state so unrelated captures never hijack pointer resolution.
#[inline]
pub(crate) fn resolve_pointer_pos(
    scope: &UiScope<'_>,
    resp: &WidgetResponse,
    node_id: WidgetId,
    tag: u64,
) -> Option<Point> {
    let es = &scope.tree.event_state;
    let owns_pointer = es.pointer_capture == Some(node_id)
        || (tag != 0 && es.pointer_capture_tag == Some(tag))
        || es.pressed == Some(node_id)
        || (tag != 0 && es.pressed_tag == Some(tag));
    let preferred = if owns_pointer {
        es.last_pointer_pos
            .or(resp.pointer_pos)
            .or(es.frame_clicked_pos)
    } else {
        resp.pointer_pos
            .or(es.last_pointer_pos)
            .or(es.frame_clicked_pos)
    };
    preferred.filter(|p| p.x.is_finite() && p.y.is_finite())
}

/// Clamps linear RGB values into `[0.0, 1.0]` and encodes them as sRGB for `irisui-wgpu` display.
///
/// `QuadInstance::from_style` decodes `Color` values from sRGB back to linear space during GPU
/// upload; skipping `.to_srgb()` would apply double-gamma darkening to linear gradient stops.
/// Alpha remains linear.
#[inline]
#[must_use]
pub(crate) fn linear_rgba_to_display_color(rgba: [f32; 4]) -> Color {
    Color::rgba(
        sanitize_unit(rgba[0], 1.0),
        sanitize_unit(rgba[1], 1.0),
        sanitize_unit(rgba[2], 1.0),
        sanitize_unit(rgba[3], 1.0),
    )
    .to_srgb()
}
