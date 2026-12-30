// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Primary [`LineRenderer`] ECS component definition, sanitization, cache revision tracking,
//! and structural hashing shared across CPU tessellation, GPU pipelines, scripting, and UI.

use super::curves::{LineColorGradient, LineTwistCurve, LineWidthCurve};
use super::types::{
    LineAlignment, LineCapStyle, LineCornerStyle, LineCrossSection, LineLightingMode,
    LineMaskInteraction, LinePointAttributes, LineReflectionProbeMode, LineRenderMode,
    LineShadowMode, LineSpace, LineSubdivision, LineTextureMode, LineUvChannel, LineWidthMode,
};
use crate::components::ui::element::sanitize_finite;
use crate::{AssetHandle, EntityGuid};
use serde::{Deserialize, Serialize};

/// Current `postcard` serialization schema version for [`LineRenderer`] inside `ComponentRegistry`.
///
/// Because `postcard` uses positional binary encoding and ignores `#[serde(default)]` during
/// deserialization, any breaking field addition, removal, or reordering MUST increment this
/// constant and register a matching `with_migration::<LineRendererVn>(prev_ver, ...)` handler
/// in `crate::registry::register_engine_components`.
pub const LINE_RENDERER_SCHEMA_VERSION: u16 = 2;

const DEFAULT_WIDTH_MULTIPLIER: f32 = 0.1;
const DEFAULT_SHADOW_BIAS: f32 = 0.002;

const fn sanitize_non_neg_finite(value: f32, fallback: f32) -> f32 {
    let finite = sanitize_finite(value, fallback);
    if finite < 0.0 { 0.0 } else { finite }
}

const fn sanitize_positive_finite(value: f32, fallback: f32) -> f32 {
    let finite = sanitize_finite(value, fallback);
    if finite > 1e-6 { finite } else { fallback }
}

fn sanitize_unit_normal(normal: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let x = sanitize_finite(normal[0], 0.0);
    let y = sanitize_finite(normal[1], 0.0);
    let z = sanitize_finite(normal[2], 0.0);
    let len_sq = x * x + y * y + z * z;
    if len_sq > 1e-8 && len_sq.is_finite() {
        let inv = len_sq.sqrt().recip();
        [x * inv, y * inv, z * inv]
    } else {
        fallback
    }
}

