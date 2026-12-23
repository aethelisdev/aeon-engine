// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exact lossless `Anchors ↔ Corners` conversion math for [`UiElement`] (`U5.1b`).
//!
//! All conversions preserve [`UiElement::compute_rect_in_parent`] within `< 1e-4` logical pixels
//! and clamp malformed/zero/non-finite parent dimensions cleanly without `NaN` propagation.

use ae_plugin_api::{UiElement, UiRect};

/// Converts a [`UiElement`] into point-anchored corner offsets (`anchor_min == anchor_max`),
/// preserving its exact resolved bounding rectangle inside `parent`.
///
/// The collapsed point anchor sits at the midpoint of the element's current anchor box.
#[must_use]
pub fn anchors_to_corners(elem: &UiElement, parent: UiRect) -> UiElement {
    let mid_x = sanitize_unit(0.5 * (elem.anchor_min[0] + elem.anchor_max[0]), 0.0);
    let mid_y = sanitize_unit(0.5 * (elem.anchor_min[1] + elem.anchor_max[1]), 0.0);
    anchors_to_corners_at(elem, parent, [mid_x, mid_y])
}

/// Converts a [`UiElement`] into point-anchored corner offsets around explicit normalized
/// `point_anchor`, preserving its exact resolved rectangle inside `parent`.
#[must_use]
pub fn anchors_to_corners_at(
    elem: &UiElement,
    parent: UiRect,
    point_anchor: [f32; 2],
) -> UiElement {
    let rect = elem.compute_rect_in_parent(parent);
    let pw = sanitize_non_neg(parent.width());
    let ph = sanitize_non_neg(parent.height());
    let ax = sanitize_finite(point_anchor[0], 0.0);
    let ay = sanitize_finite(point_anchor[1], 0.0);
    let px = sanitize_finite(elem.pivot[0], 0.5);
    let py = sanitize_finite(elem.pivot[1], 0.5);
    let w = rect.width();
    let h = rect.height();
    let anchor_x = parent.min_x + ax * pw;
    let anchor_y = parent.min_y + ay * ph;
    UiElement {
        anchor_min: [ax, ay],
        anchor_max: [ax, ay],
        anchored_position: [
            rect.min_x + w * px - anchor_x,
            rect.min_y + h * py - anchor_y,
        ],
        size_delta: [w, h],
        pivot: [px, py],
        ..*elem
    }
}

/// Converts a [`UiElement`]'s current pixel corners into normalized parent anchors
/// (`anchored_position = [0, 0]`, `size_delta = [0, 0]`) while preserving visual bounds.
///
/// Returns `*elem` unchanged when `parent` has collapsed (`<= 1e-4`) width or height.
#[must_use]
pub fn corners_to_anchors(elem: &UiElement, parent: UiRect) -> UiElement {
    let pw = parent.width();
    let ph = parent.height();
    if !pw.is_finite() || !ph.is_finite() || pw <= 1e-4 || ph <= 1e-4 {
        return *elem;
    }
    let rect = elem.compute_rect_in_parent(parent);
    let min_x = (rect.min_x - parent.min_x) / pw;
    let min_y = (rect.min_y - parent.min_y) / ph;
    let max_x = (rect.max_x - parent.min_x) / pw;
    let max_y = (rect.max_y - parent.min_y) / ph;
    UiElement {
        anchor_min: [min_x, min_y],
        anchor_max: [max_x, max_y],
        anchored_position: [0.0, 0.0],
        size_delta: [0.0, 0.0],
        ..*elem
    }
}

/// Computes the absolute anchor reference box spanned by `[anchor_min..anchor_max]` in `parent`.
#[must_use]
pub(crate) fn compute_anchor_box(elem: &UiElement, parent: UiRect) -> UiRect {
    let pw = sanitize_non_neg(parent.width());
    let ph = sanitize_non_neg(parent.height());
    let ax0 = sanitize_finite(elem.anchor_min[0], 0.0);
    let ay0 = sanitize_finite(elem.anchor_min[1], 0.0);
    let ax1 = sanitize_finite(elem.anchor_max[0], ax0);
    let ay1 = sanitize_finite(elem.anchor_max[1], ay0);
    UiRect::new(
        parent.min_x + ax0 * pw,
        parent.min_y + ay0 * ph,
        parent.min_x + ax1 * pw,
        parent.min_y + ay1 * ph,
    )
}

/// Shifts a [`UiElement`]'s normalized `pivot` to `new_pivot` without moving its rendered
/// rectangle inside `parent`.
#[must_use]
pub fn set_pivot_keep_rect(elem: &UiElement, new_pivot: [f32; 2], parent: UiRect) -> UiElement {
    let old_px = sanitize_finite(elem.pivot[0], 0.5);
    let old_py = sanitize_finite(elem.pivot[1], 0.5);
    let new_px = sanitize_finite(new_pivot[0], old_px);
    let new_py = sanitize_finite(new_pivot[1], old_py);
    let rect = elem.compute_rect_in_parent(parent);
    let abox = compute_anchor_box(elem, parent);
    let sx = sanitize_finite(elem.size_delta[0], rect.width());
    let sy = sanitize_finite(elem.size_delta[1], rect.height());
    UiElement {
        pivot: [new_px, new_py],
        anchored_position: [
            rect.min_x - abox.min_x + sx * new_px,
            rect.min_y - abox.min_y + sy * new_py,
        ],
        ..*elem
    }
}

/// Shifts a [`UiElement`]'s resolved rectangle inside `parent` by `(dx, dy)` logical pixels
/// without altering its anchor box or dimensions.
#[must_use]
pub fn translate_element_by(elem: &UiElement, dx: f32, dy: f32) -> UiElement {
    UiElement {
        anchored_position: [
            sanitize_finite(elem.anchored_position[0], 0.0) + sanitize_finite(dx, 0.0),
            sanitize_finite(elem.anchored_position[1], 0.0) + sanitize_finite(dy, 0.0),
        ],
        ..*elem
    }
}

#[inline]
pub(crate) const fn sanitize_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

#[inline]
pub(crate) const fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

#[inline]
const fn sanitize_unit(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}
