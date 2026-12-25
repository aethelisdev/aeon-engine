// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic 64-bit FNV-1a fingerprinting over `UiRetainedLayer` draw command scopes.

use ae_plugin_api::UiRect;
use ae_ui_core::UiHdrConfig;
use ae_ui_reactive::{ResolvedUiDrawItem, canonicalize_f32};
use glam::Affine2;

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01B3;

/// Computes a deterministic 64-bit FNV-1a fingerprint over a `UiRetainedLayer` scope.
#[must_use]
pub fn fingerprint_retained_scope(
    cache_key: u64,
    bounds: UiRect,
    parent_xform: Affine2,
    parent_alpha: f32,
    scale_factor: f32,
    hdr: UiHdrConfig,
    items: &[ResolvedUiDrawItem],
) -> u64 {
    let mut h = FnvHasher(FNV_OFFSET);
    h.u64(cache_key);
    h.rect(bounds);
    for v in parent_xform.matrix2.to_cols_array() {
        h.f32(v);
    }
    h.f32(parent_xform.translation.x);
    h.f32(parent_xform.translation.y);
    h.f32(parent_alpha);
    h.f32(scale_factor);
    h.u8(hdr.color_space as u8);
    h.u8(hdr.gamut as u8);
    h.f32(hdr.paper_white_nits);
    h.f32(hdr.peak_luminance_nits);
    h.u64(items.len() as u64);
    for item in items {
        hash_draw_item(&mut h, item);
    }
    h.0
}

struct FnvHasher(u64);

impl FnvHasher {
    #[inline]
    fn u8(&mut self, b: u8) {
        self.0 ^= u64::from(b);
        self.0 = self.0.wrapping_mul(FNV_PRIME);
    }

    #[inline]
    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.u8(b);
        }
    }

    #[inline]
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }

    #[inline]
    fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }

    #[inline]
    fn f32(&mut self, v: f32) {
        self.bytes(&canonicalize_f32(v).to_bits().to_le_bytes());
    }

    #[inline]
    fn rect(&mut self, r: UiRect) {
        self.f32(r.min_x);
        self.f32(r.min_y);
        self.f32(r.max_x);
        self.f32(r.max_y);
    }

    #[inline]
    fn rgba(&mut self, c: [f32; 4]) {
        for ch in c {
            self.f32(ch);
        }
    }

    #[inline]
    fn opt_u64(&mut self, v: Option<u64>) {
        match v {
            Some(x) => {
                self.u8(1);
                self.u64(x);
            }
            None => self.u8(0),
        }
    }
}

fn hash_draw_item(h: &mut FnvHasher, item: &ResolvedUiDrawItem) {
    match item {
        ResolvedUiDrawItem::Quad {
            node_bits,
            z_index,
            quad,
            ..
        } => {
            h.u8(1);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(quad.rect);
            h.rect(quad.uv);
            h.rgba(quad.color);
            h.rgba(quad.border_color);
            h.f32(quad.border_width);
            h.f32(quad.corner_radius);
            h.opt_u64(quad.texture_id);
        }
        ResolvedUiDrawItem::Triangle {
            node_bits,
            z_index,
            triangle,
            ..
        } => {
            h.u8(2);
            h.u64(*node_bits);
            h.i32(*z_index);
            for p in triangle.positions {
                h.f32(p[0]);
                h.f32(p[1]);
            }
            for uv in triangle.uvs {
                h.f32(uv[0]);
                h.f32(uv[1]);
            }
            h.rgba(triangle.color);
            h.opt_u64(triangle.texture_id);
        }
        ResolvedUiDrawItem::TextRun { .. } | ResolvedUiDrawItem::RenderTargetSurface { .. } => {
            hash_text_or_surface(h, item)
        }
        ResolvedUiDrawItem::PushClip { node_bits, clip } => {
            h.u8(5);
            h.u64(*node_bits);
            h.rect(clip.rect);
            h.f32(clip.corner_radius);
            hash_mask_shape(h, clip.shape);
        }
        ResolvedUiDrawItem::PopClip => h.u8(6),
        ResolvedUiDrawItem::PushLayer {
            node_bits,
            alpha,
            isolated,
            bounds,
            transform,
            filters,
            blend_mode,
            ..
        } => hash_layer_push(
            h,
            LayerPushHashSpec {
                node_bits: *node_bits,
                alpha: *alpha,
                isolated: *isolated,
                bounds: *bounds,
                transform: *transform,
                filters,
                blend_mode: *blend_mode,
            },
        ),
        ResolvedUiDrawItem::PopLayer => h.u8(8),
        ResolvedUiDrawItem::BackdropFilter {
            node_bits,
            rect,
            corner_radius,
            blur_radius,
        } => {
            h.u8(9);
            h.u64(*node_bits);
            h.rect(*rect);
            h.f32(*corner_radius);
            h.f32(*blur_radius);
        }
        other => hash_effect_or_retained(h, other),
    }
}