/// Unified 2D/3D polyline ribbon renderer component.
///
/// Shares one authoritative data schema across 2D interleaved sprite sorting, 3D opaque/cutout
/// forward passes, 3D unified transparent queues (`linear_distance + sorting_fudge`), shadow
/// depth cascades, scripting bridges, and declarative inspector cards.
///
/// Material resolution note: `AssetManager` does not maintain a standalone material asset table;
/// lit lines read `PbrMaterial` from the owning entity (or from `material_source` when set),
/// while custom WGSL shaders bind via `custom_shader` into `AssetManager::shaders`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineRenderer {
    /// Toggles rendering without detaching the component.
    pub enabled: bool,
    /// Control points defining the polyline spine (`z = 0.0` in 2D scenes).
    pub points: Vec<[f32; 3]>,
    /// Coordinate frame interpreting `points` (`Local` entity space vs `World` space).
    pub space: LineSpace,
    /// When `true` in `Local` space, entity `Transform.scale` also scales ribbon width.
    pub scale_width_with_transform: bool,
    /// Connects the final control point back to the first with proper UV seam duplication.
    pub closed_loop: bool,
    /// Ribbon normal orientation strategy (`View`, `TransformZ`, `FixedNormal`, `ParallelTransport`).
    pub alignment: LineAlignment,
    /// Unit mode for ribbon width (`World` vs `ScreenPixels`).
    pub width_mode: LineWidthMode,
    /// Global multiplier applied to [`Self::width_curve`] samples (`>= 0.0`).
    pub width_multiplier: f32,
    /// Sub-pixel anti-aliasing floor in pixels. Defaults to `0.0` so static cacheable modes stay
    /// cached; set to `> 0.0` (e.g. `1.25`) for distant thin 3D cables to prevent flickering.
    pub min_screen_width_px: f32,
    /// Normalized width multiplier curve across `t ∈ [0.0, 1.0]`.
    pub width_curve: LineWidthCurve,
    /// Linear RGBA color gradient across `t ∈ [0.0, 1.0]`.
    pub color_gradient: LineColorGradient,
    /// Radiance multiplier (`0.0` dark, `1.0` nominal, `> 1.0` HDR bloom without dead zone).
    pub emissive_intensity: f32,
    /// Render-pass and hardware blend strategy (`Opaque`, `Cutout`, `Alpha`, `Premultiplied`, `Additive`).
    pub render_mode: LineRenderMode,
    /// Shading pipeline selection (`Unlit` vs `Lit`).
    pub lighting_mode: LineLightingMode,
    /// Shadow-casting policy for `ShadowDepth` cascade passes.
    pub shadow_mode: LineShadowMode,
    /// Depth bias applied when rendering into shadow maps (`>= 0.0`).
    pub shadow_bias: f32,
    /// Enables CSM shadow map sampling when `lighting_mode == LineLightingMode::Lit`.
    pub receive_shadows: bool,
    /// Optional entity whose attached `PbrMaterial` supplies lit surface channels.
    /// When `None`, the renderer reads `PbrMaterial` from the owning entity itself if present.
    pub material_source: Option<EntityGuid>,
    /// Optional custom WGSL shader handle residing in `AssetManager::shaders`.
    pub custom_shader: Option<AssetHandle>,
    /// Join geometry emitted at interior corners.
    pub corner_style: LineCornerStyle,
    /// End-cap geometry emitted at open endpoints (`closed_loop == false`).
    pub cap_style: LineCapStyle,
    /// Optional diffuse/mask texture handle residing in `AssetManager::textures`.
    pub texture: Option<AssetHandle>,
    /// Indicates that `texture` already stores premultiplied RGB so shaders avoid double scaling.
    pub texture_is_premultiplied: bool,
    /// UV multiplier `[u_scale, v_scale]` applied on the GPU prior to scrolling.
    pub texture_scale: [f32; 2],
    /// Longitudinal texture coordinate generation and wrap policy.
    pub texture_mode: LineTextureMode,
    /// GPU-side UV scroll velocity in UV units per second (never baked into CPU vertices).
    pub uv_scroll: [f32; 2],
    /// Hardware depth test toggle during color rendering (`default = true`).
    pub depth_test: bool,
    /// Soft intersection fade distance in world units (`0.0` disables depth sampling).
    pub depth_fade_distance: f32,
    /// Linear camera-distance bias added inside the unified 3D transparent sort queue.
    pub sorting_fudge: f32,
    /// Curve subdivision strategy applied prior to tessellation.
    pub subdivision: LineSubdivision,
    /// Coarse 2D draw layer shared with `SpriteRenderer`.
    pub sorting_layer: i32,
    /// Fine 2D draw order within `sorting_layer` shared with `SpriteRenderer`.
    pub order_in_layer: i32,
    /// Screen-space SDF edge feathering multiplier in pixels (passed via per-draw uniform).
    pub edge_softness_px: f32,
    /// Stencil mask visibility contract.
    pub mask_interaction: LineMaskInteraction,
    /// Reflection probe sampling policy for lit 3D ribbons.
    pub reflection_probe_mode: LineReflectionProbeMode,
    /// Cross-section geometry swept along the spine (`Planar`, `MultiPlane`, `Tube`, `CustomProfile`).
    #[serde(default)]
    pub cross_section: LineCrossSection,
    /// Optional per-control-point overrides aligned with `points` (width multiplier, tint, twist).
    #[serde(default)]
    pub point_attributes: Vec<LinePointAttributes>,
    /// Global signed twist angle curve (radians) evaluated along normalized arc length `t ∈ [0, 1]`.
    #[serde(default)]
    pub twist_curve: LineTwistCurve,
    /// Independent secondary UV channel (`uv1`) configuration and optional secondary texture.
    #[serde(default)]
    pub uv1: LineUvChannel,
    /// Monotonic revision counter bumped whenever geometry-affecting fields change.
    /// Excluded from serialization; static mesh caches key off `(entity, revision, world_bits)`.
    #[serde(skip)]
    pub geometry_revision: u64,
}

