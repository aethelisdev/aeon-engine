// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Serializable headless draw primitives (`ResolvedUiDrawItem`, `ResolvedUiQuad`,
//! `ResolvedUiTriangle`, `ResolvedUiTextRun`) and canonical float normalization utilities.

use ae_plugin_api::{
    EntityGuid, UiFilterOp, UiGradient, UiLayoutDirection, UiMask, UiMaskShape, UiRect,
    UiRenderTransform, UiShaderEffect, UiShadowLayer, UiTextAlignment, UiTextEffects,
    UiVectorCanvas,
};
use ae_ui_core::geometry::{UiQuadGeometry, UiTriangleGeometry};
use serde::{Deserialize, Serialize};

/// Current schema version for serialized [`ResolvedUiDrawStream`] payloads.
pub const CURRENT_DRAW_STREAM_VERSION: u32 = 1;

/// Normalizes a floating-point scalar so non-finite values clamp to `0.0` and `-0.0` becomes
/// `+0.0` for bit-deterministic JSON and digest comparisons across platforms.
#[inline]
#[must_use]
pub const fn canonicalize_f32(value: f32) -> f32 {
    if !value.is_finite() || value == 0.0 {
        0.0
    } else {
        value
    }
}

/// Normalizes all four edges of a [`UiRect`] via [`canonicalize_f32`].
#[inline]
#[must_use]
pub const fn canonicalize_rect(rect: UiRect) -> UiRect {
    UiRect {
        min_x: canonicalize_f32(rect.min_x),
        min_y: canonicalize_f32(rect.min_y),
        max_x: canonicalize_f32(rect.max_x),
        max_y: canonicalize_f32(rect.max_y),
    }
}

/// Normalizes all four RGBA channels via [`canonicalize_f32`] and clamps alpha to `[0.0, 1.0]`.
#[inline]
#[must_use]
pub fn canonicalize_rgba(rgba: [f32; 4]) -> [f32; 4] {
    [
        canonicalize_f32(rgba[0]),
        canonicalize_f32(rgba[1]),
        canonicalize_f32(rgba[2]),
        canonicalize_f32(rgba[3]).clamp(0.0, 1.0),
    ]
}

/// Normalizes all fields of a [`UiRenderTransform`] via [`canonicalize_f32`].
#[inline]
#[must_use]
pub const fn canonicalize_render_transform(transform: UiRenderTransform) -> UiRenderTransform {
    UiRenderTransform {
        translation: [
            canonicalize_f32(transform.translation[0]),
            canonicalize_f32(transform.translation[1]),
        ],
        scale: [
            canonicalize_f32(transform.scale[0]),
            canonicalize_f32(transform.scale[1]),
        ],
        rotation_deg: canonicalize_f32(transform.rotation_deg),
        shear: [
            canonicalize_f32(transform.shear[0]),
            canonicalize_f32(transform.shear[1]),
        ],
        pivot: [
            canonicalize_f32(transform.pivot[0]),
            canonicalize_f32(transform.pivot[1]),
        ],
    }
}

/// Scissor clip rectangle pushed onto the unified draw stream clip stack.
///
/// Axis-aligned or SDF/mask-shaped clipping descriptor (`UiMask`, `UiTextOverflowMode::Clip`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ResolvedUiClipRect {
    /// Target screen-space clipping rectangle in logical pixels.
    pub rect: UiRect,
    /// Optional rounded-rectangle corner radius when SDF clipping is active (`0.0` = sharp rect).
    pub corner_radius: f32,
    /// Geometric or alpha-texture mask shape evaluated by GPU SDF/stencil/feather paths.
    #[serde(default)]
    pub shape: UiMaskShape,
}

impl ResolvedUiClipRect {
    /// Constructs a plain axis-aligned rectangular clip region.
    #[inline]
    #[must_use]
    pub const fn rect_only(rect: UiRect) -> Self {
        Self {
            rect,
            corner_radius: 0.0,
            shape: UiMaskShape::Rect,
        }
    }