fn hash_text_or_surface(h: &mut FnvHasher, item: &ResolvedUiDrawItem) {
    match item {
        ResolvedUiDrawItem::TextRun {
            node_bits,
            z_index,
            run,
            ..
        } => {
            h.u8(3);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(run.bounds);
            h.f32(run.font_size);
            h.rgba(run.color);
            h.bytes(run.text.as_bytes());
            h.u64(run.inline_icons.len() as u64);
        }
        ResolvedUiDrawItem::RenderTargetSurface {
            node_bits,
            z_index,
            rect,
            uv,
            texture_id,
            tint,
            corner_radius,
            ..
        } => {
            h.u8(4);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(*rect);
            h.rect(*uv);
            h.u64(*texture_id);
            h.rgba(*tint);
            h.f32(*corner_radius);
        }
        _ => {}
    }
}

fn hash_mask_shape(h: &mut FnvHasher, shape: ae_plugin_api::UiMaskShape) {
    match shape {
        ae_plugin_api::UiMaskShape::Rect => h.u8(0),
        ae_plugin_api::UiMaskShape::RoundedRect => h.u8(1),
        ae_plugin_api::UiMaskShape::Circle => h.u8(2),
        ae_plugin_api::UiMaskShape::AlphaTexture {
            texture_id,
            threshold,
            inverted,
            feather_px,
        } => {
            h.u8(3);
            h.u64(texture_id);
            h.f32(threshold.unwrap_or(-1.0));
            h.u8(u8::from(inverted));
            h.f32(feather_px);
        }
    }
}

struct LayerPushHashSpec<'a> {
    node_bits: u64,
    alpha: f32,
    isolated: bool,
    bounds: UiRect,
    transform: ae_plugin_api::UiRenderTransform,
    filters: &'a [ae_plugin_api::UiFilterOp],
    blend_mode: [u8; 4],
}

fn hash_layer_push(h: &mut FnvHasher, spec: LayerPushHashSpec<'_>) {
    let LayerPushHashSpec {
        node_bits,
        alpha,
        isolated,
        bounds,
        transform,
        filters,
        blend_mode,
    } = spec;
    h.u8(7);
    h.u64(node_bits);
    h.f32(alpha);
    h.u8(u8::from(isolated));
    h.rect(bounds);
    for b in blend_mode {
        h.u8(b);
    }
    for v in transform.translation {
        h.f32(v);
    }
    for v in transform.scale {
        h.f32(v);
    }
    h.f32(transform.rotation_deg);
    for v in transform.shear {
        h.f32(v);
    }
    for v in transform.pivot {
        h.f32(v);
    }
    h.u64(filters.len() as u64);
    for f in filters {
        match *f {
            ae_plugin_api::UiFilterOp::Blur(r) => {
                h.u8(0);
                h.f32(r);
            }
            ae_plugin_api::UiFilterOp::Brightness(v) => {
                h.u8(1);
                h.f32(v);
            }
            ae_plugin_api::UiFilterOp::Contrast(v) => {
                h.u8(2);
                h.f32(v);
            }
            ae_plugin_api::UiFilterOp::Saturate(v) => {
                h.u8(3);
                h.f32(v);
            }
            ae_plugin_api::UiFilterOp::DropShadow {
                offset,
                blur_radius,
                color,
            } => {
                h.u8(4);
                h.f32(offset[0]);
                h.f32(offset[1]);
                h.f32(blur_radius);
                h.rgba(color);
            }
            ae_plugin_api::UiFilterOp::BackdropFilter {
                blur_radius,
                brightness,
                contrast,
                saturate,
            } => {
                h.u8(5);
                h.f32(blur_radius);
                h.f32(brightness);
                h.f32(contrast);
                h.f32(saturate);
            }
        }
    }
}