impl Default for LineRenderer {
    fn default() -> Self {
        Self {
            enabled: true,
            points: Vec::new(),
            space: LineSpace::Local,
            scale_width_with_transform: false,
            closed_loop: false,
            alignment: LineAlignment::View,
            width_mode: LineWidthMode::World,
            width_multiplier: DEFAULT_WIDTH_MULTIPLIER,
            min_screen_width_px: 0.0,
            width_curve: LineWidthCurve::default(),
            color_gradient: LineColorGradient::default(),
            emissive_intensity: 1.0,
            render_mode: LineRenderMode::Alpha,
            lighting_mode: LineLightingMode::Unlit,
            shadow_mode: LineShadowMode::Off,
            shadow_bias: DEFAULT_SHADOW_BIAS,
            receive_shadows: false,
            material_source: None,
            custom_shader: None,
            corner_style: LineCornerStyle::default(),
            cap_style: LineCapStyle::Flat,
            texture: None,
            texture_is_premultiplied: false,
            texture_scale: [1.0, 1.0],
            texture_mode: LineTextureMode::Stretch,
            uv_scroll: [0.0, 0.0],
            depth_test: true,
            depth_fade_distance: 0.0,
            sorting_fudge: 0.0,
            subdivision: LineSubdivision::None,
            sorting_layer: 0,
            order_in_layer: 0,
            edge_softness_px: 1.0,
            mask_interaction: LineMaskInteraction::None,
            reflection_probe_mode: LineReflectionProbeMode::BlendProbes,
            cross_section: LineCrossSection::Planar,
            point_attributes: Vec::new(),
            twist_curve: LineTwistCurve::default(),
            uv1: LineUvChannel::default(),
            geometry_revision: 0,
        }
    }
}

impl LineRenderer {
    /// Returns `true` when tessellated vertices depend solely on geometry and (for `Local` space)
    /// the entity world matrix, allowing persistent static GPU mesh caching.
    ///
    /// Returns `false` whenever output depends on camera angle or viewport resolution
    /// (`View` alignment, `ScreenPixels` width mode, or `min_screen_width_px > 0.0`).
    #[inline]
    #[must_use]
    pub fn is_static_cacheable(&self) -> bool {
        let adaptive_view_dep = matches!(
            self.subdivision,
            LineSubdivision::Adaptive {
                max_screen_error_px,
                ..
            } if max_screen_error_px > 0.0
        );
        !matches!(self.alignment, LineAlignment::View)
            && matches!(self.width_mode, LineWidthMode::World)
            && self.min_screen_width_px <= 0.0
            && !adaptive_view_dep
    }

    /// Returns `true` when this line's sampler must repeat along the `U` texture axis.
    ///
    /// The `V` axis always uses `ClampToEdge`, so vertical scrolling alone does not force `U` repeat.
    #[inline]
    #[must_use]
    pub fn requires_repeat_u_sampler(&self) -> bool {
        self.texture_mode.requires_repeat_u() || self.uv_scroll[0].abs() > 1e-6
    }

    /// Returns optional texture asset handles referenced by this line (`uv0`, `uv1`) for GC retention.
    #[inline]
    #[must_use]
    pub const fn texture_slots(&self) -> [Option<AssetHandle>; 2] {
        [self.texture, self.uv1.texture]
    }

    /// Increments [`Self::geometry_revision`] using wrapping arithmetic to invalidate static caches.
    #[inline]
    pub fn bump_revision(&mut self) {
        self.geometry_revision = self.geometry_revision.wrapping_add(1);
    }

    /// Sanitizes `next` and preserves or increments [`Self::geometry_revision`] relative to `prev`
    /// when deserializing through `ComponentRegistry::apply` / Undo-Redo (since `geometry_revision`
    /// is `#[serde(skip)]` and resets to `0` on decode).
    pub fn sync_revision_on_apply(prev: Option<&Self>, next: &mut Self) {
        next.sanitize();
        if let Some(old) = prev {
            next.geometry_revision =
                if old.structural_geometry_hash() != next.structural_geometry_hash() {
                    old.geometry_revision.wrapping_add(1)
                } else {
                    old.geometry_revision
                };
        }
    }

    /// Replaces control points and bumps [`Self::geometry_revision`].
    ///
    /// Clears [`Self::point_attributes`] when its length no longer matches the new spine length
    /// so stale per-point overrides never shift onto unrelated vertices.
    pub fn set_points(&mut self, points: Vec<[f32; 3]>) {
        if self.point_attributes.len() != points.len() {
            self.point_attributes.clear();
        }
        self.points = points;
        self.bump_revision();
    }

    /// Appends one control point and bumps [`Self::geometry_revision`].
    pub fn push_point(&mut self, point: [f32; 3]) {
        self.points.push(point);
        self.bump_revision();
    }