    /// Constructs a resolved clip region from an ECS [`UiMask`] expanded by its `padding`.
    #[must_use]
    pub fn from_mask(rect: UiRect, mask: &UiMask) -> Self {
        let pad = canonicalize_f32(mask.padding);
        let padded = UiRect::new(
            canonicalize_f32(rect.min_x - pad),
            canonicalize_f32(rect.min_y - pad),
            canonicalize_f32(rect.max_x + pad),
            canonicalize_f32(rect.max_y + pad),
        );
        let shape = match mask.shape {
            UiMaskShape::AlphaTexture {
                texture_id,
                threshold,
                inverted,
                feather_px,
            } => UiMaskShape::AlphaTexture {
                texture_id,
                threshold: threshold.map(|t| canonicalize_f32(t).clamp(0.0, 1.0)),
                inverted,
                feather_px: canonicalize_f32(feather_px).max(0.0),
            },
            other => other,
        };
        Self {
            rect: padded,
            corner_radius: canonicalize_f32(mask.corner_radius).max(0.0),
            shape,
        }
    }
}

/// Backend-agnostic textured/rounded UI quad primitive emitted by panel, image, and control builders.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ResolvedUiQuad {
    /// Target logical screen-space bounds.
    pub rect: UiRect,
    /// Normalized `[u0, v0, u1, v1]` sampling coordinates.
    pub uv: UiRect,
    /// Linear RGBA fill tint (already modulated by effective ancestor alpha).
    pub color: [f32; 4],
    /// Linear RGBA border stroke color.
    pub border_color: [f32; 4],
    /// Border thickness in logical pixels.
    pub border_width: f32,
    /// Rounded corner radius in logical pixels.
    pub corner_radius: f32,
    /// Optional texture asset handle ID (`None` for untextured solid/rounded SDF quads).
    pub texture_id: Option<u64>,
}

impl ResolvedUiQuad {
    /// Converts a CPU [`UiQuadGeometry`] primitive emitted by `geometry` generators into a
    /// canonicalized [`ResolvedUiQuad`] bound to an optional `texture_id`.
    #[must_use]
    pub fn from_geometry(geom: UiQuadGeometry, texture_id: Option<u64>) -> Self {
        Self {
            rect: canonicalize_rect(geom.rect),
            uv: canonicalize_rect(geom.uv),
            color: canonicalize_rgba(geom.color),
            border_color: [0.0; 4],
            border_width: 0.0,
            corner_radius: 0.0,
            texture_id,
        }
    }
}

/// Backend-agnostic 2D textured triangle primitive emitted by arbitrary-angle fill generators.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ResolvedUiTriangle {
    /// Three 2D vertex positions in `[x, y]` logical UI coordinates.
    pub positions: [[f32; 2]; 3],
    /// Three normalized `[u, v]` texture coordinates corresponding to `positions`.
    pub uvs: [[f32; 2]; 3],
    /// Linear RGBA color tint.
    pub color: [f32; 4],
    /// Optional texture asset handle ID.
    pub texture_id: Option<u64>,
}

impl ResolvedUiTriangle {
    /// Converts a CPU [`UiTriangleGeometry`] wedge into a canonicalized [`ResolvedUiTriangle`].
    #[must_use]
    pub fn from_geometry(geom: UiTriangleGeometry, texture_id: Option<u64>) -> Self {
        Self {
            positions: [
                [
                    canonicalize_f32(geom.positions[0][0]),
                    canonicalize_f32(geom.positions[0][1]),
                ],
                [
                    canonicalize_f32(geom.positions[1][0]),
                    canonicalize_f32(geom.positions[1][1]),
                ],
                [
                    canonicalize_f32(geom.positions[2][0]),
                    canonicalize_f32(geom.positions[2][1]),
                ],
            ],
            uvs: [
                [
                    canonicalize_f32(geom.uvs[0][0]),
                    canonicalize_f32(geom.uvs[0][1]),
                ],
                [
                    canonicalize_f32(geom.uvs[1][0]),
                    canonicalize_f32(geom.uvs[1][1]),
                ],
                [
                    canonicalize_f32(geom.uvs[2][0]),
                    canonicalize_f32(geom.uvs[2][1]),
                ],
            ],
            color: canonicalize_rgba(geom.color),
            texture_id,
        }
    }
}

