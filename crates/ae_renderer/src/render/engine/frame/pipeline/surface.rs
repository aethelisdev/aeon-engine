// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Swapchain surface target acquisition metadata and viewport quantization helpers.

/// Granularity in pixels for viewport texture bucket allocation to prevent GPU target thrashing during interactive resizing.
pub const VIEWPORT_BUCKET_SIZE: u32 = 64;

/// Computes the quantized bucket dimension rounded up to the nearest multiple of `bucket_size`.
///
/// Returns 0 if `dim` is 0 to avoid empty render target allocation.
#[inline]
pub fn quantize_dimension(dim: u32, bucket_size: u32) -> u32 {
    if dim == 0 || bucket_size == 0 {
        return 0;
    }
    dim.div_ceil(bucket_size) * bucket_size
}

/// Context holding the acquired swapchain surface texture, its view, physical dimensions, and presentation latency.
pub(crate) struct AcquiredFrameSurface {
    /// Active swapchain output texture acquired from the surface.
    pub output: wgpu::SurfaceTexture,
    /// Default texture view created for presentation rendering.
    pub surface_view: wgpu::TextureView,
    /// Authoritative physical pixel dimensions `(width, height)` of the acquired swapchain texture.
    pub surface_size: (u32, u32),
    /// Latency elapsed during swapchain texture acquisition.
    pub acquire_wait: std::time::Duration,
}

/// Resolves the authoritative physical `(width, height)` for UI and post-process passes targeting
/// a swapchain texture, falling back to `fallback_size` only if either texture dimension is zero.
///
/// Prevents asynchronous OS window-manager maximize/resize races where `window.inner_size()` reports
/// a new resolution before the WGPU swapchain texture has been reconfigured, which would otherwise
/// cause `set_scissor_rect` validation panics against the active render target.
#[inline]
#[must_use]
pub const fn resolve_surface_target_size(
    texture_size: (u32, u32),
    fallback_size: (u32, u32),
) -> (u32, u32) {
    if texture_size.0 > 0 && texture_size.1 > 0 {
        texture_size
    } else {
        fallback_size
    }
}

/// Computes exact 1:1 physical pixel dimensions for a viewport render target from its logical
/// rectangle and HiDPI scale factor, returning `(0, 0)` for collapsed or non-finite inputs.
#[inline]
#[must_use]
pub fn viewport_target_dimensions(rect: ae_camera::ViewportRect, scale_factor: f32) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let raw_w = (rect.max_x - rect.min_x) * scale;
    let raw_h = (rect.max_y - rect.min_y) * scale;
    if !raw_w.is_finite() || !raw_h.is_finite() || raw_w <= 0.0 || raw_h <= 0.0 {
        return (0, 0);
    }
    (raw_w.round() as u32, raw_h.round() as u32)
}

/// Returns `true` when the viewport texture or 3D post-process targets must be reallocated
/// to match the requested exact physical `(vp_w, vp_h)` viewport dimensions.
#[inline]
#[must_use]
pub fn needs_viewport_target_sync(
    vt_size: Option<(u32, u32)>,
    post_process_size: Option<(u32, u32)>,
    target_size: (u32, u32),
) -> bool {
    vt_size != Some(target_size) || post_process_size.is_some_and(|pp| pp != target_size)
}

/// Submits a completed frame command encoder, retires old Hi-Z pyramids, presents the swapchain
/// surface, and accumulates combined frame wait latency into `last_present_wait_secs`.
pub(crate) fn submit_and_present_parts(
    queue: &wgpu::Queue,
    last_present_wait_secs: &mut f32,
    hiz: Option<&mut crate::render::gpu_scene::GpuOcclusionHiz>,
    encoder: wgpu::CommandEncoder,
    output: wgpu::SurfaceTexture,
    acquire_wait: std::time::Duration,
) {
    let submit_start = std::time::Instant::now();
    queue.submit(std::iter::once(encoder.finish()));
    if let Some(hiz_pass) = hiz {
        hiz_pass.flush_retired();
    }
    let submit_wait = submit_start.elapsed();

    let present_start = std::time::Instant::now();
    queue.present(output);
    let present_wait = present_start.elapsed();

    *last_present_wait_secs = (acquire_wait + submit_wait + present_wait).as_secs_f32();
}
