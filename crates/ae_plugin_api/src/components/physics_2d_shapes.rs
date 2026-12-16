// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime planar sizing and validation helpers for parametric [`ColliderShape2D`] variants
//! (`Cuboid`, `Circle`, and `Capsule`) shared across physics sync, scripts, and the host cache.

use super::physics_2d::ColliderShape2D;

/// Minimum strictly positive full planar extent (`w` or `h`) accepted for runtime collider sizing.
pub const MIN_COLLIDER_EXTENT_2D: f32 = 1e-4;

fn is_valid_planar_size(size: [f32; 2]) -> bool {
    size[0].is_finite()
        && size[1].is_finite()
        && size[0] >= MIN_COLLIDER_EXTENT_2D
        && size[1] >= MIN_COLLIDER_EXTENT_2D
}

impl ColliderShape2D {
    /// Returns full world-local `[width, height]` extents for parametric collider shapes
    /// (`Cuboid`, `Circle`, `Capsule`), or `None` for non-parametric shapes (`Polygon`, `CompositeGrid`, etc.).
    #[must_use]
    pub fn planar_size(&self) -> Option<[f32; 2]> {
        match *self {
            Self::Cuboid { half_extents, .. } => {
                Some([half_extents[0] * 2.0, half_extents[1] * 2.0])
            }
            Self::Circle { radius, .. } => {
                let d = radius * 2.0;
                Some([d, d])
            }
            Self::Capsule {
                half_height,
                radius,
                horizontal,
                ..
            } => {
                let axial = (half_height + radius) * 2.0;
                let diam = radius * 2.0;
                if horizontal {
                    Some([axial, diam])
                } else {
                    Some([diam, axial])
                }
            }
            Self::Segment { .. }
            | Self::Triangle { .. }
            | Self::ConvexPolygon { .. }
            | Self::Polygon { .. }
            | Self::Polyline { .. }
            | Self::CompositeGrid { .. }
            | Self::Compound { .. } => None,
        }
    }

    /// Updates parametric `Cuboid`, `Circle`, or `Capsule` dimensions to full `[width, height]` `size`.
    ///
    /// Rejects non-finite or collapsed (`< MIN_COLLIDER_EXTENT_2D`) sizes and returns `false` on
    /// non-parametric shapes without mutating `self`.
    pub fn resize_planar(&mut self, size: [f32; 2]) -> bool {
        if !is_valid_planar_size(size) {
            return false;
        }
        match self {
            Self::Cuboid { half_extents, .. } => {
                *half_extents = [size[0] * 0.5, size[1] * 0.5];
                true
            }
            Self::Circle { radius, .. } => {
                *radius = size[0].max(size[1]) * 0.5;
                true
            }
            Self::Capsule {
                half_height,
                radius,
                horizontal,
                ..
            } => {
                let (axial, diam) = if *horizontal {
                    (size[0], size[1])
                } else {
                    (size[1], size[0])
                };
                let new_r = diam * 0.5;
                *radius = new_r;
                *half_height = (axial * 0.5 - new_r).max(0.0);
                true
            }
            Self::Segment { .. }
            | Self::Triangle { .. }
            | Self::ConvexPolygon { .. }
            | Self::Polygon { .. }
            | Self::Polyline { .. }
            | Self::CompositeGrid { .. }
            | Self::Compound { .. } => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planar_size_roundtrips_parametric_shapes() {
        let mut box_shape = ColliderShape2D::Cuboid {
            half_extents: [0.5, 1.0],
            edge_radius: 0.0,
        };
        assert_eq!(box_shape.planar_size(), Some([1.0, 2.0]));
        assert!(box_shape.resize_planar([3.0, 5.0]));
        assert_eq!(box_shape.planar_size(), Some([3.0, 5.0]));

        let mut circle = ColliderShape2D::Circle {
            radius: 0.5,
            edge_radius: 0.0,
        };
        assert!(circle.resize_planar([2.0, 4.0]));
        assert_eq!(circle.planar_size(), Some([4.0, 4.0]));

        let mut vert_cap = ColliderShape2D::Capsule {
            half_height: 0.5,
            radius: 0.25,
            horizontal: false,
            edge_radius: 0.0,
        };
        assert_eq!(vert_cap.planar_size(), Some([0.5, 1.5]));
        assert!(vert_cap.resize_planar([1.0, 3.0]));
        assert_eq!(vert_cap.planar_size(), Some([1.0, 3.0]));

        let mut horiz_cap = ColliderShape2D::Capsule {
            half_height: 0.5,
            radius: 0.25,
            horizontal: true,
            edge_radius: 0.0,
        };
        assert!(horiz_cap.resize_planar([4.0, 1.0]));
        assert_eq!(horiz_cap.planar_size(), Some([4.0, 1.0]));
    }

    #[test]
    fn planar_resize_rejects_invalid_and_non_parametric_shapes() {
        let mut box_shape = ColliderShape2D::default();
        assert!(!box_shape.resize_planar([f32::NAN, 1.0]));
        assert!(!box_shape.resize_planar([1.0, f32::INFINITY]));
        assert!(!box_shape.resize_planar([0.0, 2.0]));
        assert!(!box_shape.resize_planar([2.0, -1.0]));
        assert_eq!(box_shape.planar_size(), Some([1.0, 1.0]));

        let mut poly = ColliderShape2D::Polygon {
            points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            edge_radius: 0.0,
        };
        assert_eq!(poly.planar_size(), None);
        assert!(!poly.resize_planar([2.0, 2.0]));
    }
}
