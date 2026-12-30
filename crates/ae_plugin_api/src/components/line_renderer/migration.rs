// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backward-compatible schema migration from `LineRenderer` `v1` (`postcard` binary payloads)
//! to the current `v2` layout containing cross-sections, per-point attributes, twist curve, and
//! independent `uv1` channel settings.

use super::component::LineRenderer;
use super::curves::{LineColorGradient, LineTwistCurve, LineWidthCurve};
use super::types::{
    LineAlignment, LineCapStyle, LineCornerStyle, LineCrossSection, LineLightingMode,
    LineMaskInteraction, LineReflectionProbeMode, LineRenderMode, LineShadowMode, LineSpace,
    LineSubdivision, LineTextureMode, LineUvChannel, LineWidthMode,
};
use crate::{AssetHandle, EntityGuid};
use serde::{Deserialize, Serialize};

/// Exact positional `postcard` layout of [`LineRenderer`] at schema version `1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineRendererV1 {
    /// Toggles rendering without detaching the component.
    pub enabled: bool,
    /// Control points defining the polyline spine.
    pub points: Vec<[f32; 3]>,
    /// Coordinate frame interpreting `points`.
    pub space: LineSpace,
    /// Transform-scale width coupling flag.
    pub scale_width_with_transform: bool,
    /// Closed loop toggle.
    pub closed_loop: bool,
    /// Normal orientation strategy.
    pub alignment: LineAlignment,
    /// Width unit mode.
    pub width_mode: LineWidthMode,
    /// Global width multiplier.
    pub width_multiplier: f32,
    /// Sub-pixel AA floor in pixels.
    pub min_screen_width_px: f32,
    /// Width curve across `t ∈ [0, 1]`.
    pub width_curve: LineWidthCurve,
    /// Color gradient across `t ∈ [0, 1]`.
    pub color_gradient: LineColorGradient,
    /// Emissive intensity gain.
    pub emissive_intensity: f32,
    /// Render pass / blend mode.
    pub render_mode: LineRenderMode,
    /// Shading mode (`Unlit` vs `Lit`).
    pub lighting_mode: LineLightingMode,
    /// Shadow casting mode.
    pub shadow_mode: LineShadowMode,
    /// Shadow depth bias.
    pub shadow_bias: f32,
    /// Shadow receive flag.
    pub receive_shadows: bool,
    /// Optional source entity supplying `PbrMaterial`.
    pub material_source: Option<EntityGuid>,
    /// Optional custom WGSL shader handle.
    pub custom_shader: Option<AssetHandle>,
    /// Corner join style.
    pub corner_style: LineCornerStyle,
    /// Open end-cap style.
    pub cap_style: LineCapStyle,
    /// Primary texture asset handle.
    pub texture: Option<AssetHandle>,
    /// Premultiplied texture flag.
    pub texture_is_premultiplied: bool,
    /// Primary UV scale.
    pub texture_scale: [f32; 2],
    /// Primary texture wrap mode.
    pub texture_mode: LineTextureMode,
    /// Primary UV scroll velocity.
    pub uv_scroll: [f32; 2],
    /// Depth test toggle.
    pub depth_test: bool,
    /// Soft intersection fade distance.
    pub depth_fade_distance: f32,
    /// Transparent sorting distance bias.
    pub sorting_fudge: f32,
    /// Curve subdivision strategy.
    pub subdivision: LineSubdivision,
    /// Coarse 2D sorting layer.
    pub sorting_layer: i32,
    /// Fine 2D order within layer.
    pub order_in_layer: i32,
    /// Screen-space SDF feathering multiplier.
    pub edge_softness_px: f32,
    /// Stencil mask visibility contract.
    pub mask_interaction: LineMaskInteraction,
    /// Reflection probe sampling policy.
    pub reflection_probe_mode: LineReflectionProbeMode,
}

impl LineRendererV1 {
    /// Upgrades a schema-v1 [`LineRendererV1`] payload to schema-v2 [`LineRenderer`].
    #[must_use]
    pub fn into_current(self) -> LineRenderer {
        let mut next = LineRenderer {
            enabled: self.enabled,
            points: self.points,
            space: self.space,
            scale_width_with_transform: self.scale_width_with_transform,
            closed_loop: self.closed_loop,
            alignment: self.alignment,
            width_mode: self.width_mode,
            width_multiplier: self.width_multiplier,
            min_screen_width_px: self.min_screen_width_px,
            width_curve: self.width_curve,
            color_gradient: self.color_gradient,
            emissive_intensity: self.emissive_intensity,
            render_mode: self.render_mode,
            lighting_mode: self.lighting_mode,
            shadow_mode: self.shadow_mode,
            shadow_bias: self.shadow_bias,
            receive_shadows: self.receive_shadows,
            material_source: self.material_source,
            custom_shader: self.custom_shader,
            corner_style: self.corner_style,
            cap_style: self.cap_style,
            texture: self.texture,
            texture_is_premultiplied: self.texture_is_premultiplied,
            texture_scale: self.texture_scale,
            texture_mode: self.texture_mode,
            uv_scroll: self.uv_scroll,
            depth_test: self.depth_test,
            depth_fade_distance: self.depth_fade_distance,
            sorting_fudge: self.sorting_fudge,
            subdivision: self.subdivision,
            sorting_layer: self.sorting_layer,
            order_in_layer: self.order_in_layer,
            edge_softness_px: self.edge_softness_px,
            mask_interaction: self.mask_interaction,
            reflection_probe_mode: self.reflection_probe_mode,
            cross_section: LineCrossSection::Planar,
            point_attributes: Vec::new(),
            twist_curve: LineTwistCurve::default(),
            uv1: LineUvChannel::default(),
            geometry_revision: 0,
        };
        next.sanitize();
        next
    }
}
