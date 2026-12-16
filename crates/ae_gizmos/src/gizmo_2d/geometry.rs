// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure `Vec2` debug-line geometry emission for planar 2D Translate, Rotate, and Scale gizmos.
//!
//! Emits crisp zoom-invariant double-stroke arrows, center XY plane quads, Z rotation ring,
//! live angle arc indicators, and scaling stems into reusable [`DebugLineVertex`] buffers with
//! zero GPU dependencies or heap allocations.

use super::core::Gizmo2D;
use super::types::{ActiveAxis2D, Gizmo2DScreenMetrics};
use crate::debug_shapes::DebugLineVertex;
use crate::transform_gizmo::GizmoMode;

const COLOR_X: [f32; 3] = [0.96, 0.24, 0.24];
const COLOR_Y: [f32; 3] = [0.24, 0.90, 0.36];
const COLOR_XY: [f32; 3] = [0.22, 0.72, 1.00];
const COLOR_UNIFORM: [f32; 3] = [0.90, 0.92, 0.96];
const COLOR_HIGHLIGHT: [f32; 3] = [1.00, 0.86, 0.22];
const COLOR_ARC_GUIDE: [f32; 3] = [1.00, 0.86, 0.22];

#[inline]
fn v2(xy: [f32; 2], color: [f32; 3]) -> DebugLineVertex {
    DebugLineVertex {
        position: [xy[0], xy[1], 0.0],
        color,
    }
}

#[inline]
fn push_seg(out: &mut Vec<DebugLineVertex>, a: [f32; 2], b: [f32; 2], color: [f32; 3]) {
    out.push(v2(a, color));
    out.push(v2(b, color));
}

#[inline]
fn add2(a: [f32; 2], b: [f32; 2], s: f32) -> [f32; 2] {
    [a[0] + b[0] * s, a[1] + b[1] * s]
}

fn push_thick_arrow(
    out: &mut Vec<DebugLineVertex>,
    origin: [f32; 2],
    dir: [f32; 2],
    len: f32,
    px_thick: f32,
    color: [f32; 3],
) {
    let perp = [-dir[1], dir[0]];
    let tip = add2(origin, dir, len);
    let head_base = add2(origin, dir, len * 0.78);
    let head_w = len * 0.095;
    let start = add2(origin, dir, len * 0.08);

    push_seg(out, start, head_base, color);
    push_seg(
        out,
        add2(start, perp, px_thick),
        add2(head_base, perp, px_thick),
        color,
    );
    push_seg(
        out,
        add2(start, perp, -px_thick),
        add2(head_base, perp, -px_thick),
        color,
    );

    let wing_a = add2(head_base, perp, head_w);
    let wing_b = add2(head_base, perp, -head_w);
    push_seg(out, wing_a, tip, color);
    push_seg(out, tip, wing_b, color);
    push_seg(out, wing_a, wing_b, color);
}

fn push_scale_stem(
    out: &mut Vec<DebugLineVertex>,
    origin: [f32; 2],
    dir: [f32; 2],
    len: f32,
    px_thick: f32,
    color: [f32; 3],
) {
    let perp = [-dir[1], dir[0]];
    let box_r = len * 0.075;
    let stem_end = add2(origin, dir, len - box_r);
    let start = add2(origin, dir, len * 0.10);

    push_seg(out, start, stem_end, color);
    push_seg(
        out,
        add2(start, perp, px_thick),
        add2(stem_end, perp, px_thick),
        color,
    );

    let c = add2(origin, dir, len);
    let p0 = add2(add2(c, dir, -box_r), perp, -box_r);
    let p1 = add2(add2(c, dir, box_r), perp, -box_r);
    let p2 = add2(add2(c, dir, box_r), perp, box_r);
    let p3 = add2(add2(c, dir, -box_r), perp, box_r);
    push_seg(out, p0, p1, color);
    push_seg(out, p1, p2, color);
    push_seg(out, p2, p3, color);
    push_seg(out, p3, p0, color);
}

impl Gizmo2D {
    #[inline]
    fn axis_color(&self, axis: ActiveAxis2D, base: [f32; 3]) -> [f32; 3] {
        if self.active_axis == axis || (!self.dragging && self.hovered_axis == axis) {
            COLOR_HIGHLIGHT
        } else {
            base
        }
    }

