// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless draw-stream emitters for `U4.2b` gradients, box/inner shadows & glows, 2D Bezier/SVG
//! vector canvases, and parametric UI shader effect scopes.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, UiBoxShadow, UiButton, UiGradient, UiGradientStop, UiPanel, UiRect, UiShaderEffect,
    UiShadowLayer, UiVectorCanvas,
};
use ae_ui_core::contract::UiResolvedWidgetStyle;

use super::types::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, canonicalize_f32, canonicalize_rect,
    canonicalize_rgba,
};

/// Parameters forwarded to [`emit_box_shadows`].
pub(super) struct BoxShadowEmitSpec<'a> {
    pub entity: Entity,
    pub guid: Option<EntityGuid>,
    pub z_index: i32,
    pub rect: UiRect,
    pub alpha: f32,
    pub style: Option<&'a UiResolvedWidgetStyle>,
    pub inset_pass: bool,
}

fn resolve_shadow_corner_radius(
    world: &World,
    entity: Entity,
    style: Option<&UiResolvedWidgetStyle>,
) -> f32 {
    if let Ok(panel) = world.get_copied::<UiPanel>(entity) {
        return canonicalize_f32(panel.corner_radius).max(0.0);
    }
    if let Some(r) = style.and_then(|s| s.corner_radius) {
        return canonicalize_f32(r).max(0.0);
    }
    if world.inspect::<UiButton, _>(entity, |_| ()).is_ok() {
        return 4.0;
    }
    0.0
}

/// Emits outer (`inset == false`) or inner (`inset == true`) shadow layers attached to `entity`.
pub(super) fn emit_box_shadows(
    world: &World,
    spec: BoxShadowEmitSpec<'_>,
    stream: &mut ResolvedUiDrawStream,
) {
    let corner_radius = resolve_shadow_corner_radius(world, spec.entity, spec.style);
    let node_bits = spec.entity.to_bits().get();
    let _ = world.inspect::<UiBoxShadow, _>(spec.entity, |stack| {
        for raw in &stack.shadows {
            if raw.inset != spec.inset_pass {
                continue;
            }
            let mut shadow = raw.sanitized();
            shadow.color[3] = canonicalize_f32(shadow.color[3] * spec.alpha).clamp(0.0, 1.0);
            if shadow.color[3] <= 0.0005 {
                continue;
            }
            stream.items.push(ResolvedUiDrawItem::BoxShadow {
                node_bits,
                guid: spec.guid,
                z_index: spec.z_index,
                rect: canonicalize_rect(spec.rect),
                corner_radius,
                shadow: UiShadowLayer {
                    offset: [
                        canonicalize_f32(shadow.offset[0]),
                        canonicalize_f32(shadow.offset[1]),
                    ],
                    blur_radius: canonicalize_f32(shadow.blur_radius).max(0.0),
                    spread: canonicalize_f32(shadow.spread),
                    color: shadow.color,
                    inset: shadow.inset,
                },
            });
        }
    });
}

/// Scales a [`UiGradient`]'s stop alphas by `alpha` and canonicalizes all stop/kind floats.
#[must_use]
pub(super) fn scaled_gradient(raw: &UiGradient, alpha: f32) -> UiGradient {
    let mut grad = raw.sanitized();
    for stop in &mut grad.stops {
        stop.color[3] = canonicalize_f32(stop.color[3] * alpha).clamp(0.0, 1.0);
    }
    if grad.stops.is_empty() {
        grad.stops.push(UiGradientStop {
            offset: 0.0,
            color: [1.0, 1.0, 1.0, canonicalize_f32(alpha).clamp(0.0, 1.0)],
        });
    }
    grad
}

/// Upgrades a newly emitted panel/button [`ResolvedUiDrawItem::Quad`] to
/// [`ResolvedUiDrawItem::GradientQuad`] and decrements `stream.quad_count`.
pub(super) fn promote_panel_quad_to_gradient(
    start_len: usize,
    gradient: &UiGradient,
    stream: &mut ResolvedUiDrawStream,
) {
    let Some(item) = stream.items.get_mut(start_len) else {
        return;
    };
    if let ResolvedUiDrawItem::Quad {
        node_bits,
        guid,
        z_index,
        quad,
    } = item
    {
        *item = ResolvedUiDrawItem::GradientQuad {
            node_bits: *node_bits,
            guid: *guid,
            z_index: *z_index,
            rect: quad.rect,
            corner_radius: quad.corner_radius,
            border_width: quad.border_width,
            border_color: quad.border_color,
            gradient: gradient.clone(),
        };
        stream.quad_count = stream.quad_count.saturating_sub(1);
    }
}