/// Inline sprite/icon placement resolved from `[icon:asset_key]` inside Rich Text.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ResolvedUiInlineIcon {
    /// Zero-based display character slot reserved inside [`ResolvedUiTextRun::text`].
    pub glyph_index: usize,
    /// Texture handle ID resolved from `UiDrawStreamContext::icon_textures`.
    pub texture_id: u64,
    /// Linear RGBA color tint modulated by effective widget alpha.
    pub tint: [f32; 4],
    /// Target square icon size in logical pixels (`0.0` falls back to run `font_size`).
    pub size_px: f32,
}

/// Interactive `<a href=...>` hyperlink span resolved into logical hit-test coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedUiTextLink {
    /// Target URL or logical link identifier authored in `<a href=...>`.
    pub href: String,
    /// Inclusive first display glyph index belonging to this hyperlink.
    pub glyph_start: usize,
    /// Exclusive trailing display glyph index belonging to this hyperlink.
    pub glyph_end: usize,
    /// Clamped logical bounding rectangle used for underline drawing and pointer hit-testing.
    pub rect: UiRect,
}

/// Returns the target `href` of the first [`ResolvedUiTextLink`] containing `point`.
#[must_use]
pub fn hit_test_text_link(links: &[ResolvedUiTextLink], point: [f32; 2]) -> Option<&str> {
    if !point[0].is_finite() || !point[1].is_finite() {
        return None;
    }
    links.iter().find_map(|link| {
        (point[0] >= link.rect.min_x
            && point[0] <= link.rect.max_x
            && point[1] >= link.rect.min_y
            && point[1] <= link.rect.max_y)
            .then_some(link.href.as_str())
    })
}

/// Fitted, measured headless text run queued inside the same Z/clip stream as UI quads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedUiTextRun {
    /// Target logical bounds containing the text block.
    pub bounds: UiRect,
    /// Stripped display string (after Rich Text markup parsing and optional `Ellipsis` truncation).
    pub text: String,
    /// Resolved font size in logical pixels (post `AutoFit` binary search when enabled).
    pub font_size: f32,
    /// Optional font asset/face key (`None` = default UI font).
    pub font_id: Option<u64>,
    /// Measured bounding box `[width, height]` returned by `UiTextMeasurer`.
    pub measured_size: [f32; 2],
    /// Number of wrapped lines calculated for this run.
    pub line_count: u32,
    /// Linear RGBA color modulated by ancestor alpha.
    pub color: [f32; 4],
    /// Optional drop-shadow RGBA color.
    pub shadow_color: Option<[f32; 4]>,
    /// Horizontal paragraph alignment.
    pub alignment: UiTextAlignment,
    /// Resolved base writing direction (`Ltr` or `Rtl`).
    pub direction: UiLayoutDirection,
    /// `true` when `UiTextOverflowMode::Ellipsis` shortened the trailing text.
    pub truncated_with_ellipsis: bool,
    /// Optional per-glyph `[x, y]` animation offsets sampled cleanly via `UiTextAnimator`.
    pub glyph_offsets: Vec<[f32; 2]>,
    /// Optional per-glyph alpha multipliers `[0.0..1.0]` sampled via `UiTextAnimator`.
    pub glyph_alphas: Vec<f32>,
    /// Optional inline icon textures resolved inside this text run (`[icon:...]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inline_icons: Vec<ResolvedUiInlineIcon>,
    /// Outline, shadow offset/softness, and MSDF underlay parameters.
    #[serde(default, skip_serializing_if = "UiTextEffects::is_default")]
    pub effects: UiTextEffects,
    /// Resolved interactive `<a href=...>` hyperlink spans covering display glyphs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<ResolvedUiTextLink>,
}