    /// Updates a single control point when `index` is in bounds, bumping revision only when changed.
    pub fn set_point(&mut self, index: usize, point: [f32; 3]) -> bool {
        let Some(slot) = self.points.get_mut(index) else {
            return false;
        };
        if *slot != point {
            *slot = point;
            self.bump_revision();
        }
        true
    }

    /// Clears all control points and aligned per-point attributes, bumping [`Self::geometry_revision`]
    /// if either was non-empty.
    pub fn clear_points(&mut self) {
        if !self.points.is_empty() || !self.point_attributes.is_empty() {
            self.points.clear();
            self.point_attributes.clear();
            self.bump_revision();
        }
    }

    /// Replaces the width curve (sanitizing and sorting keys) and bumps [`Self::geometry_revision`].
    pub fn set_width_curve(&mut self, mut curve: LineWidthCurve) {
        curve.sanitize();
        self.width_curve = curve;
        self.bump_revision();
    }

    /// Replaces the color gradient (sanitizing and sorting stops) and bumps [`Self::geometry_revision`].
    pub fn set_color_gradient(&mut self, mut gradient: LineColorGradient) {
        gradient.sanitize();
        self.color_gradient = gradient;
        self.bump_revision();
    }

    /// Sets the global width multiplier (clamped `>= 0.0`) and bumps [`Self::geometry_revision`].
    pub fn set_width_multiplier(&mut self, multiplier: f32) {
        self.width_multiplier = sanitize_non_neg_finite(multiplier, DEFAULT_WIDTH_MULTIPLIER);
        self.bump_revision();
    }

    /// Sets the lighting shading mode (`Unlit` vs `Lit`) and bumps [`Self::geometry_revision`].
    pub fn set_lighting_mode(&mut self, mode: LineLightingMode) {
        self.lighting_mode = mode;
        self.bump_revision();
    }

    /// Sets the width unit mode and bumps [`Self::geometry_revision`].
    pub fn set_width_mode(&mut self, mode: LineWidthMode) {
        self.width_mode = mode;
        self.bump_revision();
    }

    /// Sets the minimum sub-pixel screen width floor (`>= 0.0`) and bumps [`Self::geometry_revision`].
    pub fn set_min_screen_width_px(&mut self, min_px: f32) {
        self.min_screen_width_px = sanitize_non_neg_finite(min_px, 0.0);
        self.bump_revision();
    }

    /// Sets the coordinate space and bumps [`Self::geometry_revision`].
    pub fn set_space(&mut self, space: LineSpace) {
        self.space = space;
        self.bump_revision();
    }

    /// Sets the ribbon alignment mode (sanitizing normals) and bumps [`Self::geometry_revision`].
    pub fn set_alignment(&mut self, alignment: LineAlignment) {
        self.alignment = match alignment {
            LineAlignment::FixedNormal(n) => {
                LineAlignment::FixedNormal(sanitize_unit_normal(n, [0.0, 0.0, 1.0]))
            }
            LineAlignment::ParallelTransport { initial_normal } => {
                LineAlignment::ParallelTransport {
                    initial_normal: sanitize_unit_normal(initial_normal, [0.0, 1.0, 0.0]),
                }
            }
            other => other,
        };
        self.bump_revision();
    }

    /// Toggles closed-loop wrapping and bumps [`Self::geometry_revision`].
    pub fn set_closed_loop(&mut self, closed: bool) {
        self.closed_loop = closed;
        self.bump_revision();
    }

    /// Controls whether `Transform.scale` scales width in `Local` space and bumps [`Self::geometry_revision`].
    pub fn set_scale_width_with_transform(&mut self, scale_width: bool) {
        self.scale_width_with_transform = scale_width;
        self.bump_revision();
    }

    /// Sets the interior corner join style (sanitizing limits/segments) and bumps [`Self::geometry_revision`].
    pub fn set_corner_style(&mut self, style: LineCornerStyle) {
        self.corner_style = sanitize_corner_style(style);
        self.bump_revision();
    }

    /// Sets the open-endpoint cap style (sanitizing segments) and bumps [`Self::geometry_revision`].
    pub fn set_cap_style(&mut self, style: LineCapStyle) {
        self.cap_style = sanitize_cap_style(style);
        self.bump_revision();
    }

