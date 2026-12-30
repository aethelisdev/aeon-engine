// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Strongly-typed enums and rendering mode contracts for [`crate::LineRenderer`].
//!
//! Centralizes render-pass classification (`Opaque`/`Cutout` vs transparent), shadow modes,
//! coordinate spaces, alignment frames, corner/cap join styles, and texture wrapping rules
//! so CPU tessellation, GPU pipelines, and editor controls share one authoritative definition.

use crate::EntityGuid;
use crate::components::ui::element::sanitize_finite;
use serde::{Deserialize, Serialize};

/// Rendering and blending strategy for a [`crate::LineRenderer`] ribbon.
///
/// `Opaque` and `Cutout` execute inside the main forward pass with `depth_write_enabled = true`,
/// participating in SSAO, SSR, Z-prepass, and volumetric fog. The remaining variants execute in
/// the unified read-only depth transparent pass sorted by `linear_distance + sorting_fudge`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum LineRenderMode {
    /// Writes scene depth (`depth_write = true`) without blending; participates in SSAO/SSR/fog.
    Opaque,
    /// Alpha-tested depth-writing mode discarding fragments below `alpha_cutoff` in `[0.0, 1.0]`.
    Cutout {
        /// Alpha discard threshold clamped to `[0.0, 1.0]`.
        alpha_cutoff: f32,
    },
    /// Premultiplied hardware blend (`One, OneMinusSrcAlpha`) fading emissive with gradient alpha.
    #[default]
    Alpha,
    /// Premultiplied hardware blend allowing opaque (`a = 1`) and additive glow (`a = 0, rgb > 0`).
    Premultiplied,
    /// Additive hardware blend (`One, One`) fading emissive with gradient alpha.
    Additive,
}

impl LineRenderMode {
    /// Returns `true` when this mode draws in the sorted transparent pass with read-only depth.
    #[inline]
    #[must_use]
    pub const fn is_transparent(self) -> bool {
        matches!(self, Self::Alpha | Self::Premultiplied | Self::Additive)
    }

    /// Returns `true` when this mode writes depth during the main opaque/cutout forward pass.
    #[inline]
    #[must_use]
    pub const fn writes_depth(self) -> bool {
        matches!(self, Self::Opaque | Self::Cutout { .. })
    }

    /// Returns `true` when the shader should decouple RGB weight from `vertex_color.a`
    /// (`Premultiplied` mode allowing pure additive glow at `a = 0`).
    #[inline]
    #[must_use]
    pub const fn is_premultiplied_mode(self) -> bool {
        matches!(self, Self::Premultiplied)
    }

    /// Returns the sanitized alpha cutoff threshold when `self` is [`Self::Cutout`].
    ///
    /// Non-finite values default to `0.5` and out-of-range values clamp to `[0.0, 1.0]`.
    #[inline]
    #[must_use]
    pub const fn cutout_threshold(self) -> Option<f32> {
        match self {
            Self::Cutout { alpha_cutoff } => {
                let finite = sanitize_finite(alpha_cutoff, 0.5);
                if finite < 0.0 {
                    Some(0.0)
                } else if finite > 1.0 {
                    Some(1.0)
                } else {
                    Some(finite)
                }
            }
            Self::Opaque | Self::Alpha | Self::Premultiplied | Self::Additive => None,
        }
    }
}

/// Shadow-casting policy for a [`crate::LineRenderer`] in 3D shadow cascade passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineShadowMode {
    /// Does not render into shadow maps.
    #[default]
    Off,
    /// Casts shadows using standard back-face culling.
    On,
    /// Casts shadows with face culling disabled so thin ribbons block light from any angle.
    TwoSided,
    /// Excluded from color rendering and rendered exclusively into `ShadowDepth` passes.
    ShadowsOnly,
}

impl LineShadowMode {
    /// Returns `true` when this line participates in `ShadowDepth` passes.
    #[inline]
    #[must_use]
    pub const fn casts_shadows(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Returns `true` when shadow rasterization should disable backface culling.
    #[inline]
    #[must_use]
    pub const fn is_two_sided_shadow(self) -> bool {
        matches!(self, Self::TwoSided)
    }

    /// Returns `true` when color rendering should be skipped while preserving shadow casting.
    #[inline]
    #[must_use]
    pub const fn is_shadows_only(self) -> bool {
        matches!(self, Self::ShadowsOnly)
    }
}

/// Stencil mask visibility contract for 2D/3D mask layers.
///
/// Hardware stencil masking requires a stencil-bearing depth attachment
/// (`Depth24PlusStencil8` or `Depth32FloatStencil8`). When the renderer uses stencil-free
/// `Depth32Float` (`PBR_DEPTH_FORMAT`), `VisibleInsideMask` and `VisibleOutsideMask` cannot
/// execute hardware stencil tests in 3D passes. Any read-only transparent pass opened over a
/// stencil-bearing attachment must set both `depth_ops: None` and `stencil_ops: None`
/// (implicit `depth_read_only: true` + `stencil_read_only: true` in `wgpu 30.0.2`) to avoid
/// WGPU validation errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineMaskInteraction {
    /// Ignores active stencil masks.
    #[default]
    None,
    /// Visible only inside pixels stamped by a matching stencil mask (`Depth*Stencil8` required).
    VisibleInsideMask,
    /// Visible only outside pixels stamped by a matching stencil mask (`Depth*Stencil8` required).
    VisibleOutsideMask,
}

