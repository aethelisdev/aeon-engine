// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Epsilon-aware structural comparators for [`LayoutTreeNodeSnapshot`] and [`ResolvedUiDrawItem`].

use ae_plugin_api::{
    UiFilterOp, UiGradient, UiGradientKind, UiMaskShape, UiRect, UiRenderTransform, UiShaderEffect,
    UiShadowLayer, UiVectorCanvas, UiVectorPathCmd, UiVectorShape,
};
use ae_ui_reactive::draw_stream::{ResolvedUiDrawItem, ResolvedUiTextRun};

use super::snapshot::LayoutTreeNodeSnapshot;

pub(super) fn layout_node_matches(
    a: &LayoutTreeNodeSnapshot,
    b: &LayoutTreeNodeSnapshot,
    eps: f32,
) -> bool {
    a.entity_bits == b.entity_bits
        && a.parent_bits == b.parent_bits
        && a.guid == b.guid
        && a.resolved_direction == b.resolved_direction
        && a.participated_in_flow == b.participated_in_flow
        && a.visible == b.visible
        && rect_approx_eq(a.rect, b.rect, eps)
        && rect_approx_eq(a.hit_test_rect, b.hit_test_rect, eps)
        && approx_eq(a.resolved_alpha, b.resolved_alpha, eps)
        && transform_approx_eq(a.render_transform, b.render_transform, eps)
}

pub(super) fn draw_item_matches(a: &ResolvedUiDrawItem, b: &ResolvedUiDrawItem, eps: f32) -> bool {
    draw_core_item_matches(a, b, eps) || draw_paint_item_matches(a, b, eps)
}

