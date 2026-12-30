// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Input descriptors, projection metadata, world-space AABB, and reusable scratch buffers
//! for allocation-free steady-state ribbon tessellation.

use crate::vertex::{LineLightingVertex, LineUv1Vertex, LineVertex};
use ae_plugin_api::{
    LineAlignment, LineCapStyle, LineColorGradient, LineCornerStyle, LineCrossSection,
    LineLightingMode, LinePointAttributes, LineSpace, LineSubdivision, LineTextureMode,
    LineTwistCurve, LineWidthCurve, LineWidthMode,
};
use glam::{Mat4, Vec3};

/// World-space axis-aligned bounding box inflated by maximum local ribbon width.
///
/// Used both for camera frustum culling and for `LineSpace::World` transparent sorting so lines
/// whose entity `Transform` sits at `(0, 0, 0)` still sort by their actual geometry center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineAabb {
    /// Minimum corner coordinates `[x, y, z]`.
    pub min: Vec3,
    /// Maximum corner coordinates `[x, y, z]`.
    pub max: Vec3,
}

impl LineAabb {
    /// Empty inverted sentinel ready to absorb points via [`Self::include_sphere`].
    pub const EMPTY: Self = Self {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };

    /// Expands the bounding box to enclose a sphere centered at `point` with `radius`.
    #[inline]
    pub fn include_sphere(&mut self, point: Vec3, radius: f32) {
        let r = if radius.is_finite() && radius > 0.0 {
            radius
        } else {
            0.0
        };
        let ext = Vec3::splat(r);
        self.min = self.min.min(point - ext);
        self.max = self.max.max(point + ext);
    }

    /// Returns `true` when at least one finite sphere was included.
    #[inline]
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.min.is_finite()
            && self.max.is_finite()
            && self.min.x <= self.max.x
            && self.min.y <= self.max.y
            && self.min.z <= self.max.z
    }

    /// Returns the bounding box geometric center, or `Vec3::ZERO` when empty.
    #[inline]
    #[must_use]
    pub fn center(&self) -> Vec3 {
        if self.is_valid() {
            (self.min + self.max) * 0.5
        } else {
            Vec3::ZERO
        }
    }
}

/// Camera projection model used to convert between world units and screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineProjection {
    /// Perspective projection with vertical field of view in radians (`fov_y_rad`).
    Perspective {
        /// Vertical field of view in radians (`0 < fov_y_rad < PI`).
        fov_y_rad: f32,
    },
    /// Orthographic projection spanning `ortho_height` world units vertically.
    Orthographic {
        /// Full vertical span in world units (`> 0.0`).
        ortho_height: f32,
    },
}

/// Per-view camera parameters supplied during tessellation.
///
/// Separate views (main editor viewport, play preview, reflection probes, split-screen, and
/// individual CSM shadow cascades) supply distinct [`LineViewParams`] so `View`-aligned ribbons
/// remain correctly oriented across every pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineViewParams {
    /// Camera world position (or virtual anchor for directional shadow cascades).
    pub camera_pos: Vec3,
    /// Unit forward direction pointing away from the camera (or along directional light).
    pub camera_forward: Vec3,
    /// Unit camera up vector used as fallback when tangents run parallel to view rays.
    pub camera_up: Vec3,
    /// Active viewport height in physical pixels (used for `ScreenPixels` & `min_screen_width_px`).
    pub viewport_height_px: f32,
    /// Active projection parameters.
    pub projection: LineProjection,
    /// When `true`, `View` mode aligns tangents against `-camera_forward` (orthographic / shadow)
    /// rather than per-vertex radial rays from `camera_pos`.
    pub directional_billboard: bool,
}

