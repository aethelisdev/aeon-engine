// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated 2D scene viewport and UI overlay frame recording pass.

use super::{AcquiredFrameSurface, UiRenderCallback, UiRenderFrameInfo};
use crate::render::engine::state::RenderState;
use crate::render::types::{
    FrameRenderStats, OverlayRenderer, RenderError, ViewportPassRenderer, ViewportPassTarget,
};

impl RenderState {
    /// Executes an isolated, low-latency 2D render frame preserving 100% of 2D scene fidelity.
    ///
    /// Completely decouples 2D execution from 3D graphics machinery:
    /// - 0 shadow cascades updated or rendered ($0.0$ ms shadow pass)
    /// - 0 3D PBR forward passes, skybox passes, or 3D primitive geometry buffer updates
    /// - 0 3D silhouette outline passes
    ///
    /// Clears the 2D viewport texture using environment settings, renders 2D overlays (instanced sprite batcher),
    /// and runs the Iris UI render pass.
    pub(super) fn render_2d_frame(
        &mut self,
        overlays: &[&dyn OverlayRenderer],
        editor_overlays: &[&dyn OverlayRenderer],
        viewport_passes: &[&dyn ViewportPassRenderer],
        ui_renderer: Option<UiRenderCallback<'_>>,
        scale_factor: f32,
    ) -> Result<(), RenderError> {
        let AcquiredFrameSurface {
            output,
            surface_view,
            surface_size,
            acquire_wait,
        } = self.acquire_surface_frame()?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("2D Command Encoder"),
            });

        let clear_rgb = self.environment_clear_color();

        // Pass 1: Clear OS Surface View to neutral dock background
        let surface_clear = wgpu::Color {
            r: 0.05,
            g: 0.05,
            b: 0.07,
            a: 1.0,
        };
        Self::encode_clear_pass(
            &mut encoder,
            &surface_view,
            surface_clear,
            "Clear OS Surface Pass (2D)",
        );

        // Pass 2: Render 2D Sprite Viewport Pass
        let main_timer = std::time::Instant::now();
        let overlay_msaa = self.editor_overlay_msaa_samples();
        let (target_view, target_w, target_h) = self
            .viewport_texture
            .as_ref()
            .map(|vt| (&vt.view, vt.width, vt.height))
            .unwrap_or((&surface_view, surface_size.0, surface_size.1));

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("2D Viewport Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_rgb),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Draw all 2D overlays (Sprite2DOverlay, DebugRenderer)
            for ov in overlays {
                ov.draw_overlay(&self.queue, &mut pass);
            }
        }
        Self::encode_editor_overlay_pass(
            &self.device,
            &self.queue,
            &mut encoder,
            &mut self.editor_overlay,
            (target_view, target_w, target_h, overlay_msaa),
            editor_overlays,
        );
        let logical_size = self
            .viewport_texture
            .as_ref()
            .map_or((target_w, target_h), |vt| {
                (vt.logical_width, vt.logical_height)
            });
        for vp_pass in viewport_passes {
            vp_pass.render_viewport_passes(ViewportPassTarget {
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                color_view: target_view,
                color_format: self.config.format,
                depth_view: None,
                texture_size: (target_w, target_h),
                logical_size,
                scale_factor,
            });
        }
        let main_opaque_pass_record_ms = main_timer.elapsed().as_secs_f32() * 1000.0;

        // Reset 3D render stats for 2D mode
        self.last_render_stats = FrameRenderStats::default();
        self.last_gpu_upload_ms = 0.0;

        // UI pass
        let ui_timer = std::time::Instant::now();
        if let Some(render_ui) = ui_renderer {
            self.last_viewport_rect = render_ui(UiRenderFrameInfo {
                device: &self.device,
                queue: &self.queue,
                encoder: &mut encoder,
                surface_view: &surface_view,
                viewport_target: self.viewport_texture.as_ref(),
                scene_depth_view: None,
                surface_size,
            });
        }
        let ui_pass_record_ms = ui_timer.elapsed().as_secs_f32() * 1000.0;

        let total_record_ms = main_opaque_pass_record_ms + ui_pass_record_ms;
        self.last_recording_timings = ae_diagnostic::RenderPassRecordingTimings {
            shadow_pass_record_ms: 0.0,
            main_opaque_pass_record_ms,
            post_process_pass_record_ms: 0.0,
            ui_pass_record_ms,
            total_record_ms,
        };

        self.submit_and_present(encoder, output, acquire_wait);

        Ok(())
    }
}