fn draw_core_item_matches(a: &ResolvedUiDrawItem, b: &ResolvedUiDrawItem, eps: f32) -> bool {
    match (a, b) {
        (
            ResolvedUiDrawItem::PushLayer {
                node_bits: na,
                guid: ga,
                alpha: aa,
                isolated: ia,
                bounds: ba,
                transform: ta,
                filters: fa,
                blend_mode: ma,
            },
            ResolvedUiDrawItem::PushLayer {
                node_bits: nb,
                guid: gb,
                alpha: ab,
                isolated: ib,
                bounds: bb,
                transform: tb,
                filters: fb,
                blend_mode: mb,
            },
        ) => {
            na == nb
                && ga == gb
                && ia == ib
                && ma == mb
                && approx_eq(*aa, *ab, eps)
                && rect_approx_eq(*ba, *bb, eps)
                && transform_approx_eq(*ta, *tb, eps)
                && filter_list_matches(fa, fb, eps)
        }
        (ResolvedUiDrawItem::PopLayer, ResolvedUiDrawItem::PopLayer)
        | (ResolvedUiDrawItem::PopClip, ResolvedUiDrawItem::PopClip) => true,
        (
            ResolvedUiDrawItem::PushClip {
                node_bits: na,
                clip: ca,
            },
            ResolvedUiDrawItem::PushClip {
                node_bits: nb,
                clip: cb,
            },
        ) => {
            na == nb
                && rect_approx_eq(ca.rect, cb.rect, eps)
                && approx_eq(ca.corner_radius, cb.corner_radius, eps)
                && mask_shape_matches(ca.shape, cb.shape, eps)
        }
        (
            ResolvedUiDrawItem::Quad {
                node_bits: na,
                guid: ga,
                z_index: za,
                quad: qa,
            },
            ResolvedUiDrawItem::Quad {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                quad: qb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && rect_approx_eq(qa.rect, qb.rect, eps)
                && rect_approx_eq(qa.uv, qb.uv, eps)
                && rgba_approx_eq(qa.color, qb.color, eps)
                && rgba_approx_eq(qa.border_color, qb.border_color, eps)
                && approx_eq(qa.border_width, qb.border_width, eps)
                && approx_eq(qa.corner_radius, qb.corner_radius, eps)
                && qa.texture_id == qb.texture_id
        }
        (
            ResolvedUiDrawItem::Triangle {
                node_bits: na,
                guid: ga,
                z_index: za,
                triangle: ta,
            },
            ResolvedUiDrawItem::Triangle {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                triangle: tb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && ta.texture_id == tb.texture_id
                && rgba_approx_eq(ta.color, tb.color, eps)
                && vec2_slice_approx_eq(&ta.positions, &tb.positions, eps)
                && vec2_slice_approx_eq(&ta.uvs, &tb.uvs, eps)
        }
        (
            ResolvedUiDrawItem::TextRun {
                node_bits: na,
                guid: ga,
                z_index: za,
                run: ra,
            },
            ResolvedUiDrawItem::TextRun {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                run: rb,
            },
        ) => na == nb && ga == gb && za == zb && text_run_matches(ra, rb, eps),
        (
            ResolvedUiDrawItem::BackdropFilter {
                node_bits: na,
                rect: ra,
                corner_radius: ca,
                blur_radius: ba,
            },
            ResolvedUiDrawItem::BackdropFilter {
                node_bits: nb,
                rect: rb,
                corner_radius: cb,
                blur_radius: bb,
            },
        ) => {
            na == nb
                && rect_approx_eq(*ra, *rb, eps)
                && approx_eq(*ca, *cb, eps)
                && approx_eq(*ba, *bb, eps)
        }
        _ => false,
    }
}

fn draw_paint_item_matches(a: &ResolvedUiDrawItem, b: &ResolvedUiDrawItem, eps: f32) -> bool {
    match (a, b) {
        (
            ResolvedUiDrawItem::BoxShadow {
                node_bits: na,
                guid: ga,
                z_index: za,
                rect: ra,
                corner_radius: ca,
                shadow: sa,
            },
            ResolvedUiDrawItem::BoxShadow {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                rect: rb,
                corner_radius: cb,
                shadow: sb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && rect_approx_eq(*ra, *rb, eps)
                && approx_eq(*ca, *cb, eps)
                && shadow_layer_matches(*sa, *sb, eps)
        }
        (
            ResolvedUiDrawItem::GradientQuad {
                node_bits: na,
                guid: ga,
                z_index: za,
                rect: ra,
                corner_radius: ca,
                border_width: bwa,
                border_color: bca,
                gradient: gra,
            },
            ResolvedUiDrawItem::GradientQuad {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                rect: rb,
                corner_radius: cb,
                border_width: bwb,
                border_color: bcb,
                gradient: grb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && rect_approx_eq(*ra, *rb, eps)
                && approx_eq(*ca, *cb, eps)
                && approx_eq(*bwa, *bwb, eps)
                && rgba_approx_eq(*bca, *bcb, eps)
                && gradient_matches(gra, grb, eps)
        }
        (
            ResolvedUiDrawItem::GradientTextRun {
                node_bits: na,
                guid: ga,
                z_index: za,
                run: ra,
                gradient: gra,
            },
            ResolvedUiDrawItem::GradientTextRun {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                run: rb,
                gradient: grb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && text_run_matches(ra, rb, eps)
                && gradient_matches(gra, grb, eps)
        }
        (
            ResolvedUiDrawItem::VectorPath {
                node_bits: na,
                guid: ga,
                z_index: za,
                bounds: ba,
                vector: va,
            },
            ResolvedUiDrawItem::VectorPath {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                bounds: bb,
                vector: vb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && rect_approx_eq(*ba, *bb, eps)
                && vector_canvas_matches(va, vb, eps)
        }
        (
            ResolvedUiDrawItem::PushShaderEffect {
                node_bits: na,
                bounds: ba,
                effect: ea,
            },
            ResolvedUiDrawItem::PushShaderEffect {
                node_bits: nb,
                bounds: bb,
                effect: eb,
            },
        ) => na == nb && rect_approx_eq(*ba, *bb, eps) && shader_effect_matches(*ea, *eb, eps),
        (ResolvedUiDrawItem::PopShaderEffect, ResolvedUiDrawItem::PopShaderEffect) => true,
        (
            ResolvedUiDrawItem::RenderTargetSurface {
                node_bits: na,
                guid: ga,
                z_index: za,
                rect: ra,
                uv: ua,
                texture_id: ta,
                tint: tca,
                corner_radius: ca,
            },
            ResolvedUiDrawItem::RenderTargetSurface {
                node_bits: nb,
                guid: gb,
                z_index: zb,
                rect: rb,
                uv: ub,
                texture_id: tb,
                tint: tcb,
                corner_radius: cb,
            },
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && rect_approx_eq(*ra, *rb, eps)
                && rect_approx_eq(*ua, *ub, eps)
                && ta == tb
                && rgba_approx_eq(*tca, *tcb, eps)
                && approx_eq(*ca, *cb, eps)
        }
        (
            ResolvedUiDrawItem::PushRetainedLayer {
                node_bits: na,
                cache_key: ka,
                bounds: ba,
                force_dirty: da,
                render_every_n_frames: fa,
            },
            ResolvedUiDrawItem::PushRetainedLayer {
                node_bits: nb,
                cache_key: kb,
                bounds: bb,
                force_dirty: db,
                render_every_n_frames: fb,
            },
        ) => na == nb && ka == kb && rect_approx_eq(*ba, *bb, eps) && da == db && fa == fb,
        (ResolvedUiDrawItem::PopRetainedLayer, ResolvedUiDrawItem::PopRetainedLayer) => true,
        _ => false,
    }
}

#[inline]
pub(super) fn approx_eq(a: f32, b: f32, eps: f32) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= eps
}

#[inline]
fn rect_approx_eq(a: UiRect, b: UiRect, eps: f32) -> bool {
    approx_eq(a.min_x, b.min_x, eps)
        && approx_eq(a.min_y, b.min_y, eps)
        && approx_eq(a.max_x, b.max_x, eps)
        && approx_eq(a.max_y, b.max_y, eps)
}

#[inline]
fn rgba_approx_eq(a: [f32; 4], b: [f32; 4], eps: f32) -> bool {
    approx_eq(a[0], b[0], eps)
        && approx_eq(a[1], b[1], eps)
        && approx_eq(a[2], b[2], eps)
        && approx_eq(a[3], b[3], eps)
}

#[inline]
fn opt_rgba_approx_eq(a: Option<[f32; 4]>, b: Option<[f32; 4]>, eps: f32) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => rgba_approx_eq(x, y, eps),
        _ => false,
    }
}

#[inline]
fn transform_approx_eq(a: UiRenderTransform, b: UiRenderTransform, eps: f32) -> bool {
    approx_eq(a.translation[0], b.translation[0], eps)
        && approx_eq(a.translation[1], b.translation[1], eps)
        && approx_eq(a.scale[0], b.scale[0], eps)
        && approx_eq(a.scale[1], b.scale[1], eps)
        && approx_eq(a.rotation_deg, b.rotation_deg, eps)
        && approx_eq(a.shear[0], b.shear[0], eps)
        && approx_eq(a.shear[1], b.shear[1], eps)
        && approx_eq(a.pivot[0], b.pivot[0], eps)
        && approx_eq(a.pivot[1], b.pivot[1], eps)
}

fn vec2_slice_approx_eq(a: &[[f32; 2]], b: &[[f32; 2]], eps: f32) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| approx_eq(x[0], y[0], eps) && approx_eq(x[1], y[1], eps))
}

fn f32_slice_approx_eq(a: &[f32], b: &[f32], eps: f32) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| approx_eq(*x, *y, eps))
}

