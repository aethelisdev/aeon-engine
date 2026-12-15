// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure safe Rapier2D `SharedShape` construction with VHACD concave decomposition,
//! uniform `edge_radius`, negative-scale winding preservation, and entity scale caching.

use std::collections::BTreeMap;

use ae_plugin_api::{ColliderShape2D, CompoundPart2D};
use glam::Vec2;
use rapier2d::parry::shape::{Compound, CompoundFlags};
use rapier2d::parry::transformation::vhacd::{VHACD, VHACDParameters};
use rapier2d::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MIN_EXTENT: f32 = 1e-4;
const MIN_POLYGON_AREA_TWICE: f32 = 1e-6;

/// Errors returned when validating and compiling a [`ColliderShape2D`] into Rapier geometry.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ShapeBuildError2D {
    /// Geometry contains `NaN` or infinite coordinates/extents/radii.
    #[error("shape geometry contains non-finite float values")]
    NonFiniteFloat,
    /// Radius or half-extent is zero or negative.
    #[error("shape dimension must be strictly positive")]
    NonPositiveDimension,
    /// `edge_radius` is negative or non-finite.
    #[error("shape edge_radius must be finite and non-negative")]
    InvalidEdgeRadius,
    /// Polygon, hull, or polyline lacks the minimum vertex count.
    #[error("shape requires more vertices")]
    InsufficientVertices,
    /// Polygon has zero area or collinear/degenerate outline that produces no valid convex hulls.
    #[error("polygon geometry is degenerate or has zero signed area")]
    DegeneratePolygon,
    /// Compound shape contained zero valid sub-shapes.
    #[error("compound shape contains no valid non-degenerate sub-shapes")]
    EmptyCompound,
    /// Multi-chunk `CompositeGrid` requires chunk-level management via `CompositeGridCache2D`.
    #[error("CompositeGrid shapes must be built through CompositeGridCache2D")]
    CompositeRequiresChunkCache,
}

/// Deterministic per-entity scale cache preventing redundant Rapier shape rebuilds on idle frames.
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct ShapeScaleCache2D {
    cached_scales: BTreeMap<u64, [u32; 2]>,
}

impl ShapeScaleCache2D {
    /// Checks whether `scale` changed bitwise for `entity_bits` and updates the cached entry if so.
    pub fn check_and_update(&mut self, entity_bits: u64, scale: Vec2) -> bool {
        let bits = [scale.x.to_bits(), scale.y.to_bits()];
        match self.cached_scales.get(&entity_bits).copied() {
            Some(prev) if prev == bits => false,
            _ => {
                self.cached_scales.insert(entity_bits, bits);
                true
            }
        }
    }

    /// Removes the cached scale for a despawned or collider-stripped entity.
    pub fn remove(&mut self, entity_bits: u64) {
        self.cached_scales.remove(&entity_bits);
    }

    /// Clears all cached entity scales.
    pub fn clear(&mut self) {
        self.cached_scales.clear();
    }
}

fn validate_scale(scale: Vec2) -> Result<Vec2, ShapeBuildError2D> {
    if !scale.x.is_finite() || !scale.y.is_finite() {
        return Err(ShapeBuildError2D::NonFiniteFloat);
    }
    if scale.x.abs() < MIN_EXTENT || scale.y.abs() < MIN_EXTENT {
        return Err(ShapeBuildError2D::NonPositiveDimension);
    }
    Ok(scale)
}

fn validate_edge_radius(edge_radius: f32) -> Result<f32, ShapeBuildError2D> {
    if !edge_radius.is_finite() || edge_radius < 0.0 {
        return Err(ShapeBuildError2D::InvalidEdgeRadius);
    }
    Ok(edge_radius)
}

fn signed_area_twice(pts: &[Vec2]) -> f32 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f32;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    sum
}

fn is_convex_ccw(pts: &[Vec2]) -> bool {
    let n = pts.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let c = pts[(i + 2) % n];
        let ab = b - a;
        let bc = c - b;
        if ab.perp_dot(bc) < -1e-6 {
            return false;
        }
    }
    true
}

