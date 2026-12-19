// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless draw-stream emitters for `U4.2b` gradients, box/inner shadows & glows, 2D Bezier/SVG
//! vector canvases, and parametric UI shader effect scopes.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, UiBoxShadow, UiGradient, UiGradientStop, UiPanel, UiRect, UiShaderEffect,
    UiShadowLayer, UiVectorCanvas,
};

use super::types::{ResolvedUiDrawItem, ResolvedUiDrawStream, canonicalize_f32, canonicalize_rect};

/// Parameters forwarded to [`emit_box_shadows`].
pub(super) struct BoxShadowEmitSpec {
    pub entity: Entity,
    pub guid: Option<EntityGuid>,
    pub z_index: i32,
    pub rect: UiRect,
    pub alpha: f32,
    pub inset_pass: bool,
}

/// Emits outer (`inset == false`) or inner (`inset == true`) shadow layers attached to `entity`.
pub(super) fn emit_box_shadows(
    world: &World,
    spec: BoxShadowEmitSpec,
    stream: &mut ResolvedUiDrawStream,
) {
    let corner_radius = world
        .get_copied::<UiPanel>(spec.entity)
        .map_or(0.0, |p| canonicalize_f32(p.corner_radius).max(0.0));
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

/// Upgrades a newly emitted panel [`ResolvedUiDrawItem::Quad`] to [`ResolvedUiDrawItem::GradientQuad`].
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
        let replacement = ResolvedUiDrawItem::GradientQuad {
            node_bits: *node_bits,
            guid: *guid,
            z_index: *z_index,
            rect: quad.rect,
            corner_radius: quad.corner_radius,
            border_width: quad.border_width,
            border_color: quad.border_color,
            gradient: gradient.clone(),
        };
        *item = replacement;
    }
}

/// Upgrades a newly emitted [`ResolvedUiDrawItem::TextRun`] to [`ResolvedUiDrawItem::GradientTextRun`].
pub(super) fn promote_text_runs_to_gradient(
    start_len: usize,
    gradient: &UiGradient,
    stream: &mut ResolvedUiDrawStream,
) {
    for item in &mut stream.items[start_len..] {
        if !matches!(item, ResolvedUiDrawItem::TextRun { .. }) {
            continue;
        }
        let prev = std::mem::replace(item, ResolvedUiDrawItem::PopLayer);
        if let ResolvedUiDrawItem::TextRun {
            node_bits,
            guid,
            z_index,
            run,
        } = prev
        {
            *item = ResolvedUiDrawItem::GradientTextRun {
                node_bits,
                guid,
                z_index,
                run,
                gradient: gradient.clone(),
            };
        }
    }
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
    let Some(mut vector) = world.get_cloned::<UiVectorCanvas>(entity).ok() else {
        return;
    };
    for shape in &mut vector.shapes {
        if let Some(fill) = &mut shape.fill_color {
            fill[3] = canonicalize_f32(fill[3] * alpha).clamp(0.0, 1.0);
        }
        if let Some(stroke) = &mut shape.stroke_color {
            stroke[3] = canonicalize_f32(stroke[3] * alpha).clamp(0.0, 1.0);
        }
        shape.stroke_width = canonicalize_f32(shape.stroke_width).max(0.0);
    }
    if let Some(fill) = &mut vector.svg_fill {
        fill[3] = canonicalize_f32(fill[3] * alpha).clamp(0.0, 1.0);
    }
    if let Some(stroke) = &mut vector.svg_stroke {
        stroke[3] = canonicalize_f32(stroke[3] * alpha).clamp(0.0, 1.0);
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
