// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-selection alignment/distribution, 8-point resize handle geometry, and rotation snapping
//! math for the Aeon UI Designer.

use crate::anchors::{compute_anchor_box, sanitize_finite, sanitize_non_neg, translate_element_by};
use ae_ecs::Entity;
use ae_plugin_api::{UiElement, UiRect};

/// Alignment direction applied across multiple selected [`UiElement`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAlignOp {
    /// Align left edges (`min_x`) to the leftmost bound.
    Left,
    /// Align horizontal centers to the group bounding-box center.
    CenterH,
    /// Align right edges (`max_x`) to the rightmost bound.
    Right,
    /// Align top edges (`min_y`) to the topmost bound.
    Top,
    /// Align vertical centers to the group bounding-box center.
    CenterV,
    /// Align bottom edges (`max_y`) to the bottommost bound.
    Bottom,
}

/// Even spacing distribution axis applied across three or more selected [`UiElement`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDistributeOp {
    /// Evenly distribute horizontal gaps between sorted elements, pinning outer edges.
    Horizontal,
    /// Evenly distribute vertical gaps between sorted elements, pinning outer edges.
    Vertical,
}

/// Eight perimeter resize handles surrounding a selected [`UiElement`] box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiResizeHandle {
    TopLeft,
    TopCenter,
    TopRight,
    MiddleLeft,
    MiddleRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl UiResizeHandle {
    /// Canonical list of all eight perimeter resize handles.
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::MiddleLeft,
        Self::MiddleRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    /// Computes canvas-space centers for all eight resize handles surrounding `rect`.
    #[must_use]
    pub fn positions(rect: UiRect) -> [(Self, [f32; 2]); 8] {
        let cx = 0.5 * (rect.min_x + rect.max_x);
        let cy = 0.5 * (rect.min_y + rect.max_y);
        [
            (Self::TopLeft, [rect.min_x, rect.min_y]),
            (Self::TopCenter, [cx, rect.min_y]),
            (Self::TopRight, [rect.max_x, rect.min_y]),
            (Self::MiddleLeft, [rect.min_x, cy]),
            (Self::MiddleRight, [rect.max_x, cy]),
            (Self::BottomLeft, [rect.min_x, rect.max_y]),
            (Self::BottomCenter, [cx, rect.max_y]),
            (Self::BottomRight, [rect.max_x, rect.max_y]),
        ]
    }
}

/// Computes updated [`UiElement`] transforms aligning `items` along `op` inside `parent`.
///
/// Returns an empty vector when fewer than two items are provided.
#[must_use]
pub fn compute_align_updates(
    items: &[(Entity, UiElement)],
    op: UiAlignOp,
    parent: UiRect,
) -> Vec<(Entity, UiElement)> {
    if items.len() < 2 {
        return Vec::new();
    }
    let rects: Vec<UiRect> = items
        .iter()
        .map(|(_, el)| el.compute_rect_in_parent(parent))
        .collect();
    let min_x = rects.iter().map(|r| r.min_x).fold(f32::INFINITY, f32::min);
    let max_x = rects
        .iter()
        .map(|r| r.max_x)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = rects.iter().map(|r| r.min_y).fold(f32::INFINITY, f32::min);
    let max_y = rects
        .iter()
        .map(|r| r.max_y)
        .fold(f32::NEG_INFINITY, f32::max);
    let center_x = 0.5 * (min_x + max_x);
    let center_y = 0.5 * (min_y + max_y);

    items
        .iter()
        .zip(rects.iter())
        .map(|(&(ent, el), &r)| {
            let (dx, dy) = match op {
                UiAlignOp::Left => (min_x - r.min_x, 0.0),
                UiAlignOp::CenterH => (center_x - 0.5 * (r.min_x + r.max_x), 0.0),
                UiAlignOp::Right => (max_x - r.max_x, 0.0),
                UiAlignOp::Top => (0.0, min_y - r.min_y),
                UiAlignOp::CenterV => (0.0, center_y - 0.5 * (r.min_y + r.max_y)),
                UiAlignOp::Bottom => (0.0, max_y - r.max_y),
            };
            (ent, translate_element_by(&el, dx, dy))
        })
        .collect()
}