fn mask_shape_matches(a: UiMaskShape, b: UiMaskShape, eps: f32) -> bool {
    match (a, b) {
        (UiMaskShape::Rect, UiMaskShape::Rect)
        | (UiMaskShape::RoundedRect, UiMaskShape::RoundedRect)
        | (UiMaskShape::Circle, UiMaskShape::Circle) => true,
        (
            UiMaskShape::AlphaTexture {
                texture_id: ta,
                threshold: tha,
                inverted: ia,
                feather_px: fa,
            },
            UiMaskShape::AlphaTexture {
                texture_id: tb,
                threshold: thb,
                inverted: ib,
                feather_px: fb,
            },
        ) => {
            ta == tb
                && ia == ib
                && approx_eq(fa, fb, eps)
                && match (tha, thb) {
                    (None, None) => true,
                    (Some(x), Some(y)) => approx_eq(x, y, eps),
                    _ => false,
                }
        }
        _ => false,
    }
}

fn filter_list_matches(a: &[UiFilterOp], b: &[UiFilterOp], eps: f32) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(fa, fb)| match (fa, fb) {
            (UiFilterOp::Blur(x), UiFilterOp::Blur(y))
            | (UiFilterOp::Brightness(x), UiFilterOp::Brightness(y))
            | (UiFilterOp::Contrast(x), UiFilterOp::Contrast(y))
            | (UiFilterOp::Saturate(x), UiFilterOp::Saturate(y)) => approx_eq(*x, *y, eps),
            (
                UiFilterOp::DropShadow {
                    offset: oa,
                    blur_radius: ba,
                    color: ca,
                },
                UiFilterOp::DropShadow {
                    offset: ob,
                    blur_radius: bb,
                    color: cb,
                },
            ) => {
                approx_eq(oa[0], ob[0], eps)
                    && approx_eq(oa[1], ob[1], eps)
                    && approx_eq(*ba, *bb, eps)
                    && rgba_approx_eq(*ca, *cb, eps)
            }
            (
                UiFilterOp::BackdropFilter {
                    blur_radius: ba,
                    brightness: bra,
                    contrast: ca,
                    saturate: sa,
                },
                UiFilterOp::BackdropFilter {
                    blur_radius: bb,
                    brightness: brb,
                    contrast: cb,
                    saturate: sb,
                },
            ) => {
                approx_eq(*ba, *bb, eps)
                    && approx_eq(*bra, *brb, eps)
                    && approx_eq(*ca, *cb, eps)
                    && approx_eq(*sa, *sb, eps)
            }
            _ => false,
        })
}

