// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure `Vec2` solid triangle and contrast-halo geometry emission for planar 2D gizmos.
//!
//! Emits zoom-invariant filled axis shafts, solid arrowheads, scale handle cubes, XY plane quads,
//! Z-rotation annuli, and live drag angle pie sectors into reusable [`GizmoVertex`] buffers
//! framed with dark backdrop halos so handles stay legible over bright or textured 2D sprites.

use super::core::Gizmo2D;
use super::types::{ActiveAxis2D, Gizmo2DScreenMetrics};
use crate::transform_gizmo::{GizmoMode, GizmoVertex};

const COLOR_HALO: [f32; 4] = [0.05, 0.06, 0.08, 0.94];
const COLOR_X: [f32; 4] = [0.98, 0.25, 0.25, 1.0];
const COLOR_Y: [f32; 4] = [0.22, 0.92, 0.38, 1.0];
const COLOR_XY: [f32; 4] = [0.22, 0.74, 1.00, 1.0];
const COLOR_UNIFORM: [f32; 4] = [0.92, 0.95, 1.00, 1.0];
const COLOR_PIVOT: [f32; 4] = [0.98, 0.98, 1.00, 1.0];
const COLOR_HIGHLIGHT: [f32; 4] = [1.00, 0.86, 0.22, 1.0];
const COLOR_ARC_PIE: [f32; 4] = [1.00, 0.86, 0.22, 0.28];

#[inline]
fn v2(xy: [f32; 2], color: [f32; 4]) -> GizmoVertex {
    GizmoVertex {
        position: [xy[0], xy[1], 0.0],
        color,
        uv: [0.0, 0.0],
    }
}

#[inline]
fn add2(a: [f32; 2], b: [f32; 2], s: f32) -> [f32; 2] {
    [a[0] + b[0] * s, a[1] + b[1] * s]
}

#[inline]
fn push_tri(out: &mut Vec<GizmoVertex>, a: [f32; 2], b: [f32; 2], c: [f32; 2], color: [f32; 4]) {
    out.push(v2(a, color));
    out.push(v2(b, color));
    out.push(v2(c, color));
}

#[inline]
fn push_quad(
    out: &mut Vec<GizmoVertex>,
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    color: [f32; 4],
) {
    push_tri(out, p0, p1, p2, color);
    push_tri(out, p0, p2, p3, color);
}

fn push_thick_segment(
    out: &mut Vec<GizmoVertex>,
    a: [f32; 2],
    b: [f32; 2],
    half_width: f32,
    color: [f32; 4],
) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let seg_len = (dx * dx + dy * dy).sqrt();
    if seg_len <= 1e-6 {
        return;
    }
    let perp = [-dy / seg_len, dx / seg_len];
    let p0 = add2(a, perp, -half_width);
    let p1 = add2(a, perp, half_width);
    let p2 = add2(b, perp, half_width);
    let p3 = add2(b, perp, -half_width);
    push_quad(out, p0, p1, p2, p3, color);
}

fn push_oriented_square(
    out: &mut Vec<GizmoVertex>,
    center: [f32; 2],
    half_r: f32,
    rx: [f32; 2],
    uy: [f32; 2],
    color: [f32; 4],
) {
    let p0 = add2(add2(center, rx, -half_r), uy, -half_r);
    let p1 = add2(add2(center, rx, half_r), uy, -half_r);
    let p2 = add2(add2(center, rx, half_r), uy, half_r);
    let p3 = add2(add2(center, rx, -half_r), uy, half_r);
    push_quad(out, p0, p1, p2, p3, color);
}

struct AxisArrowSpec {
    origin: [f32; 2],
    dir: [f32; 2],
    len: f32,
    px: f32,
    color: [f32; 4],
}

fn push_translate_axis_halos(out: &mut Vec<GizmoVertex>, spec: &AxisArrowSpec) {
    let perp = [-spec.dir[1], spec.dir[0]];
    let halo = spec.px * 1.45;
    let shaft_hw = spec.px * 1.85 + halo;
    let head_len = spec.len * 0.24;
    let head_hw = spec.len * 0.115 + halo * 1.6;

    let s0 = add2(spec.origin, spec.dir, (spec.len * 0.05 - halo).max(0.0));
    let s1 = add2(spec.origin, spec.dir, spec.len - head_len * 0.85);
    push_thick_segment(out, s0, s1, shaft_hw, COLOR_HALO);

    let base = add2(spec.origin, spec.dir, spec.len - head_len - halo * 1.25);
    let tip = add2(spec.origin, spec.dir, spec.len + halo * 2.1);
    push_tri(
        out,
        add2(base, perp, head_hw),
        tip,
        add2(base, perp, -head_hw),
        COLOR_HALO,
    );
}