/// Upgrades newly emitted [`ResolvedUiDrawItem::TextRun`] entries to
/// [`ResolvedUiDrawItem::GradientTextRun`] without dummy placeholders or cloning `run`,
/// keeping `stream.text_run_count` accurate for plain `TextRun` items.
pub(super) fn promote_text_runs_to_gradient(
    start_len: usize,
    gradient: &UiGradient,
    stream: &mut ResolvedUiDrawStream,
) {
    if start_len >= stream.items.len() {
        return;
    }
    let tail = stream.items.split_off(start_len);
    for item in tail {
        match item {
            ResolvedUiDrawItem::TextRun {
                node_bits,
                guid,
                z_index,
                run,
            } => {
                stream.text_run_count = stream.text_run_count.saturating_sub(1);
                stream.items.push(ResolvedUiDrawItem::GradientTextRun {
                    node_bits,
                    guid,
                    z_index,
                    run,
                    gradient: gradient.clone(),
                });
            }
            other => stream.items.push(other),
        }
    }
}

fn sanitize_vector_rgba(rgba: [f32; 4], alpha: f32) -> [f32; 4] {
    let mut c = canonicalize_rgba(rgba);
    c[0] = c[0].clamp(0.0, 1.0);
    c[1] = c[1].clamp(0.0, 1.0);
    c[2] = c[2].clamp(0.0, 1.0);
    c[3] = canonicalize_f32(c[3] * alpha).clamp(0.0, 1.0);
    c
}

/// Emits a [`ResolvedUiDrawItem::VectorPath`] instruction when `entity` carries [`UiVectorCanvas`].
pub(super) fn emit_vector_canvas(
    world: &World,
    entity: Entity,
    guid: Option<EntityGuid>,
    z_index: i32,
    bounds: UiRect,
    alpha: f32,
    stream: &mut ResolvedUiDrawStream,
) {
    let Ok(mut vector) = world.get_cloned::<UiVectorCanvas>(entity) else {
        return;
    };
    for shape in &mut vector.shapes {
        if let Some(fill) = &mut shape.fill_color {
            *fill = sanitize_vector_rgba(*fill, alpha);
        }
        if let Some(stroke) = &mut shape.stroke_color {
            *stroke = sanitize_vector_rgba(*stroke, alpha);
        }
        shape.stroke_width = canonicalize_f32(shape.stroke_width).max(0.0);
    }
    if let Some(fill) = &mut vector.svg_fill {
        *fill = sanitize_vector_rgba(*fill, alpha);
    }
    if let Some(stroke) = &mut vector.svg_stroke {
        *stroke = sanitize_vector_rgba(*stroke, alpha);
    }
    vector.svg_stroke_width = canonicalize_f32(vector.svg_stroke_width).max(0.0);
    vector.tolerance_px = canonicalize_f32(vector.tolerance_px).max(0.1);
    stream.items.push(ResolvedUiDrawItem::VectorPath {
        node_bits: entity.to_bits().get(),
        guid,
        z_index,
        bounds: canonicalize_rect(bounds),
        vector,
    });
}

/// Fetches and sanitizes an optional [`UiShaderEffect`] attached to `entity`.
#[must_use]
pub(super) fn fetch_shader_effect(world: &World, entity: Entity) -> Option<UiShaderEffect> {
    world
        .get_copied::<UiShaderEffect>(entity)
        .ok()
        .map(UiShaderEffect::sanitized)
}

#[inline]
pub(crate) fn modulate_alpha(rgba: [f32; 4], alpha: f32) -> [f32; 4] {
    let mut out = super::types::canonicalize_rgba(rgba);
    out[3] = canonicalize_f32(out[3] * alpha).clamp(0.0, 1.0);
    out
}