fn text_run_matches(ra: &ResolvedUiTextRun, rb: &ResolvedUiTextRun, eps: f32) -> bool {
    ra.text == rb.text
        && ra.font_id == rb.font_id
        && ra.line_count == rb.line_count
        && ra.alignment == rb.alignment
        && ra.direction == rb.direction
        && ra.truncated_with_ellipsis == rb.truncated_with_ellipsis
        && rect_approx_eq(ra.bounds, rb.bounds, eps)
        && approx_eq(ra.font_size, rb.font_size, eps)
        && approx_eq(ra.measured_size[0], rb.measured_size[0], eps)
        && approx_eq(ra.measured_size[1], rb.measured_size[1], eps)
        && rgba_approx_eq(ra.color, rb.color, eps)
        && opt_rgba_approx_eq(ra.shadow_color, rb.shadow_color, eps)
        && rgba_approx_eq(ra.effects.outline_color, rb.effects.outline_color, eps)
        && approx_eq(ra.effects.outline_width, rb.effects.outline_width, eps)
        && approx_eq(
            ra.effects.shadow_offset[0],
            rb.effects.shadow_offset[0],
            eps,
        )
        && approx_eq(
            ra.effects.shadow_offset[1],
            rb.effects.shadow_offset[1],
            eps,
        )
        && approx_eq(ra.effects.shadow_softness, rb.effects.shadow_softness, eps)
        && rgba_approx_eq(ra.effects.underlay_color, rb.effects.underlay_color, eps)
        && approx_eq(
            ra.effects.underlay_offset[0],
            rb.effects.underlay_offset[0],
            eps,
        )
        && approx_eq(
            ra.effects.underlay_offset[1],
            rb.effects.underlay_offset[1],
            eps,
        )
        && approx_eq(ra.effects.underlay_dilate, rb.effects.underlay_dilate, eps)
        && approx_eq(
            ra.effects.underlay_softness,
            rb.effects.underlay_softness,
            eps,
        )
        && vec2_slice_approx_eq(&ra.glyph_offsets, &rb.glyph_offsets, eps)
        && f32_slice_approx_eq(&ra.glyph_alphas, &rb.glyph_alphas, eps)
        && ra.inline_icons.len() == rb.inline_icons.len()
        && ra
            .inline_icons
            .iter()
            .zip(rb.inline_icons.iter())
            .all(|(ia, ib)| {
                ia.glyph_index == ib.glyph_index
                    && ia.texture_id == ib.texture_id
                    && approx_eq(ia.size_px, ib.size_px, eps)
                    && rgba_approx_eq(ia.tint, ib.tint, eps)
            })
        && ra.links.len() == rb.links.len()
        && ra.links.iter().zip(rb.links.iter()).all(|(la, lb)| {
            la.href == lb.href
                && la.glyph_start == lb.glyph_start
                && la.glyph_end == lb.glyph_end
                && rect_approx_eq(la.rect, lb.rect, eps)
        })
}

fn shadow_layer_matches(a: UiShadowLayer, b: UiShadowLayer, eps: f32) -> bool {
    a.inset == b.inset
        && approx_eq(a.offset[0], b.offset[0], eps)
        && approx_eq(a.offset[1], b.offset[1], eps)
        && approx_eq(a.blur_radius, b.blur_radius, eps)
        && approx_eq(a.spread, b.spread, eps)
        && rgba_approx_eq(a.color, b.color, eps)
}

