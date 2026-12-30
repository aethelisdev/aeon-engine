// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Debug wireframe overlay builders for `LineRenderer` selection outlines, `CatmullRom` control
//! cages, editable vertex handles, and dashed red `Simplify` removal previews.

use crate::debug_shapes::DebugLineVertex;

const COLOR_OUTLINE: [f32; 3] = [0.20, 0.85, 1.00];
const COLOR_CONTROL_CAGE: [f32; 3] = [0.95, 0.72, 0.22];
const COLOR_HANDLE_DEFAULT: [f32; 3] = [0.92, 0.94, 0.98];
const COLOR_HANDLE_HOVER: [f32; 3] = [1.00, 0.90, 0.25];
const COLOR_HANDLE_SELECTED: [f32; 3] = [0.18, 0.92, 1.00];
const COLOR_SIMPLIFY_REMOVE: [f32; 3] = [1.00, 0.22, 0.22];

/// Descriptor grouping inputs for [`build_line_edit_overlay`].
pub struct LineOverlayParams<'a> {
    /// World-space points describing the displayed spine (evaluated spline or raw points).
    pub spine_points: &'a [[f32; 3]],
    /// Optional raw control-point cage rendered when `CatmullRom` subdivision is active.
    pub control_cage: Option<&'a [[f32; 3]]>,
    /// Connects the final spine/cage vertex back to index `0`.
    pub closed_loop: bool,
    /// Sorted indices of selected control points.
    pub selected_points: &'a [usize],
    /// Currently hovered control-point index.
    pub hovered_point: Option<usize>,
    /// Sorted indices flagged for removal by an active `Simplify` preview.
    pub simplify_removed: &'a [usize],
    /// Half-size of each 3D wireframe handle diamond in world units (`> 0.0`).
    pub handle_size: f32,
}

#[inline]
fn push_segment(out: &mut Vec<DebugLineVertex>, a: [f32; 3], b: [f32; 3], color: [f32; 3]) {
    if !a[0].is_finite()
        || !a[1].is_finite()
        || !a[2].is_finite()
        || !b[0].is_finite()
        || !b[1].is_finite()
        || !b[2].is_finite()
    {
        return;
    }
    out.push(DebugLineVertex { position: a, color });
    out.push(DebugLineVertex { position: b, color });
}

fn push_dashed_segment(
    out: &mut Vec<DebugLineVertex>,
    a: [f32; 3],
    b: [f32; 3],
    color: [f32; 3],
    dashes: usize,
) {
    let steps = dashes.max(2);
    for i in (0..steps).step_by(2) {
        let t0 = i as f32 / steps as f32;
        let t1 = ((i + 1) as f32 / steps as f32).min(1.0);
        let p0 = [
            a[0] + (b[0] - a[0]) * t0,
            a[1] + (b[1] - a[1]) * t0,
            a[2] + (b[2] - a[2]) * t0,
        ];
        let p1 = [
            a[0] + (b[0] - a[0]) * t1,
            a[1] + (b[1] - a[1]) * t1,
            a[2] + (b[2] - a[2]) * t1,
        ];
        push_segment(out, p0, p1, color);
    }
}

fn push_octahedron_handle(
    out: &mut Vec<DebugLineVertex>,
    center: [f32; 3],
    half: f32,
    color: [f32; 3],
) {
    let [cx, cy, cz] = center;
    let xp = [cx + half, cy, cz];
    let xn = [cx - half, cy, cz];
    let yp = [cx, cy + half, cz];
    let yn = [cx, cy - half, cz];
    let zp = [cx, cy, cz + half];
    let zn = [cx, cy, cz - half];
    for &(a, b) in &[
        (xp, yp),
        (yp, xn),
        (xn, yn),
        (yn, xp),
        (zp, xp),
        (zp, xn),
        (zp, yp),
        (zp, yn),
        (zn, xp),
        (zn, xn),
        (zn, yp),
        (zn, yn),
    ] {
        push_segment(out, a, b, color);
    }
}