    /// Sets the curve subdivision strategy (sanitizing counts/alpha) and bumps [`Self::geometry_revision`].
    pub fn set_subdivision(&mut self, subdivision: LineSubdivision) {
        self.subdivision = sanitize_subdivision(subdivision);
        self.bump_revision();
    }

    /// Sets the longitudinal texture mapping mode (sanitizing repeat lengths) and bumps [`Self::geometry_revision`].
    pub fn set_texture_mode(&mut self, mode: LineTextureMode) {
        self.texture_mode = sanitize_texture_mode(mode);
        self.bump_revision();
    }

    /// Replaces the cross-section geometry (sanitizing counts and profile coordinates) and bumps revision.
    pub fn set_cross_section(&mut self, section: LineCrossSection) {
        self.cross_section = section.sanitized();
        self.bump_revision();
    }

    /// Replaces per-control-point attribute overrides (sanitizing lanes) and bumps revision.
    pub fn set_point_attributes(&mut self, mut attrs: Vec<LinePointAttributes>) {
        for a in &mut attrs {
            a.sanitize();
        }
        self.point_attributes = attrs;
        self.bump_revision();
    }

    /// Replaces the global signed twist curve (radians), sanitizes it, and bumps revision.
    pub fn set_twist_curve(&mut self, mut curve: LineTwistCurve) {
        curve.sanitize();
        self.twist_curve = curve;
        self.bump_revision();
    }

    /// Replaces independent `uv1` channel settings (sanitizing values).
    ///
    /// Only bumps [`Self::geometry_revision`] when `uv1.texture_mode` changes so GPU-only
    /// updates (`texture_scale`, `uv_scroll`, `texture`) avoid CPU re-tessellation.
    pub fn set_uv1(&mut self, mut uv1: LineUvChannel) {
        uv1.sanitize();
        let mode_changed = self.uv1.texture_mode != uv1.texture_mode;
        self.uv1 = uv1;
        if mode_changed {
            self.bump_revision();
        }
    }

    /// Sanitizes all scalar fields, alignment normals, enums, curves, and gradients in place.
    ///
    /// Leaves `points` untouched to preserve caller indices (non-finite and duplicate spans are
    /// filtered non-destructively inside the `ae_line` tessellator). Only bumps
    /// [`Self::geometry_revision`] when geometry-affecting fields actually change.
    pub fn sanitize(&mut self) {
        let prev_hash = self.structural_geometry_hash();
        self.width_multiplier =
            sanitize_non_neg_finite(self.width_multiplier, DEFAULT_WIDTH_MULTIPLIER);
        self.min_screen_width_px = sanitize_non_neg_finite(self.min_screen_width_px, 0.0);
        self.emissive_intensity = sanitize_non_neg_finite(self.emissive_intensity, 1.0);
        self.shadow_bias = sanitize_non_neg_finite(self.shadow_bias, DEFAULT_SHADOW_BIAS);
        self.depth_fade_distance = sanitize_non_neg_finite(self.depth_fade_distance, 0.0);
        self.sorting_fudge = sanitize_finite(self.sorting_fudge, 0.0);
        self.edge_softness_px = sanitize_non_neg_finite(self.edge_softness_px, 1.0);
        self.texture_scale = [
            sanitize_finite(self.texture_scale[0], 1.0),
            sanitize_finite(self.texture_scale[1], 1.0),
        ];
        self.uv_scroll = [
            sanitize_finite(self.uv_scroll[0], 0.0),
            sanitize_finite(self.uv_scroll[1], 0.0),
        ];
        self.alignment = match self.alignment {
            LineAlignment::FixedNormal(n) => {
                LineAlignment::FixedNormal(sanitize_unit_normal(n, [0.0, 0.0, 1.0]))
            }
            LineAlignment::ParallelTransport { initial_normal } => {
                LineAlignment::ParallelTransport {
                    initial_normal: sanitize_unit_normal(initial_normal, [0.0, 1.0, 0.0]),
                }
            }
            other => other,
        };
        if let Some(alpha_cutoff) = self.render_mode.cutout_threshold() {
            self.render_mode = LineRenderMode::Cutout { alpha_cutoff };
        }
        self.corner_style = sanitize_corner_style(self.corner_style);
        self.cap_style = sanitize_cap_style(self.cap_style);
        self.texture_mode = sanitize_texture_mode(self.texture_mode);
        self.subdivision = sanitize_subdivision(self.subdivision);
        self.cross_section = self.cross_section.sanitized();
        for a in &mut self.point_attributes {
            a.sanitize();
        }
        self.twist_curve.sanitize();
        self.uv1.sanitize();
        self.width_curve.sanitize();
        self.color_gradient.sanitize();
        if self.structural_geometry_hash() != prev_hash {
            self.bump_revision();
        }
    }

