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
    /// Adaptively subdivides curved spans by tangent-angle deviation and screen-space chord error.
    ///
    /// Dense on tight bends and near the camera; sparse on straight or distant segments. Setting
    /// `max_screen_error_px > 0.0` makes tessellation view-dependent (disables static caching).
    Adaptive {
        /// Maximum allowed turn angle in degrees between consecutive subdivided segments (`0.5..=90.0`).
        max_angle_deg: f32,
        /// Maximum allowed midpoint deviation in screen pixels (`0.0` disables view-error split).
        max_screen_error_px: f32,
        /// Maximum recursive binary split depth per control span (`1..=8`).
        max_depth: u8,
    },
}

/// Cross-section geometry swept along a [`crate::LineRenderer`] spine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub enum LineCrossSection {
    /// Classic single flat ribbon aligned to the active frame.
    #[default]
    Planar,
    /// `planes` (`2..=4`) intersecting flat ribbons rotated evenly around the spine tangent.
    MultiPlane {
        /// Number of intersecting ribbon planes clamped to `2..=4`.
        planes: u8,
    },
    /// Closed cylindrical 3D pipe/cable with outward radial vertex normals.
    Tube {
        /// Number of circumferential sides clamped to `3..=32`.
        sides: u8,
    },
    /// Sweeps a custom 2D cross-section `[side, normal]` profile along the spine.
    ///
    /// Profiles with `>= 3` finite vertices automatically close into a solid ring; profiles
    /// with `2` vertices sweep an open strip. Empty/malformed profiles safely fall back to `Planar`.
    CustomProfile(Vec<[f32; 2]>),
}

impl LineCrossSection {
    /// Returns a sanitized copy with clamped plane/side counts and finite profile coordinates.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        match self {
            Self::Planar => Self::Planar,
            Self::MultiPlane { planes } => Self::MultiPlane {
                planes: (*planes).clamp(2, 4),
            },
            Self::Tube { sides } => Self::Tube {
                sides: (*sides).clamp(3, 32),
            },
            Self::CustomProfile(pts) => Self::CustomProfile(
                pts.iter()
                    .copied()
                    .filter(|p| p[0].is_finite() && p[1].is_finite())
                    .collect(),
            ),
        }
    }
}

/// Optional per-control-point attribute overrides aligned parallel to `LineRenderer::points`.
///
/// Multiplies `width_curve` and `color_gradient` samples and adds a local roll angle in radians
/// on top of `twist_curve`. Missing tail entries behave identically to [`Self::default`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LinePointAttributes {
    /// Multiplicative width factor applied after `width_curve` (`>= 0.0`, default `1.0`).
    pub width_scale: f32,
    /// Multiplicative linear HDR RGBA tint applied after `color_gradient` (default white).
    pub color: [f32; 4],
    /// Additive local roll angle around the spine tangent in radians (default `0.0`).
    pub twist_rad: f32,
}

impl Default for LinePointAttributes {
    fn default() -> Self {
        Self {
            width_scale: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            twist_rad: 0.0,
        }
    }
}

impl LinePointAttributes {
    /// Sanitizes non-finite or negative lanes in place.
    pub fn sanitize(&mut self) {
        self.width_scale = if self.width_scale.is_finite() && self.width_scale >= 0.0 {
            self.width_scale
        } else {
            1.0
        };
        for (i, c) in self.color.iter_mut().enumerate() {
            *c = if c.is_finite() {
                if i == 3 {
                    c.clamp(0.0, 1.0)
                } else {
                    c.max(0.0)
                }
            } else {
                1.0
            };
        }
        self.twist_rad = sanitize_finite(self.twist_rad, 0.0);
    }
}

/// Independent secondary UV channel (`uv1`) configuration for dual-layer ribbon shading.
///
/// Enables combining a stationary base wrap (e.g. braided cable normal/albedo on `uv0`) with an
/// independently scaled and scrolled energy/wear layer on `uv1`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LineUvChannel {
    /// Longitudinal coordinate generation rule for `uv1`.
    pub texture_mode: LineTextureMode,
    /// GPU-side UV1 scale multiplier `[u_scale, v_scale]`.
    pub texture_scale: [f32; 2],
    /// GPU-side UV1 scroll velocity in UV units per second.
    pub uv_scroll: [f32; 2],
    /// Optional secondary texture asset handle residing in `AssetManager::textures`.
    pub texture: Option<crate::AssetHandle>,
}

impl Default for LineUvChannel {
    fn default() -> Self {
        Self {
            texture_mode: LineTextureMode::Stretch,
            texture_scale: [1.0, 1.0],
            uv_scroll: [0.0, 0.0],
            texture: None,
        }
    }
}

impl LineUvChannel {
    /// Returns `true` when `uv1` uses a non-default mapping, scale, scroll, or secondary texture.
    #[inline]
    #[must_use]
    pub fn is_custom(&self) -> bool {
        self.texture.is_some()
            || !matches!(self.texture_mode, LineTextureMode::Stretch)
            || self.texture_scale != [1.0, 1.0]
            || self.uv_scroll != [0.0, 0.0]
    }

    /// Returns `true` when the `uv1` sampler must repeat along the `U` axis.
    #[inline]
    #[must_use]
    pub fn requires_repeat_u_sampler(&self) -> bool {
        self.texture_mode.requires_repeat_u() || self.uv_scroll[0].abs() > 1e-6
    }

    /// Sanitizes repeat distances, scale, and scroll velocity.
    pub fn sanitize(&mut self) {
        self.texture_mode = match self.texture_mode {
            LineTextureMode::Tile { units_per_repeat } => LineTextureMode::Tile {
                units_per_repeat: if units_per_repeat.is_finite() && units_per_repeat > 1e-6 {
                    units_per_repeat
                } else {
                    1.0
                },
            },
            LineTextureMode::RepeatPerSegment { repeats } => LineTextureMode::RepeatPerSegment {
                repeats: if repeats.is_finite() && repeats > 1e-6 {
                    repeats
                } else {
                    1.0
                },
            },
            other => other,
        };
        self.texture_scale = [
            sanitize_finite(self.texture_scale[0], 1.0),
            sanitize_finite(self.texture_scale[1], 1.0),
        ];
        self.uv_scroll = [
            sanitize_finite(self.uv_scroll[0], 0.0),
            sanitize_finite(self.uv_scroll[1], 0.0),
        ];
    }
}