/// Emits a selection highlight outline along `world_points` into `out` with zero extra allocations.
pub fn build_line_selection_outline(
    world_points: &[[f32; 3]],
    closed_loop: bool,
    color: [f32; 3],
    out: &mut Vec<DebugLineVertex>,
) {
    if world_points.len() < 2 {
        return;
    }
    for win in world_points.windows(2) {
        push_segment(out, win[0], win[1], color);
    }
    if closed_loop && world_points.len() >= 3 {
        push_segment(
            out,
            world_points[world_points.len() - 1],
            world_points[0],
            color,
        );
    }
}

/// Emits the full `LineRenderer` editing overlay: cyan selection outline, dashed amber
/// `CatmullRom` control cage, handle octahedra, and dashed red `Simplify` removal previews.
pub fn build_line_edit_overlay(params: &LineOverlayParams<'_>, out: &mut Vec<DebugLineVertex>) {
    build_line_selection_outline(params.spine_points, params.closed_loop, COLOR_OUTLINE, out);
    let handles = params.control_cage.unwrap_or(params.spine_points);
    if let Some(cage) = params.control_cage
        && cage.len() >= 2
    {
        for i in 0..(cage.len() - 1) {
            let color = if params.simplify_removed.binary_search(&i).is_ok()
                || params.simplify_removed.binary_search(&(i + 1)).is_ok()
            {
                COLOR_SIMPLIFY_REMOVE
            } else {
                COLOR_CONTROL_CAGE
            };
            push_dashed_segment(out, cage[i], cage[i + 1], color, 6);
        }
        if params.closed_loop && cage.len() >= 3 {
            let last = cage.len() - 1;
            let color = if params.simplify_removed.binary_search(&last).is_ok()
                || params.simplify_removed.binary_search(&0).is_ok()
            {
                COLOR_SIMPLIFY_REMOVE
            } else {
                COLOR_CONTROL_CAGE
            };
            push_dashed_segment(out, cage[last], cage[0], color, 6);
        }
    } else if !params.simplify_removed.is_empty() && handles.len() >= 2 {
        for i in 0..(handles.len() - 1) {
            if params.simplify_removed.binary_search(&i).is_ok()
                || params.simplify_removed.binary_search(&(i + 1)).is_ok()
            {
                push_dashed_segment(out, handles[i], handles[i + 1], COLOR_SIMPLIFY_REMOVE, 6);
            }
        }
        if params.closed_loop && handles.len() >= 3 {
            let last = handles.len() - 1;
            if params.simplify_removed.binary_search(&last).is_ok()
                || params.simplify_removed.binary_search(&0).is_ok()
            {
                push_dashed_segment(out, handles[last], handles[0], COLOR_SIMPLIFY_REMOVE, 6);
            }
        }
    }

    let safe_half = if params.handle_size.is_finite() {
        params.handle_size.max(0.01)
    } else {
        0.08
    };
    for (idx, &pt) in handles.iter().enumerate() {
        let color = if params.simplify_removed.binary_search(&idx).is_ok() {
            COLOR_SIMPLIFY_REMOVE
        } else if params.selected_points.binary_search(&idx).is_ok() {
            COLOR_HANDLE_SELECTED
        } else if params.hovered_point == Some(idx) {
            COLOR_HANDLE_HOVER
        } else {
            COLOR_HANDLE_DEFAULT
        };
        push_octahedron_handle(out, pt, safe_half, color);
    }
}

/// Emits a wireframe preview crosshair at `center` for `ContinuousAppend` live snap placement.
pub fn build_line_append_preview(
    center: [f32; 3],
    prev_point: Option<[f32; 3]>,
    handle_size: f32,
    out: &mut Vec<DebugLineVertex>,
) {
    let safe_half = if handle_size.is_finite() {
        handle_size.max(0.01)
    } else {
        0.08
    };
    if let Some(prev) = prev_point {
        push_dashed_segment(out, prev, center, COLOR_HANDLE_HOVER, 6);
    }
    push_octahedron_handle(out, center, safe_half, COLOR_HANDLE_HOVER);
}

/// Emits a 4-edge wireframe marquee box connecting world-space corner points `[TL, TR, BR, BL]`.
pub fn build_marquee_box_overlay(corners: [[f32; 3]; 4], out: &mut Vec<DebugLineVertex>) {
    for i in 0..4 {
        push_segment(out, corners[i], corners[(i + 1) % 4], COLOR_OUTLINE);
    }
}