    /// Computes a deterministic 64-bit FNV-1a hash over all geometry-affecting fields.
    ///
    /// Deliberately excludes GPU-only uniforms (`uv_scroll`, `texture_scale`, `emissive_intensity`,
    /// `shadow_bias`, `sorting_fudge`, `edge_softness_px`) so shader-only changes never trigger
    /// CPU re-tessellation. Can be compared against cached entries to detect silent direct-field
    /// mutations outside setter helpers.
    #[must_use]
    pub fn structural_geometry_hash(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325_u64;
        hash_byte(&mut h, u8::from(self.closed_loop));
        hash_byte(&mut h, u8::from(self.scale_width_with_transform));
        hash_byte(&mut h, self.space as u8);
        hash_byte(&mut h, self.width_mode as u8);
        hash_byte(&mut h, self.lighting_mode as u8);
        hash_f32(&mut h, self.width_multiplier);
        hash_f32(&mut h, self.min_screen_width_px);
        hash_alignment(&mut h, self.alignment);
        hash_corner(&mut h, self.corner_style);
        hash_cap(&mut h, self.cap_style);
        hash_texture_mode(&mut h, self.texture_mode);
        hash_texture_mode(&mut h, self.uv1.texture_mode);
        hash_subdivision(&mut h, self.subdivision);
        hash_cross_section(&mut h, &self.cross_section);
        hash_u64(&mut h, self.point_attributes.len() as u64);
        for a in &self.point_attributes {
            hash_f32(&mut h, a.width_scale);
            for c in a.color {
                hash_f32(&mut h, c);
            }
            hash_f32(&mut h, a.twist_rad);
        }
        hash_u64(&mut h, self.twist_curve.keys.len() as u64);
        for k in &self.twist_curve.keys {
            hash_f32(&mut h, k.t);
            hash_f32(&mut h, k.value);
            hash_f32(&mut h, k.in_tangent);
            hash_f32(&mut h, k.out_tangent);
        }
        hash_u64(&mut h, self.points.len() as u64);
        for p in &self.points {
            hash_f32(&mut h, p[0]);
            hash_f32(&mut h, p[1]);
            hash_f32(&mut h, p[2]);
        }
        hash_u64(&mut h, self.width_curve.keys.len() as u64);
        for k in &self.width_curve.keys {
            hash_f32(&mut h, k.t);
            hash_f32(&mut h, k.value);
            hash_f32(&mut h, k.in_tangent);
            hash_f32(&mut h, k.out_tangent);
        }
        hash_u64(&mut h, self.color_gradient.stops.len() as u64);
        for s in &self.color_gradient.stops {
            hash_f32(&mut h, s.t);
            for c in s.color {
                hash_f32(&mut h, c);
            }
        }
        h
    }
}

#[inline]
fn hash_byte(h: &mut u64, byte: u8) {
    *h ^= u64::from(byte);
    *h = h.wrapping_mul(0x0100_0000_01b3);
}

#[inline]
fn hash_u64(h: &mut u64, val: u64) {
    for b in val.to_le_bytes() {
        hash_byte(h, b);
    }
}

#[inline]
fn hash_f32(h: &mut u64, val: f32) {
    let canonical = if val == 0.0 { 0.0 } else { val };
    for b in canonical.to_bits().to_le_bytes() {
        hash_byte(h, b);
    }
}

fn sanitize_corner_style(style: LineCornerStyle) -> LineCornerStyle {
    match style {
        LineCornerStyle::Miter { limit } => LineCornerStyle::Miter {
            limit: sanitize_finite(limit, 4.0).max(1.0),
        },
        LineCornerStyle::Round { segments } => LineCornerStyle::Round {
            segments: segments.clamp(1, 16),
        },
        LineCornerStyle::Bevel => LineCornerStyle::Bevel,
    }
}

fn sanitize_cap_style(style: LineCapStyle) -> LineCapStyle {
    match style {
        LineCapStyle::Round { segments } => LineCapStyle::Round {
            segments: segments.clamp(1, 16),
        },
        other => other,
    }
}