fn push_translate_axis_fills(out: &mut Vec<GizmoVertex>, spec: &AxisArrowSpec) {
    let perp = [-spec.dir[1], spec.dir[0]];
    let shaft_hw = spec.px * 1.85;
    let head_len = spec.len * 0.24;
    let head_hw = spec.len * 0.115;

    let s0 = add2(spec.origin, spec.dir, spec.len * 0.05);
    let s1 = add2(spec.origin, spec.dir, spec.len - head_len * 0.92);
    push_thick_segment(out, s0, s1, shaft_hw, spec.color);

    let base = add2(spec.origin, spec.dir, spec.len - head_len);
    let tip = add2(spec.origin, spec.dir, spec.len);
    push_tri(
        out,
        add2(base, perp, head_hw),
        tip,
        add2(base, perp, -head_hw),
        spec.color,
    );
}

fn push_annulus_strip(
    out: &mut Vec<GizmoVertex>,
    center: [f32; 2],
    r_inner: f32,
    r_outer: f32,
    segments: usize,
    color: [f32; 4],
) {
    for i in 0..segments {
        let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let p0 = [center[0] + r_inner * c0, center[1] + r_inner * s0];
        let p1 = [center[0] + r_outer * c0, center[1] + r_outer * s0];
        let p2 = [center[0] + r_outer * c1, center[1] + r_outer * s1];
        let p3 = [center[0] + r_inner * c1, center[1] + r_inner * s1];
        push_quad(out, p0, p1, p2, p3, color);
    }
}

fn push_rotation_pie_and_guides(
    out: &mut Vec<GizmoVertex>,
    origin: [f32; 2],
    len: f32,
    px: f32,
    start_rad: f32,
    delta_rad: f32,
) {
    let end_rad = start_rad + delta_rad;
    let clamped = delta_rad.clamp(-std::f32::consts::TAU, std::f32::consts::TAU);
    if clamped.abs() > 1e-4 {
        let steps = ((clamped.abs() / std::f32::consts::TAU) * 48.0).ceil() as usize;
        let segs = steps.clamp(4, 48);
        let r = len * 0.98;
        for i in 0..segs {
            let t0 = i as f32 / segs as f32;
            let t1 = (i + 1) as f32 / segs as f32;
            let a0 = start_rad + clamped * t0;
            let a1 = start_rad + clamped * t1;
            let p0 = [origin[0] + r * a0.cos(), origin[1] + r * a0.sin()];
            let p1 = [origin[0] + r * a1.cos(), origin[1] + r * a1.sin()];
            push_tri(out, origin, p0, p1, COLOR_ARC_PIE);
        }
    }
    let ray_start_tip = [
        origin[0] + len * start_rad.cos(),
        origin[1] + len * start_rad.sin(),
    ];
    let ray_end_tip = [
        origin[0] + len * end_rad.cos(),
        origin[1] + len * end_rad.sin(),
    ];
    let halo_hw = px * 2.4;
    let line_hw = px * 1.25;
    push_thick_segment(out, origin, ray_start_tip, halo_hw, COLOR_HALO);
    push_thick_segment(out, origin, ray_end_tip, halo_hw, COLOR_HALO);
    push_thick_segment(out, origin, ray_start_tip, line_hw, COLOR_HIGHLIGHT);
    push_thick_segment(out, origin, ray_end_tip, line_hw, COLOR_HIGHLIGHT);
}

impl Gizmo2D {
    #[inline]
    fn axis_color(&self, axis: ActiveAxis2D, base: [f32; 4]) -> [f32; 4] {
        if self.active_axis == axis || (!self.dragging && self.hovered_axis == axis) {
            COLOR_HIGHLIGHT
        } else {
            base
        }
    }