/// Evenly distributes interior gaps across three or more `items` along `op`, preserving the
/// outermost pair's bounds. Returns an empty vector when `items.len() < 3`.
#[must_use]
pub fn compute_distribute_updates(
    items: &[(Entity, UiElement)],
    op: UiDistributeOp,
    parent: UiRect,
) -> Vec<(Entity, UiElement)> {
    if items.len() < 3 {
        return Vec::new();
    }
    let mut entries: Vec<(Entity, UiElement, UiRect)> = items
        .iter()
        .map(|&(ent, el)| (ent, el, el.compute_rect_in_parent(parent)))
        .collect();
    let vertical = matches!(op, UiDistributeOp::Vertical);
    entries.sort_by(|a, b| {
        if vertical {
            a.2.min_y.total_cmp(&b.2.min_y)
        } else {
            a.2.min_x.total_cmp(&b.2.min_x)
        }
    });
    let axis_min = |r: UiRect| if vertical { r.min_y } else { r.min_x };
    let axis_max = |r: UiRect| if vertical { r.max_y } else { r.max_x };
    let axis_len = |r: UiRect| if vertical { r.height() } else { r.width() };
    let total_len: f32 = entries.iter().map(|e| axis_len(e.2)).sum();
    let span = axis_max(entries[entries.len() - 1].2) - axis_min(entries[0].2);
    let gap = (span - total_len) / ((entries.len() - 1) as f32);
    let mut cursor = axis_min(entries[0].2);
    entries
        .into_iter()
        .map(|(ent, el, r)| {
            let d = cursor - axis_min(r);
            cursor += axis_len(r) + gap;
            let (dx, dy) = if vertical { (0.0, d) } else { (d, 0.0) };
            (ent, translate_element_by(&el, dx, dy))
        })
        .collect()
}

/// Computes the tight union bounding rectangle enclosing all `items` inside `parent`.
///
/// Returns `None` when `items` is empty or contains no finite bounds.
#[must_use]
pub fn compute_group_bounds(items: &[(Entity, UiElement)], parent: UiRect) -> Option<UiRect> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut found = false;
    for (_, el) in items {
        let r = el.compute_rect_in_parent(parent);
        if r.min_x.is_finite() && r.min_y.is_finite() && r.max_x.is_finite() && r.max_y.is_finite()
        {
            min_x = min_x.min(r.min_x);
            min_y = min_y.min(r.min_y);
            max_x = max_x.max(r.max_x);
            max_y = max_y.max(r.max_y);
            found = true;
        }
    }
    found.then_some(UiRect::new(min_x, min_y, max_x, max_y))
}

/// Returns `(moves_x, moves_y)` indicating which axes a resize handle actively displaces.
#[inline]
#[must_use]
pub const fn resize_handle_axes(handle: UiResizeHandle) -> (bool, bool) {
    let moves_x = matches!(
        handle,
        UiResizeHandle::TopLeft
            | UiResizeHandle::MiddleLeft
            | UiResizeHandle::BottomLeft
            | UiResizeHandle::TopRight
            | UiResizeHandle::MiddleRight
            | UiResizeHandle::BottomRight
    );
    let moves_y = matches!(
        handle,
        UiResizeHandle::TopLeft
            | UiResizeHandle::TopCenter
            | UiResizeHandle::TopRight
            | UiResizeHandle::BottomLeft
            | UiResizeHandle::BottomCenter
            | UiResizeHandle::BottomRight
    );
    (moves_x, moves_y)
}

/// Returns the updated rectangle after dragging `handle` by `delta` while pinning the opposite
/// edges and enforcing `min_size`.
#[must_use]
pub fn compute_resized_rect(
    rect: UiRect,
    handle: UiResizeHandle,
    delta: [f32; 2],
    min_size: [f32; 2],
) -> UiRect {
    let dx = sanitize_finite(delta[0], 0.0);
    let dy = sanitize_finite(delta[1], 0.0);
    let min_w = sanitize_non_neg(min_size[0]);
    let min_h = sanitize_non_neg(min_size[1]);

    let (mut min_x, mut min_y, mut max_x, mut max_y) =
        (rect.min_x, rect.min_y, rect.max_x, rect.max_y);
    match handle {
        UiResizeHandle::TopLeft | UiResizeHandle::MiddleLeft | UiResizeHandle::BottomLeft => {
            min_x = (min_x + dx).min(max_x - min_w);
        }
        UiResizeHandle::TopRight | UiResizeHandle::MiddleRight | UiResizeHandle::BottomRight => {
            max_x = (max_x + dx).max(min_x + min_w);
        }
        UiResizeHandle::TopCenter | UiResizeHandle::BottomCenter => {}
    }
    match handle {
        UiResizeHandle::TopLeft | UiResizeHandle::TopCenter | UiResizeHandle::TopRight => {
            min_y = (min_y + dy).min(max_y - min_h);
        }
        UiResizeHandle::BottomLeft | UiResizeHandle::BottomCenter | UiResizeHandle::BottomRight => {
            max_y = (max_y + dy).max(min_y + min_h);
        }
        UiResizeHandle::MiddleLeft | UiResizeHandle::MiddleRight => {}
    }
    UiRect::new(min_x, min_y, max_x, max_y)
}

