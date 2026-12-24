// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Zoom-adaptive ruler ticks, magnetic smart snapping guides, and `Alt` distance measurement
//! arrows for the Aeon UI Designer.

use crate::anchors::sanitize_finite;
use crate::layout_ops::{UiResizeHandle, resize_handle_axes};
use ae_plugin_api::UiRect;

/// Orientation axis for a magnetic alignment guide line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapAxis {
    /// Vertical guide line locking horizontal X coordinates.
    VerticalX,
    /// Horizontal guide line locking vertical Y coordinates.
    HorizontalY,
}

/// Visual guide segment emitted when smart snapping locks onto an edge or center line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapGuideLine {
    /// Axis orientation (`VerticalX` snaps X; `HorizontalY` snaps Y).
    pub axis: SnapAxis,
    /// Constant coordinate along the snapped axis in canvas pixels.
    pub pos_px: f32,
    /// Span start along the orthogonal axis in canvas pixels.
    pub from_px: f32,
    /// Span end along the orthogonal axis in canvas pixels.
    pub to_px: f32,
}

/// Output of [`compute_smart_snap`] containing the snapped rectangle, applied delta, and guides.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapResult {
    /// Resulting rectangle after magnetic snapping.
    pub adjusted_rect: UiRect,
    /// Applied `[dx, dy]` displacement relative to the input rectangle.
    pub delta: [f32; 2],
    /// Visual snap guide lines active on X and/or Y axes.
    pub guides: Vec<SnapGuideLine>,
}

/// Single graduated tick mark along a horizontal or vertical UI Designer ruler bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RulerTick {
    /// Virtual canvas coordinate along the ruler axis.
    pub position_px: f32,
    /// `true` for labeled major divisions, `false` for minor subdivisions.
    pub is_major: bool,
    /// Rounded integer pixel label value matching `position_px`.
    pub label_value: i32,
}

/// Distance measurement arrow emitted while holding `Alt` between a selected element and target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasureArrow {
    /// Arrow start point in virtual canvas coordinates.
    pub start: [f32; 2],
    /// Arrow end point in virtual canvas coordinates.
    pub end: [f32; 2],
    /// Non-negative measured pixel span (`>= 0.0`).
    pub distance_px: f32,
    /// `true` for vertical Y measurement, `false` for horizontal X measurement.
    pub vertical: bool,
}

/// Computes zoom-adaptive ruler ticks covering `[0.0..=length_px]` without cluttering at low zoom.
///
/// Returns an empty vector cleanly on non-finite or non-positive `length_px` / `zoom`.
#[must_use]
pub fn compute_ruler_ticks(length_px: f32, zoom: f32) -> Vec<RulerTick> {
    if !length_px.is_finite() || length_px <= 0.0 || !zoom.is_finite() || zoom <= 1e-4 {
        return Vec::new();
    }
    let major_step = select_ruler_major_step(zoom);
    let minor_step = major_step * 0.2;
    let total_steps = ((length_px / minor_step).ceil() as usize).min(2000);
    let mut ticks = Vec::with_capacity(total_steps + 1);
    for idx in 0..=total_steps {
        let pos = (idx as f32) * minor_step;
        if pos > length_px + 1e-3 {
            break;
        }
        ticks.push(RulerTick {
            position_px: pos,
            is_major: idx % 5 == 0,
            label_value: pos.round() as i32,
        });
    }
    ticks
}

const fn select_ruler_major_step(zoom: f32) -> f32 {
    if zoom < 0.35 {
        500.0
    } else if zoom < 0.7 {
        200.0
    } else if zoom < 1.5 {
        100.0
    } else if zoom < 3.0 {
        50.0
    } else {
        25.0
    }
}

/// Evaluates magnetic smart snapping of `moving` against `parent`, `siblings`, and optional grid.
///
/// Checks `[min, center, max]` edges independently on X and Y axes and emits matching guide lines
/// when the closest candidate falls within `threshold_px`.
#[must_use]
pub fn compute_smart_snap(
    moving: UiRect,
    parent: UiRect,
    siblings: &[UiRect],
    threshold_px: f32,
    grid_step: Option<f32>,
) -> SnapResult {
    let thresh = if threshold_px.is_finite() && threshold_px > 0.0 {
        threshold_px
    } else {
        return SnapResult {
            adjusted_rect: moving,
            delta: [0.0, 0.0],
            guides: Vec::new(),
        };
    };

    let mut guides = Vec::new();
    let dx = find_axis_snap(
        moving,
        parent,
        siblings,
        SnapAxis::VerticalX,
        thresh,
        grid_step,
        &mut guides,
    );
    let dy = find_axis_snap(
        UiRect::new(
            moving.min_x + dx,
            moving.min_y,
            moving.max_x + dx,
            moving.max_y,
        ),
        parent,
        siblings,
        SnapAxis::HorizontalY,
        thresh,
        grid_step,
        &mut guides,
    );
    SnapResult {
        adjusted_rect: UiRect::new(
            moving.min_x + dx,
            moving.min_y + dy,
            moving.max_x + dx,
            moving.max_y + dy,
        ),
        delta: [dx, dy],
        guides,
    }
}

