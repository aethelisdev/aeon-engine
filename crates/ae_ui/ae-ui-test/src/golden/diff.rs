// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Epsilon-aware structural comparators for [`LayoutTreeNodeSnapshot`] and [`ResolvedUiDrawItem`].

use ae_plugin_api::{UiFilterOp, UiMaskShape, UiRect, UiRenderTransform};
use ae_ui_reactive::draw_stream::ResolvedUiDrawItem;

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
            },
            ResolvedUiDrawItem::PushLayer {
                node_bits: nb,
                guid: gb,
                alpha: ab,
                isolated: ib,
                bounds: bb,
                transform: tb,
                filters: fb,
            },
        ) => {
            na == nb
                && ga == gb
                && ia == ib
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
        ) => {
            na == nb
                && ga == gb
                && za == zb
                && ra.text == rb.text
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
        }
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
