// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Widget-level headless draw emitters translating solved UI ECS components (`UiPanel`, `UiImage`,
//! `UiProgressBar`, `UiSlider`, `UiCheckbox`, `UiButton`, `UiText`, `UiTextInput`) into
//! [`ResolvedUiDrawItem`] commands.

use super::builder::UiDrawStreamContext;
use super::effects_emit::{
    collect_inline_icons, collect_text_links_and_emit_underlines, modulate_alpha,
};
use super::types::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
    ResolvedUiTextRun, ResolvedUiTriangle, canonicalize_f32, canonicalize_rect,
};
use crate::animation::UiPerGlyphSample;
use ae_ecs::World;
use ae_plugin_api::{
    EntityGuid, UiButton, UiCheckbox, UiImage, UiLayoutDirection, UiPanel, UiProgressBar, UiRect,
    UiSliceMode, UiSlider, UiText, UiTextAlignment, UiTextEffects, UiTextInput,
};
use ae_ui_core::contract::UiResolvedWidgetStyle;
use ae_ui_core::geometry::{
    UiQuadGeometry, UiRadialFillDirection, UiRadialOrigin, UiTriangleGeometry,
    generate_nine_slice_quads, generate_preserve_aspect_quad, generate_radial_360_triangles,
    generate_tiled_quads,
};
use ae_ui_core::layout_solver::SolvedNodeLayout;
use ae_ui_core::rich_text::{UiTextOptions, UiTextOverflowMode, measure_and_fit_rich_text};

/// Default logical texture extent `[width, height]` assumed for headless `UiImage` slicing when
/// no concrete asset pixel metadata is injected into [`UiDrawStreamContext`].
pub const DEFAULT_IMAGE_EXTENT_PX: [f32; 2] = [64.0, 64.0];

/// Default 9-slice corner border thickness `[left, top, right, bottom]` used for headless
/// [`UiSliceMode::NineSlice`] emission when no texture border metadata is supplied.
pub const DEFAULT_NINE_SLICE_BORDERS_PX: [f32; 4] = [8.0, 8.0, 8.0, 8.0];

pub(crate) struct NodeEmitTarget<'a> {
    pub world: &'a World,
    pub node: &'a SolvedNodeLayout,
    pub z_index: i32,
    pub guid: Option<EntityGuid>,
    pub alpha: f32,
    pub style: Option<&'a UiResolvedWidgetStyle>,
    pub ctx: &'a UiDrawStreamContext<'a>,
}

#[derive(Debug, Default)]
pub(crate) struct EmitScratch {
    pub quads: Vec<UiQuadGeometry>,
    pub triangles: Vec<UiTriangleGeometry>,
    pub glyphs: Vec<UiPerGlyphSample>,
}

fn push_quad(stream: &mut ResolvedUiDrawStream, target: &NodeEmitTarget<'_>, quad: ResolvedUiQuad) {
    stream.quad_count = stream.quad_count.saturating_add(1);
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: target.node.entity.to_bits().get(),
        guid: target.guid,
        z_index: target.z_index,
        quad,
    });
}

fn push_text_run(
    stream: &mut ResolvedUiDrawStream,
    target: &NodeEmitTarget<'_>,
    run: ResolvedUiTextRun,
) {
    let glyph_count = u32::try_from(run.text.chars().count()).unwrap_or(u32::MAX);
    stream.text_run_count = stream.text_run_count.saturating_add(1);
    stream.glyph_count = stream.glyph_count.saturating_add(glyph_count);
    stream.items.push(ResolvedUiDrawItem::TextRun {
        node_bits: target.node.entity.to_bits().get(),
        guid: target.guid,
        z_index: target.z_index,
        run,
    });
}