/// Snaps only the moving edge(s) of a perimeter resize handle against `parent`, `siblings`,
/// and optional `grid_step` so stationary opposite edges remain pinned.
#[must_use]
pub fn compute_resize_smart_snap(
    candidate: UiRect,
    handle: UiResizeHandle,
    parent: UiRect,
    siblings: &[UiRect],
    threshold_px: f32,
    grid_step: Option<f32>,
) -> SnapResult {
    let thresh = if rect_is_finite(candidate) && threshold_px.is_finite() && threshold_px > 0.0 {
        threshold_px
    } else {
        return SnapResult {
            adjusted_rect: candidate,
            delta: [0.0, 0.0],
            guides: Vec::new(),
        };
    };
    let (moves_x, moves_y) = resize_handle_axes(handle);
    let mut guides = Vec::new();
    let dx = if moves_x {
        let edge_x = match handle {
            UiResizeHandle::TopLeft | UiResizeHandle::MiddleLeft | UiResizeHandle::BottomLeft => {
                candidate.min_x
            }
            _ => candidate.max_x,
        };
        let probe_x = UiRect::new(edge_x, candidate.min_y, edge_x, candidate.max_y);
        find_axis_snap(
            probe_x,
            parent,
            siblings,
            SnapAxis::VerticalX,
            thresh,
            grid_step,
            &mut guides,
        )
    } else {
        0.0
    };
    let dy = if moves_y {
        let edge_y = match handle {
            UiResizeHandle::TopLeft | UiResizeHandle::TopCenter | UiResizeHandle::TopRight => {
                candidate.min_y
            }
            _ => candidate.max_y,
        };
        let probe_y = UiRect::new(candidate.min_x, edge_y, candidate.max_x, edge_y);
        find_axis_snap(
            probe_y,
            parent,
            siblings,
            SnapAxis::HorizontalY,
            thresh,
            grid_step,
            &mut guides,
        )
    } else {
        0.0
    };
    let adjusted_rect = UiRect::new(
        if matches!(
            handle,
            UiResizeHandle::TopLeft | UiResizeHandle::MiddleLeft | UiResizeHandle::BottomLeft
        ) {
            candidate.min_x + dx
        } else {
            candidate.min_x
        },
        if matches!(
            handle,
            UiResizeHandle::TopLeft | UiResizeHandle::TopCenter | UiResizeHandle::TopRight
        ) {
            candidate.min_y + dy
        } else {
            candidate.min_y
        },
        if matches!(
            handle,
            UiResizeHandle::TopRight | UiResizeHandle::MiddleRight | UiResizeHandle::BottomRight
        ) {
            candidate.max_x + dx
        } else {
            candidate.max_x
        },
        if matches!(
            handle,
            UiResizeHandle::BottomLeft | UiResizeHandle::BottomCenter | UiResizeHandle::BottomRight
        ) {
            candidate.max_y + dy
        } else {
            candidate.max_y
        },
    );
    SnapResult {
        adjusted_rect,
        delta: [dx, dy],
        guides,
    }
}

