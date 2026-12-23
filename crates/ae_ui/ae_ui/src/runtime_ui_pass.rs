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
use ae_plugin_api::{UiCanvas, UiLayoutDirection, UiRect};
use ae_ui_core::{
    MonospaceMockTextMeasurer, SafeAreaInsets, UiHdrConfig, UiLayoutSolveContext, UiLayoutSolver,
    UiQualityTier,
};
use ae_ui_reactive::{UiDrawStreamContext, build_resolved_draw_stream};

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

/// Persistent host uniting layout solving, draw-stream building, and [`UnifiedUiRenderer`].
///
/// Reuses internal snapshot and canvas-order buffers across frames to keep steady-state overhead
/// minimal. Returns `Ok(None)` immediately when `world` contains zero [`UiCanvas`] roots or when
/// target dimensions are collapsed (`0x0`).
pub struct UnifiedRuntimeUiPass {
    renderer: UnifiedUiRenderer,
    layout_solver: UiLayoutSolver,
    text_measurer: MonospaceMockTextMeasurer,
    snapshot: UiFrameSnapshot,
    canvas_order: Vec<(i32, u64, Entity, UiCanvas)>,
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
            snapshot: UiFrameSnapshot::new(),
            canvas_order: Vec::new(),
            last_report: None,
        }
    }

    /// Borrows the underlying [`UnifiedUiRenderer`] for texture registration or diagnostics.
    #[must_use]
    pub fn renderer_mut(&mut self) -> &mut UnifiedUiRenderer {
        &mut self.renderer
    }

    /// Returns the most recent [`UiRenderReport`] emitted by a non-empty frame submission.
    #[must_use]
    pub const fn last_report(&self) -> Option<&UiRenderReport> {
        self.last_report.as_ref()
    }

    /// Solves all [`UiCanvas`] entities in `world`, builds their draw streams, and submits them
    /// through [`UnifiedUiRenderer::prepare_and_render`] on top of `target.color_view`.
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

        self.snapshot.clear();
        let stream_ctx = UiDrawStreamContext::new(&self.text_measurer);
        for &(_, _, entity, canvas) in &self.canvas_order {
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
}