pub(crate) fn emit_panel(target: &NodeEmitTarget<'_>, stream: &mut ResolvedUiDrawStream) {
    let Ok(panel) = target.world.get_copied::<UiPanel>(target.node.entity) else {
        return;
    };
    let bg = modulate_alpha(
        target
            .style
            .and_then(|s| s.background_color)
            .unwrap_or(panel.background_color),
        target.alpha,
    );
    let border = modulate_alpha(
        target
            .style
            .and_then(|s| s.border_color)
            .unwrap_or(panel.border_color),
        target.alpha,
    );
    let border_width = canonicalize_f32(
        target
            .style
            .and_then(|s| s.border_width)
            .unwrap_or(panel.border_width),
    )
    .max(0.0);
    let corner_radius = canonicalize_f32(
        target
            .style
            .and_then(|s| s.corner_radius)
            .unwrap_or(panel.corner_radius),
    )
    .max(0.0);

    push_quad(
        stream,
        target,
        ResolvedUiQuad {
            rect: canonicalize_rect(target.node.rect),
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color: bg,
            border_color: border,
            border_width,
            corner_radius,
            texture_id: None,
        },
    );
}

pub(crate) fn emit_image(
    target: &NodeEmitTarget<'_>,
    stream: &mut ResolvedUiDrawStream,
    quad_scratch: &mut Vec<UiQuadGeometry>,
    tri_scratch: &mut Vec<UiTriangleGeometry>,
) {
    let Ok(image) = target.world.get_copied::<UiImage>(target.node.entity) else {
        return;
    };
    let bounds = canonicalize_rect(target.node.rect);
    let uv_rect = canonicalize_rect(UiRect::new(
        image.uv_rect[0],
        image.uv_rect[1],
        image.uv_rect[2],
        image.uv_rect[3],
    ));
    let color = modulate_alpha(image.tint, target.alpha);
    let tex_size = image
        .sprite_id
        .and_then(|id| {
            target
                .ctx
                .image_extents
                .and_then(|map| map.get(&id).copied())
        })
        .unwrap_or(DEFAULT_IMAGE_EXTENT_PX);

    match image.slice_mode {
        UiSliceMode::Stretch => {
            push_quad(
                stream,
                target,
                ResolvedUiQuad {
                    rect: bounds,
                    uv: uv_rect,
                    color,
                    border_color: [0.0; 4],
                    border_width: 0.0,
                    corner_radius: 0.0,
                    texture_id: image.sprite_id,
                },
            );
        }
        UiSliceMode::Fit => {
            if let Some(geom) = generate_preserve_aspect_quad(bounds, tex_size, uv_rect, color) {
                push_quad(
                    stream,
                    target,
                    ResolvedUiQuad::from_geometry(geom, image.sprite_id),
                );
            }
        }
        UiSliceMode::NineSlice => {
            let borders = if image.slice_border.iter().any(|&b| b.is_finite() && b > 0.0) {
                image.slice_border
            } else {
                DEFAULT_NINE_SLICE_BORDERS_PX
            };
            generate_nine_slice_quads(bounds, tex_size, borders, uv_rect, color, quad_scratch);
            for geom in quad_scratch.drain(..) {
                push_quad(
                    stream,
                    target,
                    ResolvedUiQuad::from_geometry(geom, image.sprite_id),
                );
            }
        }
        UiSliceMode::Tile => {
            generate_tiled_quads(bounds, tex_size, uv_rect, color, quad_scratch);
            for geom in quad_scratch.drain(..) {
                push_quad(
                    stream,
                    target,
                    ResolvedUiQuad::from_geometry(geom, image.sprite_id),
                );
            }
        }
        UiSliceMode::Radial360 => {
            let fill = if image.slice_border[0].is_finite() && image.slice_border[0] > 0.0 {
                image.slice_border[0].clamp(0.0, 1.0)
            } else {
                1.0
            };
            let origin = match image.slice_border[1].round() as i32 {
                1 => UiRadialOrigin::Right,
                2 => UiRadialOrigin::Bottom,
                3 => UiRadialOrigin::Left,
                _ => UiRadialOrigin::Top,
            };
            let dir = if image.slice_border[2] > 0.5 {
                UiRadialFillDirection::CounterClockwise
            } else {
                UiRadialFillDirection::Clockwise
            };
            generate_radial_360_triangles(bounds, fill, origin, dir, uv_rect, color, tri_scratch);
            for tri in tri_scratch.drain(..) {
                stream.triangle_count = stream.triangle_count.saturating_add(1);
                stream.items.push(ResolvedUiDrawItem::Triangle {
                    node_bits: target.node.entity.to_bits().get(),
                    guid: target.guid,
                    z_index: target.z_index,
                    triangle: ResolvedUiTriangle {
                        positions: tri.positions,
                        uvs: tri.uvs,
                        color: tri.color,
                        texture_id: image.sprite_id,
                    },
                });
            }
        }
    }
}

