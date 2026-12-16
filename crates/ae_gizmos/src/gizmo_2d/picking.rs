// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure planar `Vec2` hit-testing for 2D gizmo arrows, plane square, scale stems, and Z ring.

use super::core::Gizmo2D;
use super::types::{ActiveAxis2D, Gizmo2DScreenMetrics};
use crate::transform_gizmo::GizmoMode;

#[inline]
fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn point_segment_dist_sq(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len_sq = dot2(ab, ab);
    if len_sq <= 1e-8 {
        let dx = p[0] - a[0];
        let dy = p[1] - a[1];
        return dx * dx + dy * dy;
    }
    let ap = [p[0] - a[0], p[1] - a[1]];
    let t = (dot2(ap, ab) / len_sq).clamp(0.0, 1.0);
    let cx = a[0] + ab[0] * t;
    let cy = a[1] + ab[1] * t;
    let dx = p[0] - cx;
    let dy = p[1] - cy;
    dx * dx + dy * dy
}

impl Gizmo2D {
    /// Hit-tests `world_xy` against visible 2D gizmo handles for `metrics` without mutating state.
    ///
    /// Returns [`ActiveAxis2D::None`] when `world_xy` is non-finite or `mode` draws no handles.
    #[must_use]
    pub fn hit_test(&self, world_xy: [f32; 2], metrics: &Gizmo2DScreenMetrics) -> ActiveAxis2D {
        if !self.shows_handles() || !world_xy[0].is_finite() || !world_xy[1].is_finite() {
            return ActiveAxis2D::None;
        }
        let origin = metrics.origin;
        let rel = [world_xy[0] - origin[0], world_xy[1] - origin[1]];
        let (rx, uy) = self.basis_axes();
        let u = dot2(rel, rx);
        let v = dot2(rel, uy);
        let len = metrics.axis_len;
        let pick_r = metrics.pick_radius;

        match self.mode {
            GizmoMode::Pan | GizmoMode::Select => ActiveAxis2D::None,
            GizmoMode::Translate => {
                let q_min = len * 0.16;
                let q_max = len * 0.44;
                if (q_min..=q_max).contains(&u) && (q_min..=q_max).contains(&v) {
                    return ActiveAxis2D::XY;
                }
                self.pick_axial_stem(world_xy, origin, rx, uy, len, pick_r)
            }
            GizmoMode::Scale => {
                let center_box = pick_r * 1.45;
                if u.abs() <= center_box && v.abs() <= center_box {
                    return ActiveAxis2D::Uniform;
                }
                self.pick_axial_stem(world_xy, origin, rx, uy, len, pick_r)
            }
            GizmoMode::Rotate => {
                let r_sq = dot2(rel, rel);
                let dist = r_sq.sqrt();
                if (dist - len).abs() <= pick_r * 1.6 {
                    ActiveAxis2D::ZRing
                } else {
                    ActiveAxis2D::None
                }
            }
        }
    }

    fn pick_axial_stem(
        &self,
        world_xy: [f32; 2],
        origin: [f32; 2],
        rx: [f32; 2],
        uy: [f32; 2],
        len: f32,
        pick_r: f32,
    ) -> ActiveAxis2D {
        let start_frac = 0.08 * len;
        let x_start = [
            origin[0] + rx[0] * start_frac,
            origin[1] + rx[1] * start_frac,
        ];
        let x_end = [origin[0] + rx[0] * len, origin[1] + rx[1] * len];
        let y_start = [
            origin[0] + uy[0] * start_frac,
            origin[1] + uy[1] * start_frac,
        ];
        let y_end = [origin[0] + uy[0] * len, origin[1] + uy[1] * len];

        let dx_sq = point_segment_dist_sq(world_xy, x_start, x_end);
        let dy_sq = point_segment_dist_sq(world_xy, y_start, y_end);
        let max_sq = pick_r * pick_r;

        if dx_sq <= max_sq && dx_sq <= dy_sq {
            ActiveAxis2D::X
        } else if dy_sq <= max_sq {
            ActiveAxis2D::Y
        } else {
            ActiveAxis2D::None
        }
    }

    /// Updates [`Self::hovered_axis`] from pointer position `world_xy` and returns the hovered handle.
    pub fn update_hover(
        &mut self,
        world_xy: [f32; 2],
        metrics: &Gizmo2DScreenMetrics,
    ) -> ActiveAxis2D {
        self.hovered_axis = self.hit_test(world_xy, metrics);
        self.hovered_axis
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform_gizmo::GizmoSpace;

    #[test]
    fn test_picking_translate_rotate_scale_and_nan_safety() {
        let mut g = Gizmo2D::new();
        let metrics = Gizmo2DScreenMetrics::from_viewport([2.0, -1.0], 10.0, 720.0);

        g.sync_config(GizmoMode::Translate, GizmoSpace::World, 0.0);
        assert_eq!(g.hit_test([f32::NAN, 0.0], &metrics), ActiveAxis2D::None);
        assert_eq!(
            g.hit_test(
                [
                    2.0 + metrics.axis_len * 0.30,
                    -1.0 + metrics.axis_len * 0.30
                ],
                &metrics
            ),
            ActiveAxis2D::XY
        );
        assert_eq!(
            g.hit_test([2.0 + metrics.axis_len * 0.80, -1.0], &metrics),
            ActiveAxis2D::X
        );
        assert_eq!(
            g.hit_test([2.0, -1.0 + metrics.axis_len * 0.80], &metrics),
            ActiveAxis2D::Y
        );

        g.sync_config(GizmoMode::Rotate, GizmoSpace::Local, 0.5);
        assert_eq!(
            g.hit_test([2.0 + metrics.axis_len, -1.0], &metrics),
            ActiveAxis2D::ZRing
        );
        assert_eq!(g.hit_test([2.0, -1.0], &metrics), ActiveAxis2D::None);

        g.sync_config(GizmoMode::Scale, GizmoSpace::World, 0.0);
        assert_eq!(g.hit_test([2.0, -1.0], &metrics), ActiveAxis2D::Uniform);
        assert_eq!(
            g.hit_test([2.0 + metrics.axis_len * 0.75, -1.0], &metrics),
            ActiveAxis2D::X
        );
    }
}