/// Single ordered instruction inside a [`ResolvedUiDrawStream`].
fn default_normal_blend_mode() -> [u8; 4] {
    *b"norm"
}

fn is_normal_blend_mode(mode: &[u8; 4]) -> bool {
    *mode == *b"norm"
}

/// Quads, triangles, text runs, layer compositing scopes, and clip boundaries share a single
/// sequential command stream so Z-order and clipping remain unified across text and geometry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ResolvedUiDrawItem {
    /// Pushes an affine render-transform or isolated composite-alpha group onto the render stack.
    PushLayer {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Group alpha multiplier applied at composite (`PopLayer`) or inherited by descendants.
        alpha: f32,
        /// When `true`, descendants render into an isolated surface before applying `alpha` once.
        isolated: bool,
        /// Solved logical bounds used as pivot reference for [`Self::PushLayer::transform`].
        #[serde(default)]
        bounds: UiRect,
        /// Post-layout sub-pixel affine transform applied around the node pivot.
        transform: UiRenderTransform,
        /// Ordered post-process filter operations evaluated when compositing this layer.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        filters: Vec<UiFilterOp>,
        /// 4-byte ASCII layer blend mode tag (`b"norm"`, `b"mul "`, `b"scrn"`, `b"add "`).
        #[serde(
            default = "default_normal_blend_mode",
            skip_serializing_if = "is_normal_blend_mode"
        )]
        blend_mode: [u8; 4],
    },
    /// Pops the matching [`Self::PushLayer`] scope.
    PopLayer,
    /// Pushes a scissor/rounded clip rectangle onto the unified clip stack.
    PushClip {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Clip rectangle and optional corner radius.
        clip: ResolvedUiClipRect,
    },
    /// Pops the matching [`Self::PushClip`] scope.
    PopClip,
    /// Marks a backdrop blur/filter pass-splitting boundary (`LoadOp::Load` resumption on GPU).
    BackdropFilter {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Target backdrop effect rectangle in logical UI coordinates.
        rect: UiRect,
        /// Rounded-rectangle corner radius in logical pixels.
        corner_radius: f32,
        /// Gaussian / Kawase blur radius in logical pixels.
        blur_radius: f32,
    },
    /// Emits a styled or textured quad in painter order.
    Quad {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Resolved quad payload.
        quad: ResolvedUiQuad,
    },
    /// Emits a 2D textured triangle wedge (e.g. `Radial360` fills).
    Triangle {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Resolved triangle payload.
        triangle: ResolvedUiTriangle,
    },
    /// Emits a shaped and measured Rich Text run in the exact same Z/clip stream as quads.
    TextRun {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Resolved text run payload.
        run: ResolvedUiTextRun,
    },
    /// Emits an analytical SDF outer box shadow, glow, or inner inset shadow layer.
    BoxShadow {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Host element logical bounds in canvas coordinates.
        rect: UiRect,
        /// Host rounded-rectangle corner radius in logical pixels.
        corner_radius: f32,
        /// Shadow, glow, or inset shadow descriptor.
        shadow: UiShadowLayer,
    },
    /// Emits an analytical multi-stop `Linear`, `Radial`, or `Conic` gradient rounded quad.
    GradientQuad {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Target logical bounds in canvas coordinates.
        rect: UiRect,
        /// Rounded-rectangle corner radius in logical pixels.
        corner_radius: f32,
        /// Optional stroke border width in logical pixels.
        border_width: f32,
        /// Linear RGBA border stroke color.
        border_color: [f32; 4],
        /// Multi-stop gradient fill definition.
        gradient: UiGradient,
    },
    /// Emits a shaped text run colored by an analytical multi-stop [`UiGradient`].
    GradientTextRun {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Resolved text run payload.
        run: ResolvedUiTextRun,
        /// Multi-stop gradient sampled across the text bounds.
        gradient: UiGradient,
    },
    /// Emits a 2D Bezier/SVG vector canvas tessellated deterministically on CPU.
    VectorPath {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Element logical bounds serving as origin for vector coordinates.
        bounds: UiRect,
        /// Structured Bezier shapes and/or inline SVG path descriptor.
        vector: UiVectorCanvas,
    },
    /// Opens an isolated subtree scope post-processed by a parametric GPU [`UiShaderEffect`].
    PushShaderEffect {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Element logical bounds used for normalized UV coordinates.
        bounds: UiRect,
        /// Parametric GPU shader effect descriptor.
        effect: UiShaderEffect,
    },
    /// Closes the matching [`Self::PushShaderEffect`] scope and composites its output.
    PopShaderEffect,
    /// Displays an externally owned GPU texture (`3D` preview render target or decoded video).
    RenderTargetSurface {
        /// Owning ECS entity raw bits.
        node_bits: u64,
        /// Optional persistent [`EntityGuid`] attached to the entity.
        guid: Option<EntityGuid>,
        /// Effective local painter `z_index`.
        z_index: i32,
        /// Aspect-fitted destination bounds in canvas logical coordinates.
        rect: UiRect,
        /// Aspect-fitted (and optionally Y-flipped) normalized UV coordinates.
        uv: UiRect,
        /// External texture handle registered in `UiTextureRegistry`.
        texture_id: u64,
        /// Linear RGBA tint modulated by ancestor opacity.
        tint: [f32; 4],
        /// Optional rounded-rectangle corner radius in logical pixels.
        corner_radius: f32,
    },
    /// Opens an offscreen cached retained-layer subtree (`U4.2c`).
    PushRetainedLayer {
        /// Owning ECS entity raw bits keying the GPU cache entry.
        node_bits: u64,
        /// Optional domain salt folded into cache fingerprinting.
        cache_key: u64,
        /// Element logical bounds defining cached surface framing.
        bounds: UiRect,
        /// Explicitly invalidates the cached surface for this frame.
        force_dirty: bool,
        /// Throttle interval in frames (`0` = only when dirty/changed, `1` = every frame).
        render_every_n_frames: u32,
    },
    /// Closes the matching [`Self::PushRetainedLayer`] scope and composites the cached surface.
    PopRetainedLayer,
}