/// Reflection probe sampling policy for lit 3D ribbons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineReflectionProbeMode {
    /// Disables reflection probe sampling on this line.
    Off,
    /// Blends overlapping scene reflection probes automatically.
    #[default]
    BlendProbes,
    /// Binds a specific reflection probe entity identified by persistent [`EntityGuid`].
    Single(EntityGuid),
}

/// Coordinate space in which control points are interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineSpace {
    /// Points are transformed by the owning entity's world matrix.
    #[default]
    Local,
    /// Points are already expressed in world space and ignore entity translation/rotation/scale.
    World,
}

/// Ribbon normal orientation strategy controlling how width expands perpendicular to tangents.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum LineAlignment {
    /// Faces the active camera (or shadow cascade light direction during shadow passes).
    #[default]
    View,
    /// Lies in the plane orthogonal to the entity's transformed local `+Z` axis.
    TransformZ,
    /// Lies in the plane orthogonal to a fixed world-space unit normal.
    FixedNormal([f32; 3]),
    /// Carries the normal via parallel transport (Bishop frame) to eliminate 3D gimbal twists.
    ParallelTransport {
        /// Reference normal projected perpendicular to the first segment tangent.
        initial_normal: [f32; 3],
    },
}

/// Unit interpretation for ribbon width and width-curve values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineWidthMode {
    /// Width is measured in world units (meters / 2D world units).
    #[default]
    World,
    /// Width is measured in screen pixels (always view-dependent, disables static mesh caching).
    ScreenPixels,
}

/// Shading pipeline mode for a [`crate::LineRenderer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LineLightingMode {
    /// Evaluates texture, gradient color, emissive intensity, SDF AA, and depth fade only.
    #[default]
    Unlit,
    /// Binds optional `LineLightingVertex` / cylindrical normal and reads entity `PbrMaterial`.
    Lit,
}

/// Join geometry constructed at interior vertices between consecutive segments.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LineCornerStyle {
    /// Sharp miter join falling back to bevel whenever miter extension exceeds `limit`.
    Miter {
        /// Maximum allowed ratio of miter length to half-width (clamped `>= 1.0`).
        limit: f32,
    },
    /// Flat single-triangle chamfer across the outer corner.
    Bevel,
    /// Circular outer arc fan expanded by `1 / cos(step / 2)` for exact SDF edge coverage.
    Round {
        /// Number of angular fan subdivisions clamped to `1..=16`.
        segments: u8,
    },
}

impl Default for LineCornerStyle {
    fn default() -> Self {
        Self::Miter { limit: 4.0 }
    }
}

/// End-cap geometry emitted at the start and end of open lines (`closed_loop == false`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LineCapStyle {
    /// Flush cut terminating directly at the endpoint.
    #[default]
    Flat,
    /// Extends each endpoint outward by half the local ribbon width.
    Square,
    /// Semicircular fan expanded by `1 / cos(step / 2)` for exact SDF edge coverage.
    Round {
        /// Number of angular fan subdivisions clamped to `1..=16`.
        segments: u8,
    },
}

/// Mapping strategy for the primary longitudinal texture coordinate (`u`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum LineTextureMode {
    /// Maps the full arc length uniformly onto `u ∈ [0.0, 1.0]` (`ClampToEdge` when un-scrolled).
    #[default]
    Stretch,
    /// Tiles the texture every `units_per_repeat` world units (`Repeat` along `U`).
    Tile {
        /// World-space distance spanned by one texture repeat (clamped `> 0.0`).
        units_per_repeat: f32,
    },
    /// Assigns an equal fraction of `[0.0, 1.0]` to each logical segment regardless of length.
    DistributePerSegment,
    /// Repeats the texture `repeats` times within every individual segment (`Repeat` along `U`).
    RepeatPerSegment {
        /// Repeat count per segment (clamped `> 0.0`).
        repeats: f32,
    },
}

impl LineTextureMode {
    /// Returns `true` when this mode requires `AddressMode::Repeat` along the `U` texture axis.
    ///
    /// Note that `uv_scroll != [0.0, 0.0]` also forces `Repeat` along `U` at bind time.
    /// The `V` axis always uses `ClampToEdge`.
    #[inline]
    #[must_use]
    pub const fn requires_repeat_u(self) -> bool {
        matches!(self, Self::Tile { .. } | Self::RepeatPerSegment { .. })
    }
}

/// Curve subdivision applied to control points prior to ribbon tessellation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum LineSubdivision {
    /// Connects raw control points directly with straight segments.
    #[default]
    None,
    /// Evaluates centripetal Catmull-Rom spans (`alpha = 0.5` prevents overshoot on sharp turns).
    CatmullRom {
        /// Intermediate samples generated per control span (clamped to `1..=32`).
        subdivisions_per_segment: u8,
        /// Knot parameterization exponent (`0.0` uniform, `0.5` centripetal, `1.0` chordal).
        alpha: f32,
    },
}