    /// Appends solid filled triangles and dark backdrop halos for the active 2D gizmo mode into `out`.
    ///
    /// Draws back-to-front in painter's order (`TriangleList`, `z = 0.0`) so handles remain sharp and
    /// readable over bright `#FFFFFF`, dark, or textured sprites. Emits nothing when `mode` is
    /// [`GizmoMode::Pan`] or [`GizmoMode::Select`], or when `metrics` are invalid.
    pub fn emit_overlay_triangles(
        &self,
        metrics: &Gizmo2DScreenMetrics,
        out: &mut Vec<GizmoVertex>,
    ) {
        if !self.shows_handles() {
            return;
        }
        let origin = metrics.origin;
        let len = metrics.axis_len;
        if !origin[0].is_finite() || !origin[1].is_finite() || !len.is_finite() || len <= 0.0 {
            return;
        }
        let px = len / 88.0;
        let (rx, uy) = self.basis_axes();

        match self.mode {
            GizmoMode::Pan | GizmoMode::Select => {}
            GizmoMode::Translate => self.emit_translate_triangles(out, origin, rx, uy, len, px),
            GizmoMode::Rotate => self.emit_rotate_triangles(out, origin, len, px),
            GizmoMode::Scale => {
                self.emit_scale_triangles(out, metrics, rx, uy, px);
            }
        }
    }

    fn emit_translate_triangles(
        &self,
        out: &mut Vec<GizmoVertex>,
        origin: [f32; 2],
        rx: [f32; 2],
        uy: [f32; 2],
        len: f32,
        px: f32,
    ) {
        let q0 = len * 0.16;
        let q1 = len * 0.44;
        let c0 = add2(add2(origin, rx, q0), uy, q0);
        let c1 = add2(add2(origin, rx, q1), uy, q0);
        let c2 = add2(add2(origin, rx, q1), uy, q1);
        let c3 = add2(add2(origin, rx, q0), uy, q1);
        let xy_col = self.axis_color(ActiveAxis2D::XY, COLOR_XY);
        let xy_active = xy_col == COLOR_HIGHLIGHT;
        let xy_fill = [
            xy_col[0],
            xy_col[1],
            xy_col[2],
            if xy_active { 0.56 } else { 0.30 },
        ];
        push_quad(out, c0, c1, c2, c3, xy_fill);

        let halo_bw = px * 2.1;
        let fill_bw = px * 1.1;
        for (a, b) in [(c0, c1), (c1, c2), (c2, c3), (c3, c0)] {
            push_thick_segment(out, a, b, halo_bw, COLOR_HALO);
        }
        for (a, b) in [(c0, c1), (c1, c2), (c2, c3), (c3, c0)] {
            push_thick_segment(out, a, b, fill_bw, xy_col);
        }

        let spec_x = AxisArrowSpec {
            origin,
            dir: rx,
            len,
            px,
            color: self.axis_color(ActiveAxis2D::X, COLOR_X),
        };
        let spec_y = AxisArrowSpec {
            origin,
            dir: uy,
            len,
            px,
            color: self.axis_color(ActiveAxis2D::Y, COLOR_Y),
        };
        push_translate_axis_halos(out, &spec_x);
        push_translate_axis_halos(out, &spec_y);
        push_translate_axis_fills(out, &spec_x);
        push_translate_axis_fills(out, &spec_y);

        push_oriented_square(out, origin, px * 4.2, rx, uy, COLOR_HALO);
        push_oriented_square(
            out,
            origin,
            px * 2.6,
            rx,
            uy,
            if xy_active {
                COLOR_HIGHLIGHT
            } else {
                COLOR_PIVOT
            },
        );
    }

    fn emit_rotate_triangles(
        &self,
        out: &mut Vec<GizmoVertex>,
        origin: [f32; 2],
        len: f32,
        px: f32,
    ) {
        const SEGMENTS: usize = 64;
        let col = self.axis_color(ActiveAxis2D::ZRing, COLOR_XY);
        let ring_hw = px * 2.1;
        let halo = px * 1.5;

        if self.dragging && self.active_axis == ActiveAxis2D::ZRing {
            push_rotation_pie_and_guides(
                out,
                origin,
                len,
                px,
                self.drag_start_angle_rad,
                self.drag_cumulative_angle_rad,
            );
        }

        push_annulus_strip(
            out,
            origin,
            (len - ring_hw - halo).max(0.0),
            len + ring_hw + halo,
            SEGMENTS,
            COLOR_HALO,
        );
        push_annulus_strip(
            out,
            origin,
            (len - ring_hw).max(0.0),
            len + ring_hw,
            SEGMENTS,
            col,
        );

        let cross = len * 0.14;
        let halo_hw = px * 2.4;
        let line_hw = px * 1.25;
        push_thick_segment(
            out,
            [origin[0] - cross, origin[1]],
            [origin[0] + cross, origin[1]],
            halo_hw,
            COLOR_HALO,
        );
        push_thick_segment(
            out,
            [origin[0], origin[1] - cross],
            [origin[0], origin[1] + cross],
            halo_hw,
            COLOR_HALO,
        );
        push_thick_segment(
            out,
            [origin[0] - cross, origin[1]],
            [origin[0] + cross, origin[1]],
            line_hw,
            COLOR_X,
        );
        push_thick_segment(
            out,
            [origin[0], origin[1] - cross],
            [origin[0], origin[1] + cross],
            line_hw,
            COLOR_Y,
        );
        let rx = [1.0, 0.0];
        let uy = [0.0, 1.0];
        push_oriented_square(out, origin, px * 3.8, rx, uy, COLOR_HALO);
        push_oriented_square(out, origin, px * 2.2, rx, uy, COLOR_PIVOT);
    }