pub(crate) fn collect_inline_icons(
    fitted: &ae_ui_core::rich_text::FittedRichTextResult,
    default_tint: [f32; 4],
    alpha: f32,
    icon_textures: Option<&std::collections::BTreeMap<String, u64>>,
    action_icon_textures: Option<&std::collections::BTreeMap<String, u64>>,
) -> Vec<super::types::ResolvedUiInlineIcon> {
    if icon_textures.is_none() && action_icon_textures.is_none() {
        return Vec::new();
    }
    let display_chars = fitted.display_text.chars().count();
    let mut icons = Vec::new();
    for seg in &fitted.parsed.segments {
        let resolved = match seg {
            ae_ui_core::rich_text::RichTextSegment::InlineIcon {
                asset_key,
                style,
                glyph_index,
            } if *glyph_index < display_chars => icon_textures
                .and_then(|m| m.get(asset_key))
                .copied()
                .map(|id| (*glyph_index, style, id)),
            ae_ui_core::rich_text::RichTextSegment::ActionGlyph {
                action_name,
                style,
                glyph_index,
            } if *glyph_index < display_chars => action_icon_textures
                .and_then(|m| m.get(action_name))
                .copied()
                .map(|id| (*glyph_index, style, id)),
            _ => None,
        };
        if let Some((glyph_index, style, texture_id)) = resolved {
            let tint = style
                .color
                .map_or(default_tint, |c| modulate_alpha(c, alpha));
            let size_px = canonicalize_f32(
                style
                    .font_size_override
                    .unwrap_or(fitted.resolved_font_size),
            );
            icons.push(super::types::ResolvedUiInlineIcon {
                glyph_index,
                texture_id,
                tint,
                size_px,
            });
        }
    }
    icons
}

/// Resolves `<a href=...>` spans into logical rectangles and emits underline quads into `stream`.
pub(crate) fn collect_text_links_and_emit_underlines(
    fitted: &ae_ui_core::rich_text::FittedRichTextResult,
    bounds: UiRect,
    underline_color: [f32; 4],
    target_meta: (u64, Option<EntityGuid>, i32),
    stream: &mut ResolvedUiDrawStream,
) -> Vec<super::types::ResolvedUiTextLink> {
    if fitted.parsed.links.is_empty() {
        return Vec::new();
    }
    let total_glyphs = fitted.parsed.total_glyph_count.max(1) as f32;
    let measured_w = canonicalize_f32(fitted.measured.width).min(bounds.width());
    let measured_h = canonicalize_f32(fitted.measured.height).min(bounds.height());
    let base_y = (bounds.min_y + ((bounds.height() - measured_h) * 0.5).max(0.0)).min(bounds.max_y);
    let max_y = (base_y + measured_h.max(fitted.resolved_font_size)).min(bounds.max_y);
    let underline_y = (max_y - 1.5).max(bounds.min_y);
    let (node_bits, guid, z_index) = target_meta;
    let mut out = Vec::with_capacity(fitted.parsed.links.len());
    for link in &fitted.parsed.links {
        let start_frac = (link.glyph_start as f32 / total_glyphs).clamp(0.0, 1.0);
        let end_frac = (link.glyph_end as f32 / total_glyphs).clamp(start_frac, 1.0);
        let min_x = bounds.min_x + measured_w * start_frac;
        let max_x = (bounds.min_x + measured_w * end_frac).max(min_x);
        if max_x <= min_x {
            continue;
        }
        let rect = canonicalize_rect(UiRect::new(min_x, base_y, max_x, max_y));
        out.push(super::types::ResolvedUiTextLink {
            href: link.href.clone(),
            glyph_start: link.glyph_start,
            glyph_end: link.glyph_end,
            rect,
        });
        stream.items.push(ResolvedUiDrawItem::Quad {
            node_bits,
            guid,
            z_index: z_index.saturating_add(1),
            quad: super::types::ResolvedUiQuad {
                rect: UiRect::new(
                    min_x,
                    underline_y,
                    max_x,
                    (underline_y + 1.0).min(bounds.max_y),
                ),
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color: underline_color,
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 0.0,
                texture_id: None,
            },
        });
    }
    out
}
