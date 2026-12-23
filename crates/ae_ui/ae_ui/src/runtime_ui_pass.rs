// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared production runtime host connecting ECS [`UiCanvas`] trees (`UiLayoutSolver` +
//! `build_resolved_draw_stream`) directly to [`UnifiedUiRenderer::prepare_and_render`] across
//! both standalone `ae_runtime` and editor Play viewport (`ae_editor_app`).

use crate::unified_renderer::{
    PassSplitError, UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderReport,
    UiRenderTargetSpec, UnifiedUiRenderer,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiCanvas, UiLayoutDirection, UiParticleEmitter, UiRect};
use ae_ui_core::{
    MonospaceMockTextMeasurer, SafeAreaInsets, SolvedCanvasLayout, UiHdrConfig,
    UiLayoutSolveContext, UiLayoutSolver, UiParticlePool, UiQualityFallbackTable, UiQualityTier,
};
use ae_ui_reactive::{UiDrawStreamContext, build_resolved_draw_stream};
use std::collections::BTreeMap;
use std::time::Instant;

/// Returns `true` when `world` contains at least one [`UiCanvas`] root entity owned by the
/// unified GPU UI pipeline (preventing duplicate rendering via legacy `iris_builder`).
#[must_use]
pub fn world_has_ui_canvas(world: &World) -> bool {
    world.query::<&UiCanvas>().iter().next().is_some()
}

/// Target attachment and coordinate scaling descriptor for [`UnifiedRuntimeUiPass::render_world`].
pub struct RuntimeUiRenderTarget<'a> {
    /// Destination color view receiving UI overlay output (`LoadOp::Load` preserves scene pixels).
    pub color_view: &'a wgpu::TextureView,
    /// Optional underlying `COPY_SRC` texture enabling `BackdropBlur` capture passes.
    pub color_texture: Option<&'a wgpu::Texture>,
    /// Texture format matching `color_view`.
    pub color_format: wgpu::TextureFormat,
    /// Physical framebuffer size `[width, height]` in pixels.
    pub target_size: [u32; 2],
    /// Active viewport logical extent `[width, height]` inside `target_size`.
    pub logical_size: [f32; 2],
    /// DPI scale factor mapping logical UI units to physical pixels.
    pub scale_factor: f32,
    /// Active fidelity tier governing blur, shadows, and effect fallbacks.
    pub quality_tier: UiQualityTier,
}

/// Persistent host uniting layout solving, UI particle stepping, draw-stream building, and
/// [`UnifiedUiRenderer`].
///
/// Reuses internal snapshot, particle pool, and canvas-order buffers across frames to keep
/// steady-state overhead minimal. Returns `Ok(None)` immediately when `world` contains zero
/// [`UiCanvas`] roots or when target dimensions are collapsed (`0x0`).
pub struct UnifiedRuntimeUiPass {
    renderer: UnifiedUiRenderer,
    layout_solver: UiLayoutSolver,
    text_measurer: MonospaceMockTextMeasurer,
    quality_table: UiQualityFallbackTable,
    snapshot: UiFrameSnapshot,
    canvas_order: Vec<(i32, u64, Entity, UiCanvas)>,
    particle_pools: BTreeMap<Entity, UiParticlePool>,
    last_step_instant: Option<Instant>,
    last_report: Option<UiRenderReport>,
}