fn element_from_rect(elem: &UiElement, target: UiRect, parent: UiRect) -> UiElement {
    let abox = compute_anchor_box(elem, parent);
    let px = sanitize_finite(elem.pivot[0], 0.5);
    let py = sanitize_finite(elem.pivot[1], 0.5);
    let new_sx = (target.max_x - target.min_x) - abox.width();
    let new_sy = (target.max_y - target.min_y) - abox.height();
    UiElement {
        anchored_position: [
            target.min_x - abox.min_x + new_sx * px,
            target.min_y - abox.min_y + new_sy * py,
        ],
        size_delta: [new_sx, new_sy],
        ..*elem
    }
}

/// Applies a perimeter resize handle drag `(dx, dy)` to `elem` while keeping the opposite edge
/// pinned and clamping dimensions to `min_size`.
#[must_use]
pub fn apply_resize_handle_delta(
    elem: &UiElement,
    handle: UiResizeHandle,
    delta: [f32; 2],
    parent: UiRect,
    min_size: [f32; 2],
) -> UiElement {
    let target = compute_resized_rect(elem.compute_rect_in_parent(parent), handle, delta, min_size);
    element_from_rect(elem, target, parent)
}

/// Proportionally resizes every element inside `initial_items` from `initial_group_rect` to the
/// handle-resized bounding box while preserving each element's anchors and pivot.
///
/// Returns an empty vector when `initial_group_rect` has collapsed (`<= 1e-4`) or non-finite span.
#[must_use]
pub fn apply_group_resize_delta(
    initial_group_rect: UiRect,
    initial_items: &[(Entity, UiElement)],
    handle: UiResizeHandle,
    delta: [f32; 2],
    parent: UiRect,
    min_size: [f32; 2],
) -> Vec<(Entity, UiElement)> {
    let old_w = initial_group_rect.width();
    let old_h = initial_group_rect.height();
    if initial_items.is_empty()
        || !old_w.is_finite()
        || !old_h.is_finite()
        || old_w <= 1e-4
        || old_h <= 1e-4
    {
        return Vec::new();
    }
    let next_group = compute_resized_rect(initial_group_rect, handle, delta, min_size);
    let sx = next_group.width() / old_w;
    let sy = next_group.height() / old_h;
    initial_items
        .iter()
        .map(|&(ent, el)| {
            let r = el.compute_rect_in_parent(parent);
            let mapped = UiRect::new(
                next_group.min_x + (r.min_x - initial_group_rect.min_x) * sx,
                next_group.min_y + (r.min_y - initial_group_rect.min_y) * sy,
                next_group.min_x + (r.max_x - initial_group_rect.min_x) * sx,
                next_group.min_y + (r.max_y - initial_group_rect.min_y) * sy,
            );
            (ent, element_from_rect(&el, mapped, parent))
        })
        .collect()
}

/// Applies an angular drag delta to `current_deg`, optionally snapping to `snap_deg` increments
/// and normalizing into `[-180.0, 180.0]`.
#[must_use]
pub fn rotate_deg_delta(current_deg: f32, delta_deg: f32, snap_deg: Option<f32>) -> f32 {
    let raw = sanitize_finite(current_deg, 0.0) + sanitize_finite(delta_deg, 0.0);
    let snapped = match snap_deg.filter(|s| s.is_finite() && *s > 1e-4) {
        Some(step) => (raw / step).round() * step,
        None => raw,
    };
    let wrapped = (snapped + 180.0).rem_euclid(360.0) - 180.0;
    if wrapped == -180.0 && snapped > 0.0 {
        180.0
    } else {
        wrapped
    }
}
