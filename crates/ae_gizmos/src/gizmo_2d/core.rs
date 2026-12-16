// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-free planar `Vec2` 2D transform gizmo state machine.
//!
//! Tracks active tool mode (`Pan`/`Select`/`Translate`/`Rotate`/`Scale`), Local vs World axis
//! orientation (`entity_angle_rad`), hovered handle, and drag lifecycle cleanly in XY space.

use super::types::ActiveAxis2D;
use crate::transform_gizmo::{GizmoMode, GizmoSpace};

/// Stateful CPU controller for planar 2D viewport transform handles.
#[derive(Debug, Clone, PartialEq)]
pub struct Gizmo2D {
    /// Active editor tool mode governing handle visibility (`Translate`, `Rotate`, `Scale`).
    pub mode: GizmoMode,
    /// Coordinate basis (`World` axis-aligned or `Local` rotated by `entity_angle_rad`).
    pub space: GizmoSpace,
    /// Active entity Z-axis orientation in radians (`0.0` when non-finite).
    pub entity_angle_rad: f32,
    /// Handle currently highlighted under the pointer.
    pub hovered_axis: ActiveAxis2D,
    /// Handle actively captured by an ongoing drag operation.
    pub active_axis: ActiveAxis2D,
    /// Drag start pointer position in 2D world XY coordinates.
    pub drag_start_world: [f32; 2],
    /// Drag start pointer angle (`atan2`) relative to gizmo origin in radians for `Rotate` mode.
    pub drag_start_angle_rad: f32,
    /// Previous frame pointer angle (`atan2`) for wrap-free continuous `Rotate` accumulation.
    pub drag_prev_angle_rad: f32,
    /// Cumulative signed rotation angle delta in radians during an active `Rotate` drag.
    pub drag_cumulative_angle_rad: f32,
    /// True while a 2D transform handle drag is in progress.
    pub dragging: bool,
}

impl Default for Gizmo2D {
    fn default() -> Self {
        Self::new()
    }
}

impl Gizmo2D {
    /// Creates an idle 2D gizmo controller defaulting to `Select` mode and `Local` space.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: GizmoMode::Select,
            space: GizmoSpace::Local,
            entity_angle_rad: 0.0,
            hovered_axis: ActiveAxis2D::None,
            active_axis: ActiveAxis2D::None,
            drag_start_world: [0.0, 0.0],
            drag_start_angle_rad: 0.0,
            drag_prev_angle_rad: 0.0,
            drag_cumulative_angle_rad: 0.0,
            dragging: false,
        }
    }

    /// Synchronizes tool mode, coordinate space, and finite-sanitized Z angle in radians.
    pub fn sync_config(&mut self, mode: GizmoMode, space: GizmoSpace, entity_angle_rad: f32) {
        if self.mode != mode {
            self.end_drag();
            self.hovered_axis = ActiveAxis2D::None;
        }
        self.mode = mode;
        self.space = space;
        self.entity_angle_rad = if entity_angle_rad.is_finite() {
            entity_angle_rad
        } else {
            0.0
        };
    }

    /// Returns `true` when `mode` draws interactive transform handles (`Translate`, `Rotate`, `Scale`).
    #[inline]
    #[must_use]
    pub const fn shows_handles(&self) -> bool {
        matches!(
            self.mode,
            GizmoMode::Translate | GizmoMode::Rotate | GizmoMode::Scale
        )
    }

    /// Returns the orthonormal `(right, up)` 2D axis basis in world XY coordinates.
    ///
    /// Always returns canonical `([1, 0], [0, 1])` in `Rotate` mode or `GizmoSpace::World`,
    /// or rotated axes matching `entity_angle_rad` in `GizmoSpace::Local`.
    #[must_use]
    pub fn basis_axes(&self) -> ([f32; 2], [f32; 2]) {
        if self.space == GizmoSpace::World || self.mode == GizmoMode::Rotate {
            return ([1.0, 0.0], [0.0, 1.0]);
        }
        let (sin_a, cos_a) = self.entity_angle_rad.sin_cos();
        ([cos_a, sin_a], [-sin_a, cos_a])
    }

    /// Terminates any active handle drag cleanly without mutating mode or space.
    pub fn end_drag(&mut self) {
        self.dragging = false;
        self.active_axis = ActiveAxis2D::None;
        self.drag_cumulative_angle_rad = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gizmo_2d::Gizmo2DScreenMetrics;

    #[test]
    fn test_gizmo_2d_config_sanitization_and_basis_axes() {
        let mut g = Gizmo2D::new();
        assert!(!g.shows_handles());
        g.sync_config(GizmoMode::Pan, GizmoSpace::Local, f32::NAN);
        assert!(!g.shows_handles());
        assert_eq!(g.entity_angle_rad, 0.0);

        g.sync_config(
            GizmoMode::Translate,
            GizmoSpace::Local,
            std::f32::consts::FRAC_PI_2,
        );
        assert!(g.shows_handles());
        let (rx, uy) = g.basis_axes();
        assert!(rx[0].abs() < 1e-5 && (rx[1] - 1.0).abs() < 1e-5);
        assert!((uy[0] + 1.0).abs() < 1e-5 && uy[1].abs() < 1e-5);

        let invalid =
            Gizmo2DScreenMetrics::from_viewport([f32::NAN, f32::INFINITY], -2.0, f32::NAN);
        assert_eq!(invalid.origin, [0.0, 0.0]);
        assert!(invalid.axis_len.is_finite() && invalid.axis_len > 0.0);
        assert!(invalid.pick_radius.is_finite() && invalid.pick_radius > 0.0);
    }
}