pub(crate) fn emit_progress_bar(target: &NodeEmitTarget<'_>, stream: &mut ResolvedUiDrawStream) {
    let Ok(bar) = target.world.get_copied::<UiProgressBar>(target.node.entity) else {
        return;
    };
    let rect = canonicalize_rect(target.node.rect);
    let corner_radius = canonicalize_f32(bar.corner_radius).max(0.0);

    push_quad(
        stream,
        target,
        ResolvedUiQuad {
            rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color: modulate_alpha(bar.background_color, target.alpha),
            border_color: modulate_alpha(bar.border_color, target.alpha),
            border_width: 1.0,
            corner_radius,
            texture_id: None,
        },
    );

    let fraction = canonicalize_f32(bar.fraction()).clamp(0.0, 1.0);
    if fraction > 0.0 {
        let fill_w = rect.width() * fraction;
        let fill_rect = if target.node.resolved_direction == UiLayoutDirection::Rtl {
            UiRect::new(rect.max_x - fill_w, rect.min_y, rect.max_x, rect.max_y)
        } else {
            UiRect::new(rect.min_x, rect.min_y, rect.min_x + fill_w, rect.max_y)
        };
        push_quad(
            stream,
            target,
            ResolvedUiQuad {
                rect: canonicalize_rect(fill_rect),
                uv: UiRect::new(0.0, 0.0, fraction, 1.0),
                color: modulate_alpha(bar.fill_color, target.alpha),
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius,
                texture_id: None,
            },
        );
    }
}

fn is_control_disabled(target: &NodeEmitTarget<'_>, widget_enabled: bool) -> bool {
    !widget_enabled
        || target
            .ctx
            .interaction_states
            .and_then(|map| map.get(&target.node.entity))
            .is_some_and(|s| s.disabled)
        || target.style.and_then(|s| s.disabled).unwrap_or(false)
}