impl UnifiedRuntimeUiPass {
    /// Allocates persistent GPU pipelines, glyph atlases, and reusable layout/snapshot state.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            renderer: UnifiedUiRenderer::new(device, queue),
            layout_solver: UiLayoutSolver::new(),
            text_measurer: MonospaceMockTextMeasurer::default(),
            quality_table: UiQualityFallbackTable::default(),
            snapshot: UiFrameSnapshot::new(),
            canvas_order: Vec::new(),
            particle_pools: BTreeMap::new(),
            last_step_instant: None,
            last_report: None,
        }
    }

    /// Borrows the underlying [`UnifiedUiRenderer`] for texture registration or diagnostics.
    #[must_use]
    pub fn renderer_mut(&mut self) -> &mut UnifiedUiRenderer {
        &mut self.renderer
    }

    /// Borrows the underlying [`UnifiedUiRenderer`] for read-only profiler/budget inspection.
    #[must_use]
    pub const fn renderer(&self) -> &UnifiedUiRenderer {
        &self.renderer
    }

    /// Returns the most recent [`UiRenderReport`] emitted by a non-empty frame submission.
    #[must_use]
    pub const fn last_report(&self) -> Option<&UiRenderReport> {
        self.last_report.as_ref()
    }

    /// Solves all [`UiCanvas`] entities in `world`, steps active [`UiParticleEmitter`] pools,
    /// builds draw streams, and submits them through [`UnifiedUiRenderer::prepare_and_render`].
    ///
    /// Returns `Ok(None)` when no [`UiCanvas`] exists or target extents are non-positive.
    pub fn render_world(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        world: &World,
        target: RuntimeUiRenderTarget<'_>,
    ) -> Result<Option<UiRenderReport>, PassSplitError> {
        let now = Instant::now();
        let dt_secs = self
            .last_step_instant
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .clamp(0.0, 0.1);
        self.last_step_instant = Some(now);
        self.render_world_with_dt(device, queue, encoder, world, target, dt_secs)
    }

    /// Deterministic variant of [`Self::render_world`] accepting an explicit timestep `dt_secs`
    /// for stepping active [`UiParticleEmitter`] pools.
    pub fn render_world_with_dt(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        world: &World,
        target: RuntimeUiRenderTarget<'_>,
        dt_secs: f32,
    ) -> Result<Option<UiRenderReport>, PassSplitError> {
        if target.target_size[0] == 0
            || target.target_size[1] == 0
            || !target.logical_size[0].is_finite()
            || !target.logical_size[1].is_finite()
            || target.logical_size[0] <= 0.0
            || target.logical_size[1] <= 0.0
        {
            return Ok(None);
        }

        self.canvas_order.clear();
        for (entity, canvas) in world.query::<(Entity, &UiCanvas)>().iter() {
            self.canvas_order.push((
                canvas.sorting_order,
                entity.to_bits().get(),
                entity,
                *canvas,
            ));
        }
        if self.canvas_order.is_empty() {
            return Ok(None);
        }
        self.canvas_order
            .sort_by_key(|(order, bits, _, _)| (*order, *bits));

        let viewport_rect = UiRect::new(0.0, 0.0, target.logical_size[0], target.logical_size[1]);
        let dpi_scale = if target.scale_factor.is_finite() && target.scale_factor > 0.0 {
            target.scale_factor
        } else {
            1.0
        };
        let quality_profile = self.quality_table.profile_for(target.quality_tier);

        self.snapshot.clear();
        for idx in 0..self.canvas_order.len() {
            let (_, _, entity, canvas) = self.canvas_order[idx];
            let solve_ctx = UiLayoutSolveContext {
                viewport_rect,
                safe_area: SafeAreaInsets::default(),
                dpi_scale,
                default_direction: if canvas.direction == UiLayoutDirection::Inherit {
                    UiLayoutDirection::Ltr
                } else {
                    canvas.direction
                },
                text_measurer: &self.text_measurer,
            };
            let layout = self.layout_solver.solve_canvas(world, entity, &solve_ctx);
            self.step_canvas_particles(
                world,
                &layout,
                dt_secs,
                quality_profile.ui_particles_max_count,
            );
            let pool_refs: BTreeMap<Entity, &UiParticlePool> = self
                .particle_pools
                .iter()
                .map(|(&ent, pool)| (ent, pool))
                .collect();
            let mut stream_ctx = UiDrawStreamContext::new(&self.text_measurer);
            stream_ctx.max_particles_budget = quality_profile.ui_particles_max_count;
            if !pool_refs.is_empty() {
                stream_ctx.particle_pools = Some(&pool_refs);
            }
            let stream = build_resolved_draw_stream(world, &layout, &stream_ctx);
            if stream.items.is_empty() {
                continue;
            }
            self.snapshot.push_canvas(UiFrameCanvasPacket {
                stream,
                projection: UiCanvasProjection::ScreenSpaceOverlay {
                    logical_size: target.logical_size,
                },
            });
        }
        self.particle_pools
            .retain(|ent, _| world.contains(*ent) && world.has::<UiParticleEmitter>(*ent));

        if self.snapshot.canvases().is_empty() {
            return Ok(None);
        }

        let report = self.renderer.prepare_and_render(
            device,
            queue,
            encoder,
            &self.snapshot,
            UiRenderTargetSpec {
                color_view: target.color_view,
                color_texture: target.color_texture,
                color_format: target.color_format,
                depth_view: None,
                target_size: target.target_size,
                scale_factor: dpi_scale,
                clear_color: None,
                quality_tier: target.quality_tier,
                hdr: UiHdrConfig::SDR_IDENTITY,
            },
        )?;
        self.last_report = Some(report);
        Ok(Some(report))
    }

    fn step_canvas_particles(
        &mut self,
        world: &World,
        layout: &SolvedCanvasLayout,
        dt_secs: f32,
        budget_limit: u32,
    ) {
        if budget_limit == 0 {
            return;
        }
        for &entity in layout.ordered_entities() {
            let Ok(emitter) = world.get_copied::<UiParticleEmitter>(entity) else {
                continue;
            };
            let Some(node) = layout.get(entity) else {
                continue;
            };
            let origin = [
                (node.rect.min_x + node.rect.max_x) * 0.5,
                (node.rect.min_y + node.rect.max_y) * 0.5,
            ];
            let pool = self.particle_pools.entry(entity).or_default();
            let _ = pool.step(dt_secs, &emitter, origin, budget_limit);
        }
    }
}
