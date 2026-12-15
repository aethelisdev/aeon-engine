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