fn gradient_matches(a: &UiGradient, b: &UiGradient, eps: f32) -> bool {
    let kind_ok = match (a.kind, b.kind) {
        (UiGradientKind::Linear { angle_deg: x }, UiGradientKind::Linear { angle_deg: y }) => {
            approx_eq(x, y, eps)
        }
        (
            UiGradientKind::Radial {
                center: ca,
                radius: ra,
            },
            UiGradientKind::Radial {
                center: cb,
                radius: rb,
            },
        ) => approx_eq(ca[0], cb[0], eps) && approx_eq(ca[1], cb[1], eps) && approx_eq(ra, rb, eps),
        (
            UiGradientKind::Conic {
                center: ca,
                start_angle_deg: sa,
            },
            UiGradientKind::Conic {
                center: cb,
                start_angle_deg: sb,
            },
        ) => approx_eq(ca[0], cb[0], eps) && approx_eq(ca[1], cb[1], eps) && approx_eq(sa, sb, eps),
        _ => false,
    };
    kind_ok
        && a.stops.len() == b.stops.len()
        && a.stops.iter().zip(b.stops.iter()).all(|(sa, sb)| {
            approx_eq(sa.offset, sb.offset, eps) && rgba_approx_eq(sa.color, sb.color, eps)
        })
}

fn vector_canvas_matches(a: &UiVectorCanvas, b: &UiVectorCanvas, eps: f32) -> bool {
    a.svg_path == b.svg_path
        && opt_rgba_approx_eq(a.svg_fill, b.svg_fill, eps)
        && opt_rgba_approx_eq(a.svg_stroke, b.svg_stroke, eps)
        && approx_eq(a.svg_stroke_width, b.svg_stroke_width, eps)
        && approx_eq(a.tolerance_px, b.tolerance_px, eps)
        && a.shapes.len() == b.shapes.len()
        && a.shapes
            .iter()
            .zip(b.shapes.iter())
            .all(|(sa, sb)| vector_shape_matches(sa, sb, eps))
}

fn vector_shape_matches(a: &UiVectorShape, b: &UiVectorShape, eps: f32) -> bool {
    opt_rgba_approx_eq(a.fill_color, b.fill_color, eps)
        && opt_rgba_approx_eq(a.stroke_color, b.stroke_color, eps)
        && approx_eq(a.stroke_width, b.stroke_width, eps)
        && a.commands.len() == b.commands.len()
        && a.commands
            .iter()
            .zip(b.commands.iter())
            .all(|(ca, cb)| match (*ca, *cb) {
                (UiVectorPathCmd::MoveTo(x), UiVectorPathCmd::MoveTo(y))
                | (UiVectorPathCmd::LineTo(x), UiVectorPathCmd::LineTo(y)) => {
                    approx_eq(x[0], y[0], eps) && approx_eq(x[1], y[1], eps)
                }
                (
                    UiVectorPathCmd::QuadTo { ctrl: c1a, to: ea },
                    UiVectorPathCmd::QuadTo { ctrl: c1b, to: eb },
                ) => {
                    approx_eq(c1a[0], c1b[0], eps)
                        && approx_eq(c1a[1], c1b[1], eps)
                        && approx_eq(ea[0], eb[0], eps)
                        && approx_eq(ea[1], eb[1], eps)
                }
                (
                    UiVectorPathCmd::CubicTo {
                        ctrl1: c1a,
                        ctrl2: c2a,
                        to: ea,
                    },
                    UiVectorPathCmd::CubicTo {
                        ctrl1: c1b,
                        ctrl2: c2b,
                        to: eb,
                    },
                ) => {
                    approx_eq(c1a[0], c1b[0], eps)
                        && approx_eq(c1a[1], c1b[1], eps)
                        && approx_eq(c2a[0], c2b[0], eps)
                        && approx_eq(c2a[1], c2b[1], eps)
                        && approx_eq(ea[0], eb[0], eps)
                        && approx_eq(ea[1], eb[1], eps)
                }
                (UiVectorPathCmd::Close, UiVectorPathCmd::Close) => true,
                _ => false,
            })
}

fn shader_effect_matches(a: UiShaderEffect, b: UiShaderEffect, eps: f32) -> bool {
    a.kind == b.kind
        && approx_eq(a.amount, b.amount, eps)
        && approx_eq(a.speed, b.speed, eps)
        && approx_eq(a.time, b.time, eps)
        && approx_eq(a.scale, b.scale, eps)
        && rgba_approx_eq(a.color, b.color, eps)
        && rgba_approx_eq(a.params, b.params, eps)
}