fn hash_effect_or_retained(h: &mut FnvHasher, item: &ResolvedUiDrawItem) {
    match item {
        ResolvedUiDrawItem::BoxShadow {
            node_bits,
            z_index,
            rect,
            corner_radius,
            shadow,
            ..
        } => {
            h.u8(10);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(*rect);
            h.f32(*corner_radius);
            h.f32(shadow.offset[0]);
            h.f32(shadow.offset[1]);
            h.f32(shadow.blur_radius);
            h.f32(shadow.spread);
            h.rgba(shadow.color);
            h.u8(u8::from(shadow.inset));
        }
        ResolvedUiDrawItem::GradientQuad {
            node_bits,
            z_index,
            rect,
            corner_radius,
            border_width,
            border_color,
            gradient,
            ..
        } => {
            h.u8(11);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(*rect);
            h.f32(*corner_radius);
            h.f32(*border_width);
            h.rgba(*border_color);
            hash_gradient(h, gradient);
        }
        ResolvedUiDrawItem::GradientTextRun {
            node_bits,
            z_index,
            run,
            gradient,
            ..
        } => {
            h.u8(12);
            h.u64(*node_bits);
            h.i32(*z_index);
            h.rect(run.bounds);
            h.f32(run.font_size);
            h.bytes(run.text.as_bytes());
            hash_gradient(h, gradient);
        }
        ResolvedUiDrawItem::VectorPath {
            node_bits,
            z_index,
            bounds,
            vector,
            ..
        } => hash_vector_canvas(h, *node_bits, *z_index, *bounds, vector),
        ResolvedUiDrawItem::PushShaderEffect {
            node_bits,
            bounds,
            effect,
        } => {
            h.u8(14);
            h.u64(*node_bits);
            h.rect(*bounds);
            h.u8(effect.kind as u8);
            h.f32(effect.amount);
            h.f32(effect.speed);
            h.f32(effect.time);
            h.f32(effect.scale);
            h.rgba(effect.color);
            h.rgba(effect.params);
        }
        ResolvedUiDrawItem::PopShaderEffect => h.u8(15),
        ResolvedUiDrawItem::PushRetainedLayer {
            node_bits,
            cache_key,
            bounds,
            force_dirty,
            render_every_n_frames,
        } => {
            h.u8(16);
            h.u64(*node_bits);
            h.u64(*cache_key);
            h.rect(*bounds);
            h.u8(u8::from(*force_dirty));
            h.i32(*render_every_n_frames as i32);
        }
        ResolvedUiDrawItem::PopRetainedLayer => h.u8(17),
        _ => {}
    }
}

fn hash_vector_canvas(
    h: &mut FnvHasher,
    node_bits: u64,
    z_index: i32,
    bounds: UiRect,
    vector: &ae_plugin_api::UiVectorCanvas,
) {
    h.u8(13);
    h.u64(node_bits);
    h.i32(z_index);
    h.rect(bounds);
    match &vector.svg_path {
        Some(svg) => {
            h.u8(1);
            h.bytes(svg.as_bytes());
        }
        None => h.u8(0),
    }
    h.rgba(vector.svg_fill.unwrap_or([0.0; 4]));
    h.rgba(vector.svg_stroke.unwrap_or([0.0; 4]));
    h.f32(vector.svg_stroke_width);
    h.u64(vector.shapes.len() as u64);
    for shape in &vector.shapes {
        h.rgba(shape.fill_color.unwrap_or([0.0; 4]));
        h.rgba(shape.stroke_color.unwrap_or([0.0; 4]));
        h.f32(shape.stroke_width);
        h.u64(shape.commands.len() as u64);
    }
}

fn hash_gradient(h: &mut FnvHasher, grad: &ae_plugin_api::UiGradient) {
    match grad.kind {
        ae_plugin_api::UiGradientKind::Linear { angle_deg } => {
            h.u8(0);
            h.f32(angle_deg);
        }
        ae_plugin_api::UiGradientKind::Radial { center, radius } => {
            h.u8(1);
            h.f32(center[0]);
            h.f32(center[1]);
            h.f32(radius);
        }
        ae_plugin_api::UiGradientKind::Conic {
            center,
            start_angle_deg,
        } => {
            h.u8(2);
            h.f32(center[0]);
            h.f32(center[1]);
            h.f32(start_angle_deg);
        }
    }
    h.u64(grad.stops.len() as u64);
    for s in &grad.stops {
        h.f32(s.offset);
        h.rgba(s.color);
    }
}