/// Complete, canonical, deterministic draw command stream emitted for a single `UiCanvas`.
///
/// Serves as both the headless verification payload for golden snapshots (`U2.4`) and the
/// backend-agnostic input stream consumed by `UnifiedUiRenderer` (`U4.1a`) and `rayon` (`U8.3`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ResolvedUiDrawStream {
    /// Draw stream schema revision (`CURRENT_DRAW_STREAM_VERSION`).
    pub format_version: u32,
    /// Root canvas entity raw bits.
    pub canvas_entity_bits: Option<u64>,
    /// Optional persistent [`EntityGuid`] of the canvas entity.
    pub canvas_guid: Option<EntityGuid>,
    /// Canvas `sorting_order` copied from [`UiCanvas`](ae_plugin_api::UiCanvas).
    pub sorting_order: i32,
    /// Ordered draw, clip, and layer instructions (painter back-to-front order).
    pub items: Vec<ResolvedUiDrawItem>,
    /// Total emitted [`ResolvedUiDrawItem::Quad`] count.
    pub quad_count: u32,
    /// Total emitted [`ResolvedUiDrawItem::Triangle`] count.
    pub triangle_count: u32,
    /// Total emitted [`ResolvedUiDrawItem::TextRun`] count.
    pub text_run_count: u32,
    /// Total UTF-8 scalar glyphs emitted across all [`ResolvedUiTextRun`] items.
    pub glyph_count: u32,
}