fn sanitize_texture_mode(mode: LineTextureMode) -> LineTextureMode {
    match mode {
        LineTextureMode::Tile { units_per_repeat } => LineTextureMode::Tile {
            units_per_repeat: sanitize_positive_finite(units_per_repeat, 1.0),
        },
        LineTextureMode::RepeatPerSegment { repeats } => LineTextureMode::RepeatPerSegment {
            repeats: sanitize_positive_finite(repeats, 1.0),
        },
        other => other,
    }
}

fn sanitize_subdivision(subdivision: LineSubdivision) -> LineSubdivision {
    match subdivision {
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            alpha,
        } => LineSubdivision::CatmullRom {
            subdivisions_per_segment: subdivisions_per_segment.clamp(1, 32),
            alpha: sanitize_finite(alpha, 0.5).clamp(0.0, 1.0),
        },
        LineSubdivision::Adaptive {
            max_angle_deg,
            max_screen_error_px,
            max_depth,
        } => LineSubdivision::Adaptive {
            max_angle_deg: sanitize_finite(max_angle_deg, 12.0).clamp(0.5, 90.0),
            max_screen_error_px: sanitize_non_neg_finite(max_screen_error_px, 0.0),
            max_depth: max_depth.clamp(1, 8),
        },
        LineSubdivision::None => LineSubdivision::None,
    }
}

fn hash_cross_section(h: &mut u64, section: &LineCrossSection) {
    match section {
        LineCrossSection::Planar => hash_byte(h, 0),
        LineCrossSection::MultiPlane { planes } => {
            hash_byte(h, 1);
            hash_byte(h, *planes);
        }
        LineCrossSection::Tube { sides } => {
            hash_byte(h, 2);
            hash_byte(h, *sides);
        }
        LineCrossSection::CustomProfile(pts) => {
            hash_byte(h, 3);
            hash_u64(h, pts.len() as u64);
            for p in pts {
                hash_f32(h, p[0]);
                hash_f32(h, p[1]);
            }
        }
    }
}

fn hash_alignment(h: &mut u64, alignment: LineAlignment) {
    match alignment {
        LineAlignment::View => hash_byte(h, 0),
        LineAlignment::TransformZ => hash_byte(h, 1),
        LineAlignment::FixedNormal(n) => {
            hash_byte(h, 2);
            for c in n {
                hash_f32(h, c);
            }
        }
        LineAlignment::ParallelTransport { initial_normal } => {
            hash_byte(h, 3);
            for c in initial_normal {
                hash_f32(h, c);
            }
        }
    }
}

fn hash_corner(h: &mut u64, corner: LineCornerStyle) {
    match corner {
        LineCornerStyle::Miter { limit } => {
            hash_byte(h, 0);
            hash_f32(h, limit);
        }
        LineCornerStyle::Bevel => hash_byte(h, 1),
        LineCornerStyle::Round { segments } => {
            hash_byte(h, 2);
            hash_byte(h, segments);
        }
    }
}

fn hash_cap(h: &mut u64, cap: LineCapStyle) {
    match cap {
        LineCapStyle::Flat => hash_byte(h, 0),
        LineCapStyle::Square => hash_byte(h, 1),
        LineCapStyle::Round { segments } => {
            hash_byte(h, 2);
            hash_byte(h, segments);
        }
    }
}

fn hash_texture_mode(h: &mut u64, mode: LineTextureMode) {
    match mode {
        LineTextureMode::Stretch => hash_byte(h, 0),
        LineTextureMode::Tile { units_per_repeat } => {
            hash_byte(h, 1);
            hash_f32(h, units_per_repeat);
        }
        LineTextureMode::DistributePerSegment => hash_byte(h, 2),
        LineTextureMode::RepeatPerSegment { repeats } => {
            hash_byte(h, 3);
            hash_f32(h, repeats);
        }
    }
}

fn hash_subdivision(h: &mut u64, sub: LineSubdivision) {
    match sub {
        LineSubdivision::None => hash_byte(h, 0),
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            alpha,
        } => {
            hash_byte(h, 1);
            hash_byte(h, subdivisions_per_segment);
            hash_f32(h, alpha);
        }
        LineSubdivision::Adaptive {
            max_angle_deg,
            max_screen_error_px,
            max_depth,
        } => {
            hash_byte(h, 2);
            hash_f32(h, max_angle_deg);
            hash_f32(h, max_screen_error_px);
            hash_byte(h, max_depth);
        }
    }
}