/// Compiles a pre-scaled 2D CCW point ring cleanly into a convex primitive or VHACD compound,
/// enforcing `CompoundFlags::FIX_INTERNAL_EDGES` without ever panicking on degenerate inputs.
pub(crate) fn build_polygon_shape(
    pts: &[Vec2],
    edge_radius: f32,
) -> Result<SharedShape, ShapeBuildError2D> {
    if pts.len() < 3 {
        return Err(ShapeBuildError2D::InsufficientVertices);
    }
    if pts.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err(ShapeBuildError2D::NonFiniteFloat);
    }
    let radius = validate_edge_radius(edge_radius)?;

    let mut ring = pts.to_vec();
    let area2 = signed_area_twice(&ring);
    if !area2.is_finite() || area2.abs() < MIN_POLYGON_AREA_TWICE {
        return Err(ShapeBuildError2D::DegeneratePolygon);
    }
    if area2 < 0.0 {
        ring.reverse();
    }

    if is_convex_ccw(&ring) {
        let convex = if radius > 1e-5 {
            SharedShape::round_convex_polyline(ring, radius)
        } else {
            SharedShape::convex_polyline(ring)
        };
        return convex.ok_or(ShapeBuildError2D::DegeneratePolygon);
    }

    let indices: Vec<[u32; 2]> = (0..ring.len())
        .map(|i| [i as u32, ((i + 1) % ring.len()) as u32])
        .collect();
    let decomp = VHACD::decompose(&VHACDParameters::default(), &ring, &indices, true);
    let mut parts: Vec<(Pose, SharedShape)> = Vec::new();
    for hull_verts in decomp.compute_exact_convex_hulls(&ring, &indices) {
        if hull_verts.len() < 3 || signed_area_twice(&hull_verts).abs() < MIN_POLYGON_AREA_TWICE {
            continue;
        }
        let convex = if radius > 1e-5 {
            SharedShape::round_convex_polyline(hull_verts, radius)
        } else {
            SharedShape::convex_polyline(hull_verts)
        };
        if let Some(shape) = convex {
            parts.push((Pose::IDENTITY, shape));
        }
    }

    if parts.is_empty() {
        return Err(ShapeBuildError2D::DegeneratePolygon);
    }
    if parts.len() == 1 {
        return Ok(parts.remove(0).1);
    }

    let compound = Compound::with_flags(parts, CompoundFlags::FIX_INTERNAL_EDGES, None);
    Ok(SharedShape::new(compound))
}

fn transform_scaled_points(
    points: &[[f32; 2]],
    scale: Vec2,
) -> Result<Vec<Vec2>, ShapeBuildError2D> {
    let mut pts = Vec::with_capacity(points.len());
    for &[x, y] in points {
        if !x.is_finite() || !y.is_finite() {
            return Err(ShapeBuildError2D::NonFiniteFloat);
        }
        pts.push(Vec2::new(x * scale.x, y * scale.y));
    }
    if scale.x * scale.y < 0.0 {
        pts.reverse();
    }
    Ok(pts)
}

fn append_compound_part(
    out: &mut Vec<(Pose, SharedShape)>,
    part: &CompoundPart2D,
    scale: Vec2,
) -> Result<(), ShapeBuildError2D> {
    if !part.position[0].is_finite()
        || !part.position[1].is_finite()
        || !part.rotation_rad.is_finite()
    {
        return Err(ShapeBuildError2D::NonFiniteFloat);
    }
    let part_pose = Pose::from_parts(
        Vec2::new(part.position[0] * scale.x, part.position[1] * scale.y),
        Rot2::from_angle(if scale.x * scale.y < 0.0 {
            -part.rotation_rad
        } else {
            part.rotation_rad
        }),
    );

    match &part.shape {
        ColliderShape2D::Compound { parts } => {
            for nested in parts {
                let mut nested_out = Vec::new();
                append_compound_part(&mut nested_out, nested, scale)?;
                for (sub_pose, sub_shape) in nested_out {
                    out.push((part_pose * sub_pose, sub_shape));
                }
            }
        }
        ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius,
        } => {
            let radius = validate_edge_radius(*edge_radius)?;
            if vertices.len() < 2 {
                return Err(ShapeBuildError2D::InsufficientVertices);
            }
            let pts = transform_scaled_points(vertices, scale)?;
            let seg_count = if *closed { pts.len() } else { pts.len() - 1 };
            for i in 0..seg_count {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                if (b - a).length_squared() <= 1e-8 {
                    continue;
                }
                let seg = if radius > 1e-5 {
                    SharedShape::capsule(a, b, radius)
                } else {
                    SharedShape::segment(a, b)
                };
                out.push((part_pose, seg));
            }
        }
        other => {
            let built = build_rapier_shape(other, scale)?;
            if let Some(comp) = built.as_compound() {
                for (sub_pose, sub_shape) in comp.shapes() {
                    out.push((part_pose * *sub_pose, sub_shape.clone()));
                }
            } else if built.as_composite_shape().is_none() {
                out.push((part_pose, built));
            } else {
                return Err(ShapeBuildError2D::CompositeRequiresChunkCache);
            }
        }
    }
    Ok(())
}

