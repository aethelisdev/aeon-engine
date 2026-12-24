// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Text-run shaping and inline-icon emission helpers delegated by [`crate::unified_renderer::pass_splitter`].

use ae_plugin_api::UiRect;
use ae_ui_reactive::ResolvedUiTextRun;
use glam::Affine2;

use crate::unified_renderer::glyph_cache::{TextRunShapeSpec, UiInlineIconPlacement};
use crate::unified_renderer::layer_plan_ops::current_layer_xform_alpha;
use crate::unified_renderer::mask_layer_planner::{
    active_scissor_or_culled, active_stencil_draw_op, ensure_active_color_uniform,
};
use crate::unified_renderer::mask_stack::matrix_has_rotation_or_skew;
use crate::unified_renderer::pass_splitter::{
    RectEmitSpec, RectSdfMode, RectTarget, StreamBuildContext, push_textured_rect_verts,
};

/// Shapes one [`ResolvedUiTextRun`] and appends its glyph and inline-icon quads to the active slice.
pub(crate) fn emit_text_run_item(run: &ResolvedUiTextRun, ctx: &mut StreamBuildContext<'_, '_>) {
    let Ok(scissor) = active_scissor_or_culled(ctx) else {
        return;
    };
    let (xform, layer_alpha) = current_layer_xform_alpha(ctx);
    ctx.out_plan.report.text_run_count += 1;
    let Some(cache) = ctx.glyph_cache.as_deref_mut() else {
        return;
    };
    ctx.scratch.glyphs.clear();
    ctx.scratch.icons.clear();
    let scaled_run;
    let effective_run = if (ctx.accessibility.text_scale - 1.0).abs() > 1e-4 {
        let mut copy = run.clone();
        copy.font_size = ctx.accessibility.effective_font_size(run.font_size);
        scaled_run = copy;
        &scaled_run
    } else {
        run
    };
    cache.shape_text_run(
        effective_run,
        TextRunShapeSpec {
            alpha: layer_alpha,
            raster_scale: ctx.out_plan.scale_factor,
            is_rotated_or_skewed: matrix_has_rotation_or_skew(xform.matrix2),
            is_world_space: ctx.depth_test || !ctx.use_scissor,
            enable_shadows: ctx.quality_profile.text_shadows_enabled,
        },
        &mut ctx.scratch.glyphs,
        &mut ctx.scratch.icons,
    );
    let uniform_index = ensure_active_color_uniform(ctx);
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    for glyph in &ctx.scratch.glyphs {
        let glyph_xform = if glyph.rotation_rad.abs() > 1e-4 {
            let cx = glyph.bounds[0] + glyph.bounds[2] * 0.5;
            let cy = glyph.bounds[1] + glyph.bounds[3] * 0.5;
            let center = glam::Vec2::new(cx, cy);
            xform
                * Affine2::from_translation(center)
                * Affine2::from_angle(glyph.rotation_rad)
                * Affine2::from_translation(-center)
        } else {
            xform
        };
        push_textured_rect_verts(
            RectEmitSpec {
                rect: UiRect::new(
                    glyph.bounds[0],
                    glyph.bounds[1],
                    glyph.bounds[0] + glyph.bounds[2],
                    glyph.bounds[1] + glyph.bounds[3],
                ),
                uv: glyph.uv_rect,
                color: glyph.color,
                border_color: glyph.outline_color,
                mode: RectSdfMode::Glyph {
                    mode_flag: glyph.mode_flag,
                    sdf_params: glyph.sdf_params,
                },
                screen_space_uv_extent: None,
                screen_space_uv_origin: [0.0, 0.0],
            },
            glyph_xform,
            RectTarget {
                canvas_index: ctx.canvas_index,
                texture_index: glyph.texture_slot,
                uniform_index,
                stencil_op,
                sdf_active,
                backdrop_capture_id: None,
                scissor,
                slice_start: ctx.active_slice_start,
            },
            ctx.out_plan,
        );
        ctx.out_plan.report.glyph_count += 1;
    }
    let icons = std::mem::take(&mut ctx.scratch.icons);
    for icon in &icons {
        push_inline_icon_quad(icon, uniform_index, xform, scissor, ctx);
    }
    ctx.scratch.icons = icons;
}

/// Emits one resolved inline Rich Text icon quad into the active pass slice.
pub(crate) fn push_inline_icon_quad(
    icon: &UiInlineIconPlacement,
    uniform_index: u32,
    xform: Affine2,
    scissor: Option<[u32; 4]>,
    ctx: &mut StreamBuildContext<'_, '_>,
) {
    let stencil_op = active_stencil_draw_op(ctx);
    let sdf_active = !ctx.scratch.sdf_masks.is_empty();
    let tex_slot = ctx.textures.resolve_index(Some(icon.texture_id));
    push_textured_rect_verts(
        RectEmitSpec {
            rect: UiRect::new(
                icon.bounds[0],
                icon.bounds[1],
                icon.bounds[0] + icon.bounds[2],
                icon.bounds[1] + icon.bounds[3],
            ),
            uv: [0.0, 0.0, 1.0, 1.0],
            color: icon.tint,
            border_color: [0.0; 4],
            mode: RectSdfMode::Flat,
            screen_space_uv_extent: None,
            screen_space_uv_origin: [0.0, 0.0],
        },
        xform,
        RectTarget {
            canvas_index: ctx.canvas_index,
            texture_index: tex_slot,
            uniform_index,
            stencil_op,
            sdf_active,
            backdrop_capture_id: None,
            scissor,
            slice_start: ctx.active_slice_start,
        },
        ctx.out_plan,
    );
    ctx.out_plan.report.inline_icon_count += 1;
}

pub(crate) fn fallback_families_hash(families: &[String]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for name in families {
        for b in name.as_bytes() {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub(crate) fn inline_widgets_hash(spans: &[ae_ui_core::InlineWidgetSpan]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for span in spans {
        for b in span.widget_id.as_bytes() {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        for b in span.char_index.to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        for b in span.width.to_bits().to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        for b in span.height.to_bits().to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        for b in span.baseline_offset.to_bits().to_le_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

pub(crate) fn opentype_features_hash(features: &ae_ui_core::UiOpenTypeFeatureSet) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for (tag, val) in features.entries() {
        for b in tag.0 {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= u64::from(val);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