fn find_axis_snap(
    moving: UiRect,
    parent: UiRect,
    siblings: &[UiRect],
    axis: SnapAxis,
    thresh: f32,
    grid_step: Option<f32>,
    guides: &mut Vec<SnapGuideLine>,
) -> f32 {
    let moving_pts = axis_points(moving, axis);
    let consider = |best: &mut Option<(f32, f32, f32)>, target_pos: f32| {
        for &mp in &moving_pts {
            let delta = target_pos - mp;
            let dist = delta.abs();
            if dist <= thresh && best.is_none_or(|(bd, _, _)| dist < bd) {
                *best = Some((dist, delta, target_pos));
            }
        }
    };

    let (m_orth_lo, m_orth_hi) = orth_span(moving, axis);
    let (p_orth_lo, p_orth_hi) = orth_span(parent, axis);
    let mut best: Option<(f32, f32, f32)> = None;
    let mut best_span = (p_orth_lo, p_orth_hi);

    for target_pos in axis_points(parent, axis) {
        let prev = best;
        consider(&mut best, target_pos);
        if best != prev {
            best_span = (p_orth_lo.min(m_orth_lo), p_orth_hi.max(m_orth_hi));
        }
    }

    for &sib in siblings {
        let (s_lo, s_hi) = orth_span(sib, axis);
        for target_pos in axis_points(sib, axis) {
            let prev = best;
            consider(&mut best, target_pos);
            if best != prev {
                best_span = (s_lo.min(m_orth_lo), s_hi.max(m_orth_hi));
            }
        }
    }

    if let Some(step) = grid_step.filter(|s| s.is_finite() && *s > 1e-4) {
        for &mp in &moving_pts {
            let snapped = (mp / step).round() * step;
            let delta = snapped - mp;
            let dist = delta.abs();
            if dist <= thresh && best.is_none_or(|(bd, _, _)| dist < bd) {
                best = Some((dist, delta, snapped));
                best_span = (p_orth_lo, p_orth_hi);
            }
        }
    }

    if let Some((_, delta, target_pos)) = best {
        guides.push(SnapGuideLine {
            axis,
            pos_px: target_pos,
            from_px: best_span.0,
            to_px: best_span.1,
        });
        delta
    } else {
        0.0
    }
}

#[inline]
fn axis_points(r: UiRect, axis: SnapAxis) -> [f32; 3] {
    match axis {
        SnapAxis::VerticalX => [r.min_x, 0.5 * (r.min_x + r.max_x), r.max_x],
        SnapAxis::HorizontalY => [r.min_y, 0.5 * (r.min_y + r.max_y), r.max_y],
    }
}

#[inline]
fn orth_span(r: UiRect, axis: SnapAxis) -> (f32, f32) {
    match axis {
        SnapAxis::VerticalX => (r.min_y, r.max_y),
        SnapAxis::HorizontalY => (r.min_x, r.max_x),
    }
}

/// Computes `Alt`-key distance measurement arrows between `selected` and `target`.
///
/// When `target` encloses `selected` (e.g. parent canvas), emits up to 4 edge-inset arrows;
/// otherwise emits horizontal and/or vertical clearance arrows between the two rectangles.
#[must_use]
pub fn compute_alt_measure_arrows(selected: UiRect, target: UiRect) -> Vec<MeasureArrow> {
    if !rect_is_finite(selected) || !rect_is_finite(target) {
        return Vec::new();
    }
    let cx = 0.5 * (selected.min_x + selected.max_x);
    let cy = 0.5 * (selected.min_y + selected.max_y);
    let encloses = target.min_x <= selected.min_x
        && target.min_y <= selected.min_y
        && target.max_x >= selected.max_x
        && target.max_y >= selected.max_y;

    let mut arrows = Vec::with_capacity(4);
    if encloses {
        push_arrow(&mut arrows, [target.min_x, cy], [selected.min_x, cy], false);
        push_arrow(&mut arrows, [selected.max_x, cy], [target.max_x, cy], false);
        push_arrow(&mut arrows, [cx, target.min_y], [cx, selected.min_y], true);
        push_arrow(&mut arrows, [cx, selected.max_y], [cx, target.max_y], true);
        return arrows;
    }

    if selected.max_x < target.min_x {
        push_arrow(&mut arrows, [selected.max_x, cy], [target.min_x, cy], false);
    } else if target.max_x < selected.min_x {
        push_arrow(&mut arrows, [target.max_x, cy], [selected.min_x, cy], false);
    }
    if selected.max_y < target.min_y {
        push_arrow(&mut arrows, [cx, selected.max_y], [cx, target.min_y], true);
    } else if target.max_y < selected.min_y {
        push_arrow(&mut arrows, [cx, target.max_y], [cx, selected.min_y], true);
    }
    arrows
}

fn push_arrow(out: &mut Vec<MeasureArrow>, start: [f32; 2], end: [f32; 2], vertical: bool) {
    let dist = if vertical {
        (end[1] - start[1]).abs()
    } else {
        (end[0] - start[0]).abs()
    };
    if dist.is_finite() && dist > 1e-4 {
        out.push(MeasureArrow {
            start,
            end,
            distance_px: sanitize_finite(dist, 0.0),
            vertical,
        });
    }
}

#[inline]
fn rect_is_finite(r: UiRect) -> bool {
    r.min_x.is_finite() && r.min_y.is_finite() && r.max_x.is_finite() && r.max_y.is_finite()
}