impl Default for LineViewParams {
    fn default() -> Self {
        Self {
            camera_pos: Vec3::new(0.0, 0.0, 10.0),
            camera_forward: Vec3::NEG_Z,
            camera_up: Vec3::Y,
            viewport_height_px: 1080.0,
            projection: LineProjection::Perspective {
                fov_y_rad: core::f32::consts::FRAC_PI_3,
            },
            directional_billboard: false,
        }
    }
}

impl LineViewParams {
    /// Returns pixels per world unit at `point`, clamped strictly positive to avoid division by zero.
    #[must_use]
    pub fn pixels_per_world_unit(&self, point: Vec3) -> f32 {
        let vp_h = if self.viewport_height_px.is_finite() && self.viewport_height_px > 1.0 {
            self.viewport_height_px
        } else {
            1.0
        };
        match self.projection {
            LineProjection::Orthographic { ortho_height } => {
                let h = if ortho_height.is_finite() && ortho_height > 1e-4 {
                    ortho_height
                } else {
                    1.0
                };
                vp_h / h
            }
            LineProjection::Perspective { fov_y_rad } => {
                let fov = if fov_y_rad.is_finite() {
                    fov_y_rad.clamp(0.01, core::f32::consts::PI - 0.01)
                } else {
                    core::f32::consts::FRAC_PI_3
                };
                let fwd = self.camera_forward.normalize_or(Vec3::NEG_Z);
                let depth = (point - self.camera_pos).dot(fwd).max(1e-3);
                let world_h = 2.0 * depth * (fov * 0.5).tan();
                vp_h / world_h.max(1e-4)
            }
        }
    }
}

/// Borrowed component-agnostic input descriptor for [`crate::tessellate_ribbon`].
///
/// Decoupling the tessellator from ECS storage allows future `TrailRenderer` ring buffers,
/// viewport previews, and bake utilities to invoke the exact same tessellation pipeline.
#[derive(Debug, Clone, Copy)]
pub struct LineRibbonInput<'a> {
    /// Raw control points.
    pub points: &'a [[f32; 3]],
    /// Entity world transform matrix (used when `space == LineSpace::Local` or `TransformZ`).
    pub world_matrix: Mat4,
    /// Coordinate space interpreting `points`.
    pub space: LineSpace,
    /// Whether `Transform.scale` scales ribbon width in `Local` space.
    pub scale_width_with_transform: bool,
    /// Connects the final point back to the first with duplicated seam UVs.
    pub closed_loop: bool,
    /// Normal orientation strategy.
    pub alignment: LineAlignment,
    /// Width unit mode.
    pub width_mode: LineWidthMode,
    /// Global width multiplier.
    pub width_multiplier: f32,
    /// Sub-pixel anti-aliasing floor in pixels (`0.0` disables).
    pub min_screen_width_px: f32,
    /// Normalized width curve across `t ∈ [0.0, 1.0]`.
    pub width_curve: &'a LineWidthCurve,
    /// Linear HDR RGBA gradient across `t ∈ [0.0, 1.0]`.
    pub color_gradient: &'a LineColorGradient,
    /// Lighting mode (enables optional `LineLightingVertex` stream when `Lit`).
    pub lighting_mode: LineLightingMode,
    /// Interior corner join geometry.
    pub corner_style: LineCornerStyle,
    /// Open-endpoint cap geometry.
    pub cap_style: LineCapStyle,
    /// Longitudinal UV mapping strategy.
    pub texture_mode: LineTextureMode,
    /// Secondary longitudinal UV1 mapping strategy.
    pub uv1_mode: LineTextureMode,
    /// Curve subdivision strategy.
    pub subdivision: LineSubdivision,
    /// Cross-section geometry swept along the spine.
    pub cross_section: &'a LineCrossSection,
    /// Optional per-control-point overrides parallel to `points`.
    pub point_attributes: &'a [LinePointAttributes],
    /// Global signed twist angle curve (radians) evaluated along `t ∈ [0.0, 1.0]`.
    pub twist_curve: &'a LineTwistCurve,
}

