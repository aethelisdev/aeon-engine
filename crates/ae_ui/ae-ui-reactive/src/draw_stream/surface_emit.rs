// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless draw-stream emitters for `U4.2c` external render-target surfaces, retained cache
//! scopes, and quality-budgeted deterministic UI particle pools.

use std::collections::BTreeMap;

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, UiParticleEmitter, UiRect, UiRenderTargetSurface, UiRetainedLayer, UiSurfaceFitMode,
};
use ae_ui_core::particles::UiParticlePool;

use super::types::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad, canonicalize_f32, canonicalize_rect,
    canonicalize_rgba,
};

/// Resolves an enabled [`UiRetainedLayer`] attached to `entity`.
#[must_use]
pub(super) fn fetch_retained_layer(world: &World, entity: Entity) -> Option<UiRetainedLayer> {
    world
        .get_copied::<UiRetainedLayer>(entity)
        .ok()
        .filter(|layer| layer.enabled)
}

/// Computes fitted destination bounds and UV coordinates for a [`UiRenderTargetSurface`].
#[must_use]
pub(super) fn compute_surface_fit(
    surface: &UiRenderTargetSurface,
    bounds: UiRect,
) -> (UiRect, UiRect) {
    let s = surface.sanitized();
    let dst_w = bounds.width().max(0.0);
    let dst_h = bounds.height().max(0.0);
    let uv_w = s.uv_rect.width().max(1e-5);
    let uv_h = s.uv_rect.height().max(1e-5);
    let src_w = (s.source_extent[0] as f32) * uv_w;
    let src_h = (s.source_extent[1] as f32) * uv_h;

    let mut out_rect = bounds;
    let mut out_uv = s.uv_rect;

    if dst_w > 0.0 && dst_h > 0.0 && src_w > 0.0 && src_h > 0.0 {
        let dst_aspect = dst_w / dst_h;
        let src_aspect = src_w / src_h;
        match s.fit_mode {
            UiSurfaceFitMode::Stretch => {}
            UiSurfaceFitMode::Contain => {
                if src_aspect > dst_aspect {
                    let fitted_h = dst_w / src_aspect;
                    let pad = (dst_h - fitted_h) * 0.5;
                    out_rect = UiRect::new(
                        bounds.min_x,
                        bounds.min_y + pad,
                        bounds.max_x,
                        bounds.max_y - pad,
                    );
                } else {
                    let fitted_w = dst_h * src_aspect;
                    let pad = (dst_w - fitted_w) * 0.5;
                    out_rect = UiRect::new(
                        bounds.min_x + pad,
                        bounds.min_y,
                        bounds.max_x - pad,
                        bounds.max_y,
                    );
                }
            }
            UiSurfaceFitMode::Cover => {
                if src_aspect > dst_aspect {
                    let keep = dst_aspect / src_aspect;
                    let crop = uv_w * (1.0 - keep) * 0.5;
                    out_uv.min_x += crop;
                    out_uv.max_x -= crop;
                } else {
                    let keep = src_aspect / dst_aspect;
                    let crop = uv_h * (1.0 - keep) * 0.5;
                    out_uv.min_y += crop;
                    out_uv.max_y -= crop;
                }
            }
        }
    }

    if s.flip_y {
        std::mem::swap(&mut out_uv.min_y, &mut out_uv.max_y);
    }
    (canonicalize_rect(out_rect), canonicalize_rect(out_uv))
}

/// Emits a [`ResolvedUiDrawItem::RenderTargetSurface`] command when `entity` carries one.
pub(super) fn emit_render_target_surface(
    world: &World,
    entity: Entity,
    guid: Option<EntityGuid>,
    z_index: i32,
    bounds: UiRect,
    alpha: f32,
    stream: &mut ResolvedUiDrawStream,
) {
    let Ok(raw) = world.get_copied::<UiRenderTargetSurface>(entity) else {
        return;
    };
    let surface = raw.sanitized();
    let (rect, uv) = compute_surface_fit(&surface, bounds);
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut tint = canonicalize_rgba(surface.tint);
    tint[3] = canonicalize_f32(tint[3] * alpha).clamp(0.0, 1.0);
    if tint[3] <= 0.0 {
        return;
    }
    stream.items.push(ResolvedUiDrawItem::RenderTargetSurface {
        node_bits: entity.to_bits().get(),
        guid,
        z_index,
        rect,
        uv,
        texture_id: surface.texture_id.0,
        tint,
        corner_radius: canonicalize_f32(surface.corner_radius).max(0.0),
    });
}

/// Descriptor grouping target entity, opacity, and budget inputs for [`emit_particle_pool`].
pub(super) struct ParticleEmitSpec<'a> {
    pub world: &'a World,
    pub entity: Entity,
    pub guid: Option<EntityGuid>,
    pub z_index: i32,
    pub alpha: f32,
    pub pools: Option<&'a BTreeMap<Entity, &'a UiParticlePool>>,
}

/// Emits live deterministic UI particles as standard [`ResolvedUiDrawItem::Quad`] primitives,
/// respecting `remaining_budget` (derived from `UiQualityProfile::ui_particles_max_count`).
pub(super) fn emit_particle_pool(
    spec: ParticleEmitSpec<'_>,
    remaining_budget: &mut u32,
    stream: &mut ResolvedUiDrawStream,
) {
    if *remaining_budget == 0 {
        return;
    }
    let Some(pool) = spec.pools.and_then(|map| map.get(&spec.entity)).copied() else {
        return;
    };
    let Ok(raw_emitter) = spec.world.get_copied::<UiParticleEmitter>(spec.entity) else {
        return;
    };
    let texture_id = raw_emitter.texture_id.map(|id| id.0);
    let node_bits = spec.entity.to_bits().get();
    let limit = (*remaining_budget).min(raw_emitter.max_particles) as usize;
    let mut emitted = 0u32;

    for p in pool.particles().iter().take(limit) {
        if !p.size.is_finite() || p.size <= 0.0 {
            continue;
        }
        let half = p.size * 0.5;
        let rect = canonicalize_rect(UiRect::new(
            p.pos[0] - half,
            p.pos[1] - half,
            p.pos[0] + half,
            p.pos[1] + half,
        ));
        let mut color = canonicalize_rgba(p.color);
        color[3] = canonicalize_f32(color[3] * spec.alpha).clamp(0.0, 1.0);
        if color[3] <= 0.0 {
            continue;
        }
        stream.items.push(ResolvedUiDrawItem::Quad {
            node_bits,
            guid: spec.guid,
            z_index: spec.z_index,
            quad: ResolvedUiQuad {
                rect,
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color,
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 0.0,
                texture_id,
            },
        });
        stream.quad_count = stream.quad_count.saturating_add(1);
        emitted = emitted.saturating_add(1);
    }
    *remaining_budget = remaining_budget.saturating_sub(emitted);
}