/// Validates and builds a Rapier [`SharedShape`] from a pure ECS [`ColliderShape2D`].
pub fn build_rapier_shape(
    shape: &ColliderShape2D,
    scale: Vec2,
) -> Result<SharedShape, ShapeBuildError2D> {
    let valid_scale = validate_scale(scale)?;
    let abs_scale = valid_scale.abs();

    match shape {
        ColliderShape2D::Cuboid {
            half_extents,
            edge_radius,
        } => {
            if !half_extents[0].is_finite() || !half_extents[1].is_finite() {
                return Err(ShapeBuildError2D::NonFiniteFloat);
            }
            let radius = validate_edge_radius(*edge_radius)?;
            let hx = half_extents[0] * abs_scale.x;
            let hy = half_extents[1] * abs_scale.y;
            if hx < MIN_EXTENT || hy < MIN_EXTENT {
                return Err(ShapeBuildError2D::NonPositiveDimension);
            }
            Ok(if radius > 1e-5 {
                SharedShape::round_cuboid(hx, hy, radius)
            } else {
                SharedShape::cuboid(hx, hy)
            })
        }
        ColliderShape2D::Circle {
            radius,
            edge_radius,
        } => {
            if !radius.is_finite() {
                return Err(ShapeBuildError2D::NonFiniteFloat);
            }
            let er = validate_edge_radius(*edge_radius)?;
            let scaled = *radius * abs_scale.x.max(abs_scale.y) + er;
            if scaled < MIN_EXTENT {
                return Err(ShapeBuildError2D::NonPositiveDimension);
            }
            Ok(SharedShape::ball(scaled))
        }
        ColliderShape2D::Capsule {
            half_height,
            radius,
            horizontal,
            edge_radius,
        } => {
            if !half_height.is_finite() || !radius.is_finite() {
                return Err(ShapeBuildError2D::NonFiniteFloat);
            }
            let er = validate_edge_radius(*edge_radius)?;
            let (axis_scale, radial_scale) = if *horizontal {
                (abs_scale.x, abs_scale.y)
            } else {
                (abs_scale.y, abs_scale.x)
            };
            let hh = *half_height * axis_scale;
            let r = *radius * radial_scale + er;
            if hh < MIN_EXTENT || r < MIN_EXTENT {
                return Err(ShapeBuildError2D::NonPositiveDimension);
            }
            Ok(if *horizontal {
                SharedShape::capsule_x(hh, r)
            } else {
                SharedShape::capsule_y(hh, r)
            })
        }
        ColliderShape2D::Segment { a, b, edge_radius } => {
            let er = validate_edge_radius(*edge_radius)?;
            let pts = transform_scaled_points(&[*a, *b], valid_scale)?;
            if (pts[1] - pts[0]).length_squared() < 1e-8 {
                return Err(ShapeBuildError2D::NonPositiveDimension);
            }
            Ok(if er > 1e-5 {
                SharedShape::capsule(pts[0], pts[1], er)
            } else {
                SharedShape::segment(pts[0], pts[1])
            })
        }
        ColliderShape2D::Triangle {
            a,
            b,
            c,
            edge_radius,
        } => {
            let er = validate_edge_radius(*edge_radius)?;
            let mut pts = transform_scaled_points(&[*a, *b, *c], valid_scale)?;
            let area2 = signed_area_twice(&pts);
            if !area2.is_finite() || area2.abs() < MIN_POLYGON_AREA_TWICE {
                return Err(ShapeBuildError2D::DegeneratePolygon);
            }
            if area2 < 0.0 {
                pts.swap(1, 2);
            }
            Ok(if er > 1e-5 {
                SharedShape::round_triangle(pts[0], pts[1], pts[2], er)
            } else {
                SharedShape::triangle(pts[0], pts[1], pts[2])
            })
        }
        ColliderShape2D::ConvexPolygon {
            points,
            edge_radius,
        } => {
            if points.len() < 3 {
                return Err(ShapeBuildError2D::InsufficientVertices);
            }
            let er = validate_edge_radius(*edge_radius)?;
            let pts = transform_scaled_points(points, valid_scale)?;
            let hull = if er > 1e-5 {
                SharedShape::round_convex_hull(&pts, er)
            } else {
                SharedShape::convex_hull(&pts)
            };
            let shape = hull.ok_or(ShapeBuildError2D::DegeneratePolygon)?;
            if signed_area_twice(&pts).abs() < MIN_POLYGON_AREA_TWICE
                && let Some(poly) = shape.as_convex_polygon()
                && signed_area_twice(poly.points()).abs() < MIN_POLYGON_AREA_TWICE
            {
                return Err(ShapeBuildError2D::DegeneratePolygon);
            }
            Ok(shape)
        }
        ColliderShape2D::Polygon {
            points,
            edge_radius,
        } => {
            let er = validate_edge_radius(*edge_radius)?;
            if points.len() < 3 {
                return Err(ShapeBuildError2D::InsufficientVertices);
            }
            let pts = transform_scaled_points(points, valid_scale)?;
            build_polygon_shape(&pts, er)
        }
        ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius,
        } => {
            if vertices.len() < 2 {
                return Err(ShapeBuildError2D::InsufficientVertices);
            }
            let er = validate_edge_radius(*edge_radius)?;
            let pts = transform_scaled_points(vertices, valid_scale)?;
            let seg_count = if *closed { pts.len() } else { pts.len() - 1 };
            if seg_count == 0 {
                return Err(ShapeBuildError2D::InsufficientVertices);
            }
            if er > 1e-5 {
                let mut capsules = Vec::with_capacity(seg_count);
                for i in 0..seg_count {
                    let p0 = pts[i];
                    let p1 = pts[(i + 1) % pts.len()];
                    if (p1 - p0).length_squared() > 1e-8 {
                        capsules.push((Pose::IDENTITY, SharedShape::capsule(p0, p1, er)));
                    }
                }
                if capsules.is_empty() {
                    return Err(ShapeBuildError2D::DegeneratePolygon);
                }
                return Ok(SharedShape::compound(capsules));
            }

            let mut indices = Vec::with_capacity(seg_count);
            for i in 0..seg_count {
                let p0 = pts[i];
                let p1 = pts[(i + 1) % pts.len()];
                if (p1 - p0).length_squared() > 1e-8 {
                    indices.push([i as u32, ((i + 1) % pts.len()) as u32]);
                }
            }
            if indices.is_empty() {
                return Err(ShapeBuildError2D::DegeneratePolygon);
            }
            Ok(SharedShape::polyline(pts, Some(indices)))
        }
        ColliderShape2D::CompositeGrid { .. } => {
            Err(ShapeBuildError2D::CompositeRequiresChunkCache)
        }
        ColliderShape2D::Compound { parts } => {
            let mut flat = Vec::new();
            for part in parts {
                append_compound_part(&mut flat, part, valid_scale)?;
            }
            if flat.is_empty() {
                return Err(ShapeBuildError2D::EmptyCompound);
            }
            if flat.len() == 1 && flat[0].0 == Pose::IDENTITY {
                return Ok(flat.remove(0).1);
            }
            let compound = Compound::with_flags(flat, CompoundFlags::FIX_INTERNAL_EDGES, None);
            Ok(SharedShape::new(compound))
        }
    }
}
