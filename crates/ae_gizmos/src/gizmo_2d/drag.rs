// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Planar 2D drag math computing translation, continuous Z rotation, and XY scaling deltas.

use super::core::Gizmo2D;
use super::types::{ActiveAxis2D, Gizmo2DDelta, Gizmo2DScreenMetrics};
use crate::transform_gizmo::GizmoMode;

#[inline]
fn dot2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

#[inline]
fn wrap_angle_diff(prev: f32, next: f32) -> f32 {
    let mut diff = next - prev;
    while diff > std::f32::consts::PI {
        diff -= std::f32::consts::TAU;
    }
    while diff < -std::f32::consts::PI {
        diff += std::f32::consts::TAU;
    }
    diff
}

impl Gizmo2D {
    /// Captures a 2D gizmo handle under `world_xy` and initializes drag state.
    ///
    /// Returns the captured handle or [`ActiveAxis2D::None`] when nothing is under the cursor.
    pub fn begin_drag(
        &mut self,
        world_xy: [f32; 2],
        metrics: &Gizmo2DScreenMetrics,
    ) -> ActiveAxis2D {
        let hit = self.hit_test(world_xy, metrics);
        if hit == ActiveAxis2D::None {
            return ActiveAxis2D::None;
        }
        let angle = (world_xy[1] - metrics.origin[1]).atan2(world_xy[0] - metrics.origin[0]);
        self.active_axis = hit;
        self.dragging = true;
        self.drag_start_world = world_xy;
        self.drag_start_angle_rad = angle;
        self.drag_prev_angle_rad = angle;
        self.drag_cumulative_angle_rad = 0.0;
        hit
    }

    /// Evaluates cumulative transform deltas from drag start to `world_xy`.
    ///
    /// Returns `None` when not actively dragging or when `world_xy` contains non-finite coordinates.
    pub fn update_drag(
        &mut self,
        world_xy: [f32; 2],
        metrics: &Gizmo2DScreenMetrics,
    ) -> Option<Gizmo2DDelta> {
        if !self.dragging
            || self.active_axis == ActiveAxis2D::None
            || !world_xy[0].is_finite()
            || !world_xy[1].is_finite()
        {
            return None;
        }

        let (rx, uy) = self.basis_axes();
        let diff = [
            world_xy[0] - self.drag_start_world[0],
            world_xy[1] - self.drag_start_world[1],
        ];

        match self.mode {
            GizmoMode::Pan | GizmoMode::Select => None,
            GizmoMode::Translate => match self.active_axis {
                ActiveAxis2D::X => {
                    let proj = dot2(diff, rx);
                    Some(Gizmo2DDelta::Translate([rx[0] * proj, rx[1] * proj]))
                }
                ActiveAxis2D::Y => {
                    let proj = dot2(diff, uy);
                    Some(Gizmo2DDelta::Translate([uy[0] * proj, uy[1] * proj]))
                }
                ActiveAxis2D::XY => Some(Gizmo2DDelta::Translate(diff)),
                _ => None,
            },
            GizmoMode::Rotate => {
                if self.active_axis != ActiveAxis2D::ZRing {
                    return None;
                }
                let dx = world_xy[0] - metrics.origin[0];
                let dy = world_xy[1] - metrics.origin[1];
                if dx * dx + dy * dy <= 1e-8 {
                    return Some(Gizmo2DDelta::RotateRad(self.drag_cumulative_angle_rad));
                }
                let cur_angle = dy.atan2(dx);
                let step = wrap_angle_diff(self.drag_prev_angle_rad, cur_angle);
                self.drag_prev_angle_rad = cur_angle;
                self.drag_cumulative_angle_rad += step;
                Some(Gizmo2DDelta::RotateRad(self.drag_cumulative_angle_rad))
            }
            GizmoMode::Scale => {
                let len = metrics.axis_len.max(1e-4);
                match self.active_axis {
                    ActiveAxis2D::X => {
                        let fx = (1.0 + dot2(diff, rx) / len).clamp(0.01, 100.0);
                        Some(Gizmo2DDelta::Scale([fx, 1.0]))
                    }
                    ActiveAxis2D::Y => {
                        let fy = (1.0 + dot2(diff, uy) / len).clamp(0.01, 100.0);
                        Some(Gizmo2DDelta::Scale([1.0, fy]))
                    }
                    ActiveAxis2D::Uniform => {
                        let diag = [
                            (rx[0] + uy[0]) * std::f32::consts::FRAC_1_SQRT_2,
                            (rx[1] + uy[1]) * std::f32::consts::FRAC_1_SQRT_2,
                        ];
                        let f = (1.0 + dot2(diff, diag) / len).clamp(0.01, 100.0);
                        Some(Gizmo2DDelta::Scale([f, f]))
                    }
                    _ => None,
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
    fn test_drag_translate_rotate_unwrap_and_scale_clamping() {
        let mut g = Gizmo2D::new();
        let metrics = Gizmo2DScreenMetrics::from_viewport([0.0, 0.0], 10.0, 720.0);

        // Constrained X translate under rotated Local basis (90 deg -> local X points +Y)
        g.sync_config(
            GizmoMode::Translate,
            GizmoSpace::Local,
            std::f32::consts::FRAC_PI_2,
        );
        assert_eq!(
            g.begin_drag([0.0, metrics.axis_len * 0.7], &metrics),
            ActiveAxis2D::X
        );
        let Some(Gizmo2DDelta::Translate(t)) = g.update_drag([5.0, 2.0], &metrics) else {
            panic!("Expected Translate delta");
        };
        assert!(t[0].abs() < 1e-4);
        assert!((t[1] - (2.0 - metrics.axis_len * 0.7)).abs() < 1e-4);
        g.end_drag();

        // Continuous Z rotation crossing +/-PI boundary accumulates smoothly > PI.
        g.sync_config(GizmoMode::Rotate, GizmoSpace::World, 0.0);
        assert_eq!(
            g.begin_drag([-metrics.axis_len, 0.0], &metrics),
            ActiveAxis2D::ZRing
        );
        let _ = g.update_drag([0.0, -metrics.axis_len], &metrics);
        let Some(Gizmo2DDelta::RotateRad(rot)) = g.update_drag([metrics.axis_len, 0.0], &metrics)
        else {
            panic!("Expected RotateRad delta");
        };
        assert!((rot - std::f32::consts::PI).abs() < 1e-3);
        g.end_drag();

        // Extreme negative scale drag clamps safely above zero instead of inverting to singular.
        g.sync_config(GizmoMode::Scale, GizmoSpace::World, 0.0);
        assert_eq!(
            g.begin_drag([metrics.axis_len * 0.7, 0.0], &metrics),
            ActiveAxis2D::X
        );
        let Some(Gizmo2DDelta::Scale(s)) = g.update_drag([-1000.0, 0.0], &metrics) else {
            panic!("Expected Scale delta");
        };
        assert_eq!(s, [0.01, 1.0]);
        assert_eq!(g.update_drag([f32::NAN, 0.0], &metrics), None);
    }
}