    fn emit_scale_triangles(
        &self,
        out: &mut Vec<GizmoVertex>,
        metrics: &Gizmo2DScreenMetrics,
        rx: [f32; 2],
        uy: [f32; 2],
        px: f32,
    ) {
        let origin = metrics.origin;
        let len = metrics.axis_len;
        let halo = px * 1.5;
        let shaft_hw = px * 1.85;
        let box_r = len * 0.088;
        let u_r = metrics.pick_radius * 0.95;

        let x_col = self.axis_color(ActiveAxis2D::X, COLOR_X);
        let y_col = self.axis_color(ActiveAxis2D::Y, COLOR_Y);
        let u_col = self.axis_color(ActiveAxis2D::Uniform, COLOR_UNIFORM);

        let x_tip = add2(origin, rx, len);
        let y_tip = add2(origin, uy, len);
        let x_start = add2(origin, rx, u_r);
        let y_start = add2(origin, uy, u_r);
        let x_end = add2(origin, rx, len - box_r * 0.7);
        let y_end = add2(origin, uy, len - box_r * 0.7);

        push_thick_segment(out, x_start, x_end, shaft_hw + halo, COLOR_HALO);
        push_thick_segment(out, y_start, y_end, shaft_hw + halo, COLOR_HALO);
        push_oriented_square(out, x_tip, box_r + halo, rx, uy, COLOR_HALO);
        push_oriented_square(out, y_tip, box_r + halo, rx, uy, COLOR_HALO);
        push_oriented_square(out, origin, u_r + halo * 1.15, rx, uy, COLOR_HALO);

        push_thick_segment(out, x_start, x_end, shaft_hw, x_col);
        push_thick_segment(out, y_start, y_end, shaft_hw, y_col);
        push_oriented_square(out, x_tip, box_r, rx, uy, x_col);
        push_oriented_square(out, y_tip, box_r, rx, uy, y_col);
        push_oriented_square(out, origin, u_r, rx, uy, u_col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform_gizmo::GizmoSpace;

    #[test]
    fn test_emit_overlay_triangles_per_mode_and_negative_bounds() {
        let mut g = Gizmo2D::new();
        let metrics = Gizmo2DScreenMetrics::from_viewport([0.0, 0.0], 10.0, 720.0);
        let mut verts = Vec::new();

        g.emit_overlay_triangles(&metrics, &mut verts);
        assert!(verts.is_empty());

        for mode in [GizmoMode::Translate, GizmoMode::Rotate, GizmoMode::Scale] {
            verts.clear();
            g.sync_config(mode, GizmoSpace::Local, 0.25);
            g.emit_overlay_triangles(&metrics, &mut verts);
            assert!(!verts.is_empty(), "Mode {mode:?} must emit 2D gizmo tris");
            assert_eq!(verts.len() % 3, 0, "TriangleList vertices must triple");
            assert!(
                verts
                    .iter()
                    .all(|v| v.position[2] == 0.0 && v.position.iter().all(|c| c.is_finite()))
            );
        }

        g.sync_config(GizmoMode::Rotate, GizmoSpace::World, 0.0);
        verts.clear();
        g.emit_overlay_triangles(&metrics, &mut verts);
        let idle_rotate_count = verts.len();

        g.dragging = true;
        g.active_axis = ActiveAxis2D::ZRing;
        g.drag_start_angle_rad = 0.0;
        g.drag_cumulative_angle_rad = 1.0;
        verts.clear();
        g.emit_overlay_triangles(&metrics, &mut verts);
        assert!(verts.len() > idle_rotate_count);
        assert_eq!(verts.len() % 3, 0);

        let bad_metrics = Gizmo2DScreenMetrics {
            origin: [f32::NAN, 0.0],
            axis_len: -1.0,
            pick_radius: 0.1,
        };
        verts.clear();
        g.emit_overlay_triangles(&bad_metrics, &mut verts);
        assert!(verts.is_empty());
    }
}