    /// Appends 2D gizmo wireframe geometry for the active mode into `out`.
    ///
    /// Emits nothing when `mode` is [`GizmoMode::Pan`] or [`GizmoMode::Select`].
    pub fn emit_overlay_lines(
        &self,
        metrics: &Gizmo2DScreenMetrics,
        out: &mut Vec<DebugLineVertex>,
    ) {
        if !self.shows_handles() {
            return;
        }
        let origin = metrics.origin;
        let len = metrics.axis_len;
        let thick = metrics.pick_radius * 0.08;
        let (rx, uy) = self.basis_axes();

        match self.mode {
            GizmoMode::Pan | GizmoMode::Select => {}
            GizmoMode::Translate => {
                push_thick_arrow(
                    out,
                    origin,
                    rx,
                    len,
                    thick,
                    self.axis_color(ActiveAxis2D::X, COLOR_X),
                );
                push_thick_arrow(
                    out,
                    origin,
                    uy,
                    len,
                    thick,
                    self.axis_color(ActiveAxis2D::Y, COLOR_Y),
                );
                let q0 = len * 0.16;
                let q1 = len * 0.44;
                let c0 = add2(add2(origin, rx, q0), uy, q0);
                let c1 = add2(add2(origin, rx, q1), uy, q0);
                let c2 = add2(add2(origin, rx, q1), uy, q1);
                let c3 = add2(add2(origin, rx, q0), uy, q1);
                let qcol = self.axis_color(ActiveAxis2D::XY, COLOR_XY);
                push_seg(out, c0, c1, qcol);
                push_seg(out, c1, c2, qcol);
                push_seg(out, c2, c3, qcol);
                push_seg(out, c3, c0, qcol);
                push_seg(out, c0, c2, qcol);
            }
            GizmoMode::Scale => {
                push_scale_stem(
                    out,
                    origin,
                    rx,
                    len,
                    thick,
                    self.axis_color(ActiveAxis2D::X, COLOR_X),
                );
                push_scale_stem(
                    out,
                    origin,
                    uy,
                    len,
                    thick,
                    self.axis_color(ActiveAxis2D::Y, COLOR_Y),
                );
                let r = metrics.pick_radius * 0.95;
                let ucol = self.axis_color(ActiveAxis2D::Uniform, COLOR_UNIFORM);
                let p0 = add2(add2(origin, rx, -r), uy, -r);
                let p1 = add2(add2(origin, rx, r), uy, -r);
                let p2 = add2(add2(origin, rx, r), uy, r);
                let p3 = add2(add2(origin, rx, -r), uy, r);
                push_seg(out, p0, p1, ucol);
                push_seg(out, p1, p2, ucol);
                push_seg(out, p2, p3, ucol);
                push_seg(out, p3, p0, ucol);
            }
            GizmoMode::Rotate => {
                const SEGMENTS: usize = 48;
                let col = self.axis_color(ActiveAxis2D::ZRing, COLOR_XY);
                for i in 0..SEGMENTS {
                    let a0 = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
                    let a1 = ((i + 1) as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
                    let p0 = [origin[0] + len * a0.cos(), origin[1] + len * a0.sin()];
                    let p1 = [origin[0] + len * a1.cos(), origin[1] + len * a1.sin()];
                    push_seg(out, p0, p1, col);
                }
                let cross = len * 0.12;
                push_seg(
                    out,
                    [origin[0] - cross, origin[1]],
                    [origin[0] + cross, origin[1]],
                    COLOR_X,
                );
                push_seg(
                    out,
                    [origin[0], origin[1] - cross],
                    [origin[0], origin[1] + cross],
                    COLOR_Y,
                );
                if self.dragging && self.active_axis == ActiveAxis2D::ZRing {
                    let a0 = self.drag_start_angle_rad;
                    let a1 = a0 + self.drag_cumulative_angle_rad;
                    push_seg(
                        out,
                        origin,
                        [origin[0] + len * a0.cos(), origin[1] + len * a0.sin()],
                        COLOR_ARC_GUIDE,
                    );
                    push_seg(
                        out,
                        origin,
                        [origin[0] + len * a1.cos(), origin[1] + len * a1.sin()],
                        COLOR_ARC_GUIDE,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform_gizmo::GizmoSpace;

    #[test]
    fn test_emit_overlay_lines_per_mode_and_vertex_parity() {
        let mut g = Gizmo2D::new();
        let metrics = Gizmo2DScreenMetrics::from_viewport([0.0, 0.0], 10.0, 720.0);
        let mut verts = Vec::new();

        g.emit_overlay_lines(&metrics, &mut verts);
        assert!(verts.is_empty());

        for mode in [GizmoMode::Translate, GizmoMode::Rotate, GizmoMode::Scale] {
            verts.clear();
            g.sync_config(mode, GizmoSpace::Local, 0.25);
            g.emit_overlay_lines(&metrics, &mut verts);
            assert!(!verts.is_empty(), "Mode {mode:?} must emit 2D gizmo lines");
            assert_eq!(verts.len() % 2, 0, "LineList vertices must be paired");
            assert!(verts.iter().all(|v| v.position[2] == 0.0));
        }
    }
}