pub(crate) fn emit_slider(target: &NodeEmitTarget<'_>, stream: &mut ResolvedUiDrawStream) {
    let Ok(slider) = target.world.get_copied::<UiSlider>(target.node.entity) else {
        return;
    };
    let eff_alpha = if is_control_disabled(target, slider.is_enabled) {
        target.alpha * 0.45
    } else {
        target.alpha
    };
    let rect = canonicalize_rect(target.node.rect);
    let span = slider.max - slider.min;
    let frac = if span.is_finite() && span.abs() > 1e-5 {
        ((slider.value - slider.min) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    push_quad(
        stream,
        target,
        ResolvedUiQuad {
            rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color: modulate_alpha(slider.track_color, eff_alpha),
            border_color: [0.0; 4],
            border_width: 0.0,
            corner_radius: 4.0,
            texture_id: None,
        },
    );

    let thumb_w = rect.height().min(rect.width()).max(6.0);
    let travel = (rect.width() - thumb_w).max(0.0);
    let directed = if target.node.resolved_direction == UiLayoutDirection::Rtl {
        1.0 - frac
    } else {
        frac
    };
    let thumb_x = rect.min_x + travel * directed;
    let thumb_rect = canonicalize_rect(UiRect::new(
        thumb_x,
        rect.min_y,
        thumb_x + thumb_w,
        rect.max_y,
    ));
    push_quad(
        stream,
        target,
        ResolvedUiQuad {
            rect: thumb_rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color: modulate_alpha(slider.thumb_color, eff_alpha),
            border_color: [0.0; 4],
            border_width: 0.0,
            corner_radius: thumb_w * 0.5,
            texture_id: None,
        },
    );
}

pub(crate) fn emit_checkbox(target: &NodeEmitTarget<'_>, stream: &mut ResolvedUiDrawStream) {
    let Ok((box_color, is_checked, check_color, is_enabled)) = target
        .world
        .inspect::<UiCheckbox, _>(target.node.entity, |c| {
            (c.box_color, c.is_checked, c.check_color, c.is_enabled)
        })
    else {
        return;
    };
    let eff_alpha = if is_control_disabled(target, is_enabled) {
        target.alpha * 0.45
    } else {
        target.alpha
    };
    let rect = canonicalize_rect(target.node.rect);
    let box_side = rect.height().min(rect.width());
    let box_rect = canonicalize_rect(UiRect::new(
        rect.min_x,
        rect.min_y,
        rect.min_x + box_side,
        rect.min_y + box_side,
    ));
    push_quad(
        stream,
        target,
        ResolvedUiQuad {
            rect: box_rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color: modulate_alpha(box_color, eff_alpha),
            border_color: [0.0; 4],
            border_width: 0.0,
            corner_radius: 3.0,
            texture_id: None,
        },
    );
    if is_checked && box_side > 4.0 {
        let inset = box_side * 0.25;
        let inner = canonicalize_rect(UiRect::new(
            box_rect.min_x + inset,
            box_rect.min_y + inset,
            box_rect.max_x - inset,
            box_rect.max_y - inset,
        ));
        push_quad(
            stream,
            target,
            ResolvedUiQuad {
                rect: inner,
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color: modulate_alpha(check_color, eff_alpha),
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 2.0,
                texture_id: None,
            },
        );
    }
}

pub(crate) fn emit_button(target: &NodeEmitTarget<'_>, stream: &mut ResolvedUiDrawStream) {
    let Ok((raw_color, label)) =
        target
            .world
            .inspect::<UiButton, _>(target.node.entity, |button| {
                let state = target
                    .ctx
                    .interaction_states
                    .and_then(|map| map.get(&target.node.entity).copied())
                    .unwrap_or_default();
                let raw_color = if is_control_disabled(target, button.is_enabled) {
                    button.disabled_color
                } else if state.pressed {
                    button.pressed_color
                } else if state.hovered {
                    button.hover_color
                } else {
                    target
                        .style
                        .and_then(|s| s.background_color)
                        .unwrap_or(button.normal_color)
                };
                let fitted = (!button.text.is_empty()).then(|| {
                    let font_size = target.style.and_then(|s| s.font_size).unwrap_or(14.0);
                    let bounds = canonicalize_rect(target.node.rect);
                    measure_and_fit_rich_text(
                        &button.text,
                        font_size,
                        target.node.resolved_direction,
                        Some(bounds.width()),
                        Some(bounds.height()),
                        &UiTextOptions::default(),
                        target.ctx.text_measurer,
                    )
                });
                (raw_color, fitted)
            })
    else {
        return;
    };

    let corner_radius =
        canonicalize_f32(target.style.and_then(|s| s.corner_radius).unwrap_or(4.0)).max(0.0);
    let border_width =
        canonicalize_f32(target.style.and_then(|s| s.border_width).unwrap_or(0.0)).max(0.0);
    let border_color = modulate_alpha(
        target
            .style
            .and_then(|s| s.border_color)
            .unwrap_or([0.0; 4]),
        target.alpha,
    );
    let bounds = canonicalize_rect(target.node.rect);

    push_quad(
        stream,
        target,
        ResolvedUiQuad {
            rect: bounds,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color: modulate_alpha(raw_color, target.alpha),
            border_color,
            border_width,
            corner_radius,
            texture_id: None,
        },
    );

    if let Some(fitted) = label {
        let fg = modulate_alpha(
            target
                .style
                .and_then(|s| s.foreground_color)
                .unwrap_or([1.0, 1.0, 1.0, 1.0]),
            target.alpha,
        );
        let inline_icons = collect_inline_icons(
            &fitted,
            fg,
            target.alpha,
            target.ctx.icon_textures,
            target.ctx.action_icon_textures,
        );
        let links = collect_text_links_and_emit_underlines(
            &fitted,
            bounds,
            fg,
            (
                target.node.entity.to_bits().get(),
                target.guid,
                target.z_index,
            ),
            stream,
        );
        push_text_run(
            stream,
            target,
            ResolvedUiTextRun {
                bounds,
                text: fitted.display_text,
                font_size: canonicalize_f32(fitted.resolved_font_size),
                font_id: target.style.and_then(|s| s.font_id),
                measured_size: [
                    canonicalize_f32(fitted.measured.width),
                    canonicalize_f32(fitted.measured.height),
                ],
                line_count: fitted.measured.line_count,
                color: fg,
                shadow_color: None,
                alignment: UiTextAlignment::Center,
                direction: target.node.resolved_direction,
                truncated_with_ellipsis: fitted.truncated_with_ellipsis,
                glyph_offsets: Vec::new(),
                glyph_alphas: Vec::new(),
                inline_icons,
                effects: UiTextEffects::default(),
                links,
            },
        );
    }
}

pub(crate) fn emit_text_or_input(
    target: &NodeEmitTarget<'_>,
    stream: &mut ResolvedUiDrawStream,
    glyph_scratch: &mut Vec<UiPerGlyphSample>,
) {
    let options = target
        .world
        .get_copied::<UiTextOptions>(target.node.entity)
        .unwrap_or_default();
    let bounds = canonicalize_rect(target.node.rect);
    let mut is_ime_preedit_active = false;
    let fitted_spec = target
        .world
        .inspect::<UiText, _>(target.node.entity, |txt| {
            let font_size = target
                .style
                .and_then(|s| s.font_size)
                .unwrap_or(txt.font_size);
            let mut text_opts = options;
            if txt.pseudo_localization || target.ctx.pseudo_localization {
                text_opts.pseudo_localization = true;
            }
            let fitted = measure_and_fit_rich_text(
                &txt.text,
                font_size,
                target.node.resolved_direction,
                Some(bounds.width()),
                Some(bounds.height()),
                &text_opts,
                target.ctx.text_measurer,
            );
            (
                fitted,
                txt.color,
                txt.alignment,
                txt.shadow_color,
                txt.effects,
            )
        })
        .ok()
        .or_else(|| {
            target
                .world
                .inspect::<UiTextInput, _>(target.node.entity, |input| {
                    let bg = modulate_alpha(
                        target
                            .style
                            .and_then(|s| s.background_color)
                            .unwrap_or(input.background_color),
                        target.alpha,
                    );
                    let border = modulate_alpha(
                        target
                            .style
                            .and_then(|s| s.border_color)
                            .unwrap_or(input.border_color),
                        target.alpha,
                    );
                    let border_w = target
                        .style
                        .and_then(|s| s.border_width)
                        .unwrap_or(if border[3] > 0.001 { 1.0 } else { 0.0 });
                    if bg[3] > 0.001 || (border[3] > 0.001 && border_w > 0.0) {
                        stream.items.push(ResolvedUiDrawItem::Quad {
                            node_bits: target.node.entity.to_bits().get(),
                            guid: target.guid,
                            z_index: target.z_index,
                            quad: ResolvedUiQuad {
                                rect: bounds,
                                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                                color: bg,
                                border_color: border,
                                border_width: canonicalize_f32(border_w).max(0.0),
                                corner_radius: target
                                    .style
                                    .and_then(|s| s.corner_radius)
                                    .unwrap_or(3.0)
                                    .max(0.0),
                                texture_id: None,
                            },
                        });
                    }

                    let preedit = target.ctx.ime_preedit.and_then(|(ent, s)| {
                        (ent == target.node.entity && !s.is_empty()).then_some(s)
                    });
                    let mut composed = String::new();
                    let (raw_text, color) = if input.text.is_empty() && preedit.is_none() {
                        (input.placeholder.as_str(), [0.65, 0.68, 0.74, 0.75])
                    } else {
                        if input.is_password {
                            let mask = input.password_mask_char;
                            composed.extend(input.text.chars().map(|_| mask));
                        } else {
                            composed.push_str(&input.text);
                        }
                        if let Some(p) = preedit {
                            if input.is_password {
                                let mask = input.password_mask_char;
                                composed.extend(p.chars().map(|_| mask));
                            } else {
                                composed.push_str(p);
                            }
                            is_ime_preedit_active = true;
                        }
                        (composed.as_str(), input.text_color)
                    };
                    let font_size = target
                        .style
                        .and_then(|s| s.font_size)
                        .unwrap_or(input.font_size.max(1.0));
                    let fitted = measure_and_fit_rich_text(
                        raw_text,
                        font_size,
                        target.node.resolved_direction,
                        Some(bounds.width()),
                        Some(bounds.height()),
                        &options,
                        target.ctx.text_measurer,
                    );
                    (
                        fitted,
                        color,
                        UiTextAlignment::Left,
                        None,
                        UiTextEffects::default(),
                    )
                })
                .ok()
        });

    let Some((fitted, base_color, alignment, shadow_color, mut effects)) = fitted_spec else {
        return;
    };
    effects.outline_color = modulate_alpha(effects.outline_color, target.alpha);
    effects.underlay_color = modulate_alpha(effects.underlay_color, target.alpha);
    effects.outline_width = canonicalize_f32(effects.outline_width).max(0.0);
    effects.shadow_offset = [
        canonicalize_f32(effects.shadow_offset[0]),
        canonicalize_f32(effects.shadow_offset[1]),
    ];
    effects.shadow_softness = canonicalize_f32(effects.shadow_softness).max(0.0);
    effects.underlay_offset = [
        canonicalize_f32(effects.underlay_offset[0]),
        canonicalize_f32(effects.underlay_offset[1]),
    ];
    effects.underlay_dilate = canonicalize_f32(effects.underlay_dilate).clamp(0.0, 0.45);
    effects.underlay_softness = canonicalize_f32(effects.underlay_softness).max(0.0);

    let node_bits = target.node.entity.to_bits().get();
    let clip_active = options.overflow == UiTextOverflowMode::Clip;
    if clip_active {
        stream.items.push(ResolvedUiDrawItem::PushClip {
            node_bits,
            clip: ResolvedUiClipRect::rect_only(bounds),
        });
    }

    let (glyph_offsets, glyph_alphas) = if let Some((animator, elapsed)) = target
        .ctx
        .text_animators
        .and_then(|map| map.get(&target.node.entity).copied())
    {
        let count = fitted.display_text.chars().count();
        animator.evaluate(elapsed, count, target.ctx.reduce_motion, glyph_scratch);
        let offsets = glyph_scratch
            .iter()
            .map(|s| [canonicalize_f32(s.offset[0]), canonicalize_f32(s.offset[1])])
            .collect();
        let alphas = glyph_scratch
            .iter()
            .map(|s| {
                if s.visible {
                    canonicalize_f32(s.alpha_mul).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            })
            .collect();
        (offsets, alphas)
    } else {
        (Vec::new(), Vec::new())
    };

    let fg = modulate_alpha(
        target
            .style
            .and_then(|s| s.foreground_color)
            .unwrap_or(base_color),
        target.alpha,
    );
    let inline_icons = collect_inline_icons(
        &fitted,
        fg,
        target.alpha,
        target.ctx.icon_textures,
        target.ctx.action_icon_textures,
    );
    let links = collect_text_links_and_emit_underlines(
        &fitted,
        bounds,
        fg,
        (node_bits, target.guid, target.z_index),
        stream,
    );
    let measured_w = canonicalize_f32(fitted.measured.width);
    let resolved_fs = canonicalize_f32(fitted.resolved_font_size);
    push_text_run(
        stream,
        target,
        ResolvedUiTextRun {
            bounds,
            text: fitted.display_text,
            font_size: resolved_fs,
            font_id: target.style.and_then(|s| s.font_id),
            measured_size: [measured_w, canonicalize_f32(fitted.measured.height)],
            line_count: fitted.measured.line_count,
            color: fg,
            shadow_color: shadow_color.map(|c| modulate_alpha(c, target.alpha)),
            alignment,
            direction: target.node.resolved_direction,
            truncated_with_ellipsis: fitted.truncated_with_ellipsis,
            glyph_offsets,
            glyph_alphas,
            inline_icons,
            effects,
            links,
        },
    );

    if is_ime_preedit_active {
        let underline_y = (bounds.min_y + resolved_fs + 2.0).min(bounds.max_y - 1.0);
        let underline_x1 = (bounds.min_x + measured_w).min(bounds.max_x);
        if underline_x1 > bounds.min_x {
            stream.items.push(ResolvedUiDrawItem::Quad {
                node_bits,
                guid: target.guid,
                z_index: target.z_index.saturating_add(1),
                quad: ResolvedUiQuad {
                    rect: UiRect::new(bounds.min_x, underline_y, underline_x1, underline_y + 1.5),
                    uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                    color: fg,
                    border_color: [0.0; 4],
                    border_width: 0.0,
                    corner_radius: 0.0,
                    texture_id: None,
                },
            });
        }
    }

    if clip_active {
        stream.items.push(ResolvedUiDrawItem::PopClip);
    }
}
