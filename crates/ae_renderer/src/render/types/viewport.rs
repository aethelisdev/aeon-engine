// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Frame Telemetry & Overlay Rendering Interfaces
//!
//! Generic overlay rendering interface and per-frame draw call telemetry.

/// Generic overlay renderer trait for drawing editor overlays into the main render pass.
///
/// Systems that need to draw overlays (e.g. gizmos, debug lines) implement this trait.
/// RenderState calls `draw_overlay()` without knowing the concrete type, achieving full
/// decoupling between the render module and editor subsystems.
pub trait OverlayRenderer {
    /// Draw the overlay into an already-active render pass.
    ///
    /// Implementors should have already prepared their GPU state (uniforms, vertex data)
    /// via a separate `prepare()` call before this is invoked.
    fn draw_overlay<'a>(&'a self, queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'a>);
}

/// Target surface and command encoder passed to [`ViewportPassRenderer::render_viewport_passes`].
///
/// Supports multi-pass `LoadOp::Load` pass-splitting across intermediate effects (such as
/// backdrop filters or isolated layers) without coupling `ae_renderer` to concrete UI crates.
pub struct ViewportPassTarget<'a> {
    /// Active WGPU logical device.
    pub device: &'a wgpu::Device,
    /// Active WGPU submission queue.
    pub queue: &'a wgpu::Queue,
    /// Primary frame command encoder ready for one or more sub-passes.
    pub encoder: &'a mut wgpu::CommandEncoder,
    /// Active viewport color attachment view (either quantized `ViewportTexture` or swapchain surface).
    pub color_view: &'a wgpu::TextureView,
    /// Pixel format of `color_view`.
    pub color_format: wgpu::TextureFormat,
    /// Optional 1x depth attachment matching `texture_size` for depth-tested `WorldSpace` passes.
    pub depth_view: Option<&'a wgpu::TextureView>,
    /// Physical backing dimensions `(width, height)` of `color_view` for strict scissor clamping.
    pub texture_size: (u32, u32),
    /// Logical active viewport extent `(width, height)` within `color_view`.
    pub logical_size: (u32, u32),
    /// Active UI / display DPI scale factor.
    pub scale_factor: f32,
}

/// Generic viewport-level multi-pass renderer invoked after scene & post-process passes.
pub trait ViewportPassRenderer {
    /// Records one or more `LoadOp::Load` render passes into `target`.
    fn render_viewport_passes(&self, target: ViewportPassTarget<'_>);
}

/// Per-frame target attachments forwarded into [`UiRenderCallback`].
pub struct UiRenderFrameInfo<'a> {
    /// Active WGPU device.
    pub device: &'a wgpu::Device,
    /// Active WGPU command queue.
    pub queue: &'a wgpu::Queue,
    /// Primary command encoder for UI sub-passes.
    pub encoder: &'a mut wgpu::CommandEncoder,
    /// Acquired OS swapchain surface view.
    pub surface_view: &'a wgpu::TextureView,
    /// Offscreen editor viewport texture, when decoupled from `surface_view`.
    pub viewport_target: Option<&'a crate::render::ViewportTexture>,
    /// Optional single-sample `Depth32Float` scene depth view matching the UI viewport extent.
    pub scene_depth_view: Option<&'a wgpu::TextureView>,
    /// Physical pixel dimensions `(width, height)` of the acquired swapchain surface.
    pub surface_size: (u32, u32),
}

/// Type alias for the UI render callback invoked at the end of each frame.
pub type UiRenderCallback<'a> = &'a mut dyn FnMut(UiRenderFrameInfo<'_>) -> ae_camera::ViewportRect;

/// Parameters for executing a single frame rendering pipeline pass.
pub struct RenderFrameParams<'a> {
    pub scene: &'a mut crate::render::types::RenderScene,
    pub camera: &'a ae_camera::Camera,
    /// Scene-space overlays rendered inside the main forward pass with depth testing.
    pub overlays: &'a [&'a dyn OverlayRenderer],
    /// Post-tonemap screen-space overlays (gizmos, editor HUD) rendered directly onto target_view.
    pub editor_overlays: &'a [&'a dyn OverlayRenderer],
    /// Multi-pass viewport overlays (e.g. pass-splitting runtime UI) rendered onto target_view.
    pub viewport_passes: &'a [&'a dyn ViewportPassRenderer],
    pub asset_manager: &'a crate::asset::AssetManager,
    pub enabled_modules: &'a std::collections::HashSet<ae_core::modules::EngineModule>,
    pub options: &'a crate::render::engine::state::RenderOptions,
    pub ui_renderer: Option<UiRenderCallback<'a>>,
}

/// Render error type for surface acquisition failures.
#[derive(Debug)]
pub enum RenderError {
    /// Swapchain surface was lost or became outdated and has been reconfigured.
    SurfaceLost,
    /// Compositor did not release a swapchain texture within the acquire timeout; skip this frame.
    Timeout,
    /// Graphics device ran out of allocatable memory.
    OutOfMemory,
    /// Other backend-specific surface acquisition failure.
    Other(String),
}

/// Live per-frame rendering and geometry metrics collected during render passes.
///
/// Tracks total GPU draw calls, batched calls, instanced calls, compute passes,
/// culled meshes, triangles, vertices, and rendered instance count for real-time profiling.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FrameRenderStats {
    pub draw_calls: u32,
    pub batched_draw_calls: u32,
    pub instanced_draw_calls: u32,
    pub dispatched_compute: u32,
    pub culled_meshes: u32,
    pub triangles: u64,
    pub vertices: u64,
    pub entities_rendered: u32,
}

impl FrameRenderStats {
    /// Converts `FrameRenderStats` into an `ae_diagnostic::DrawCallBreakdown` struct.
    pub fn to_breakdown(&self) -> ae_diagnostic::DrawCallBreakdown {
        ae_diagnostic::DrawCallBreakdown {
            total_draw_calls: self.draw_calls,
            batched_draw_calls: self.batched_draw_calls,
            instanced_draw_calls: self.instanced_draw_calls,
            dispatched_compute: self.dispatched_compute,
            culled_meshes: self.culled_meshes,
            triangles: self.triangles,
            vertices: self.vertices,
        }
    }
}