/// Capacity-retaining scratch buffers reused across frames for zero steady-state heap allocation.
#[derive(Debug, Default)]
pub struct LineScratchBuffer {
    pub(crate) sanitized_pts: Vec<Vec3>,
    pub(crate) sanitized_src_indices: Vec<usize>,
    pub(crate) spine_pts: Vec<Vec3>,
    pub(crate) spine_src_t: Vec<f32>,
    pub(crate) arc_lengths: Vec<f32>,
    pub(crate) tangents: Vec<Vec3>,
    pub(crate) normals: Vec<Vec3>,
    pub(crate) sides: Vec<Vec3>,
    pub(crate) twist_rads: Vec<f32>,
    pub(crate) half_widths: Vec<f32>,
    pub(crate) colors: Vec<[f32; 4]>,
    pub(crate) u_coords: Vec<f32>,
    pub(crate) uv1_coords: Vec<f32>,
    pub(crate) adaptive_stack: Vec<(f32, f32, u8)>,
    pub(crate) profile_scratch: Vec<[f32; 2]>,
    pub(crate) profile_v_coords: Vec<f32>,
    pub(crate) current_u1: f32,
    /// Output base ribbon vertices (`32` B each).
    pub vertices: Vec<LineVertex>,
    /// Output optional lighting stream (`16` B each; empty for `Unlit` lines).
    pub lighting_vertices: Vec<LineLightingVertex>,
    /// Output secondary UV1 vertex stream (`8` B each; aligned with `vertices`).
    pub uv1_vertices: Vec<LineUv1Vertex>,
    /// Output triangle list indices (`u32`).
    pub indices: Vec<u32>,
}

impl LineScratchBuffer {
    /// Creates an empty scratch buffer ready for reuse.
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all internal and output slices while retaining heap capacities.
    pub fn clear(&mut self) {
        self.sanitized_pts.clear();
        self.sanitized_src_indices.clear();
        self.spine_pts.clear();
        self.spine_src_t.clear();
        self.arc_lengths.clear();
        self.tangents.clear();
        self.normals.clear();
        self.sides.clear();
        self.twist_rads.clear();
        self.half_widths.clear();
        self.colors.clear();
        self.u_coords.clear();
        self.uv1_coords.clear();
        self.adaptive_stack.clear();
        self.profile_scratch.clear();
        self.profile_v_coords.clear();
        self.current_u1 = 0.0;
        self.vertices.clear();
        self.lighting_vertices.clear();
        self.uv1_vertices.clear();
        self.indices.clear();
    }

    /// Returns total allocated element capacity across all internal/output vectors (used in tests).
    #[must_use]
    pub fn total_capacity_elements(&self) -> usize {
        self.sanitized_pts.capacity()
            + self.sanitized_src_indices.capacity()
            + self.spine_pts.capacity()
            + self.spine_src_t.capacity()
            + self.arc_lengths.capacity()
            + self.tangents.capacity()
            + self.normals.capacity()
            + self.sides.capacity()
            + self.twist_rads.capacity()
            + self.half_widths.capacity()
            + self.colors.capacity()
            + self.u_coords.capacity()
            + self.uv1_coords.capacity()
            + self.adaptive_stack.capacity()
            + self.profile_scratch.capacity()
            + self.profile_v_coords.capacity()
            + self.vertices.capacity()
            + self.lighting_vertices.capacity()
            + self.uv1_vertices.capacity()
            + self.indices.capacity()
    }
}

/// Summary statistics returned by [`crate::tessellate_ribbon`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineTessellationStats {
    /// Inflated world-space bounding box enclosing all emitted vertices.
    pub aabb: LineAabb,
    /// Total arc length along the tessellated spine in world units.
    pub total_arc_length: f32,
    /// Number of emitted [`LineVertex`] entries.
    pub vertex_count: usize,
    /// Number of emitted triangle indices (`3 * triangle_count`).
    pub index_count: usize,
}
