// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU target allocation and VRAM estimation for Stage 5 Z-Prepass, Hi-Z `MIN`, GTAO, and SSR.

use super::config::compute_hiz_mip_count;
use crate::targets::POST_PROCESS_DEPTH_FORMAT;

/// 32-bit floating-point storage/sampling format preserving exact Forward-Z depth precision in Hi-Z.
pub const HIZ_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// 16-bit floating-point G-buffer format holding `(oct_normal.x, oct_normal.y, roughness, 1.0)`.
pub const PREPASS_NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Storage-compatible filterable 8-bit visibility format for raw & denoised GTAO targets.
pub const GTAO_TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Linear HDR reflection + confidence buffer format for raw & resolved SSR targets.
pub const SSR_TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Owned `1x`-MSAA pre-pass, Hi-Z `MIN` pyramid, GTAO, and SSR GPU render targets.
///
/// Allocated lazily when screen-space effects are enabled and released immediately on disable.
pub struct ScreenSpaceTargets {
    /// Physical pixel width of mip `0`.
    pub width: u32,
    /// Physical pixel height of mip `0`.
    pub height: u32,
    /// Total number of allocated Hi-Z pyramid mip levels (`>= 1`).
    pub hiz_mip_count: u32,
    /// Single-sample `Depth32Float` pre-pass attachment (`Opaque` + `Mask` only).
    pub prepass_depth_view: wgpu::TextureView,
    /// Single-sample `Rgba16Float` normal/roughness pre-pass attachment.
    pub prepass_normal_view: wgpu::TextureView,
    /// Full-chain `R32Float` Hi-Z `MIN` texture view (`mip 0..hiz_mip_count`) for shader reads.
    pub hiz_full_view: wgpu::TextureView,
    /// Per-mip single-level `TextureView` descriptors for hierarchical compute downsampling.
    pub hiz_mip_views: Vec<wgpu::TextureView>,
    /// Unfiltered raw GTAO horizon visibility target (`Rgba8Unorm`).
    pub ao_raw_view: wgpu::TextureView,
    /// Denoised GTAO occlusion view bound into forward PBR `@group(1) @binding(5)`.
    pub gtao_view: wgpu::TextureView,
    /// Raw single-ray Hi-Z SSR reflection target (`Rgba16Float`).
    pub ssr_raw_view: wgpu::TextureView,
    /// Resolved SSR reflection view bound into forward PBR `@group(1) @binding(6)`.
    pub ssr_view: wgpu::TextureView,
}

fn create_compute_2d_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    mip_level_count: u32,
    format: wgpu::TextureFormat,
    extra_usage: wgpu::TextureUsages,
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_level_count.max(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | extra_usage,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

impl ScreenSpaceTargets {
    /// Allocates all `1x` pre-pass, Hi-Z `MIN`, GTAO, and SSR GPU textures for `(width, height)`.
    #[must_use]
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let hiz_mip_count = compute_hiz_mip_count(w, h);

        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Z-Prepass 1x Depth32Float"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: POST_PROCESS_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let prepass_depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let normal_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Z-Prepass 1x Octahedral Normal/Roughness"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: PREPASS_NORMAL_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let prepass_normal_view = normal_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let (hiz_tex, hiz_full_view) = create_compute_2d_view(
            device,
            w,
            h,
            hiz_mip_count,
            HIZ_DEPTH_FORMAT,
            wgpu::TextureUsages::empty(),
            "Hi-Z MIN Depth Pyramid",
        );
        let mut hiz_mip_views = Vec::with_capacity(hiz_mip_count as usize);
        for mip in 0..hiz_mip_count {
            hiz_mip_views.push(hiz_tex.create_view(&wgpu::TextureViewDescriptor {
                label: Some("Hi-Z Mip Level View"),
                base_mip_level: mip,
                mip_level_count: Some(1),
                ..Default::default()
            }));
        }

        let (_, ao_raw_view) = create_compute_2d_view(
            device,
            w,
            h,
            1,
            GTAO_TARGET_FORMAT,
            wgpu::TextureUsages::empty(),
            "GTAO Raw Occlusion",
        );
        let (_, gtao_view) = create_compute_2d_view(
            device,
            w,
            h,
            1,
            GTAO_TARGET_FORMAT,
            wgpu::TextureUsages::empty(),
            "GTAO Denoised Occlusion",
        );
        let (_, ssr_raw_view) = create_compute_2d_view(
            device,
            w,
            h,
            1,
            SSR_TARGET_FORMAT,
            wgpu::TextureUsages::empty(),
            "SSR Raw Trace",
        );
        let (_, ssr_view) = create_compute_2d_view(
            device,
            w,
            h,
            1,
            SSR_TARGET_FORMAT,
            wgpu::TextureUsages::empty(),
            "SSR Bilateral Resolved",
        );

        Self {
            width: w,
            height: h,
            hiz_mip_count,
            prepass_depth_view,
            prepass_normal_view,
            hiz_full_view,
            hiz_mip_views,
            ao_raw_view,
            gtao_view,
            ssr_raw_view,
            ssr_view,
        }
    }
}

/// Estimates total GPU VRAM usage (bytes) consumed by [`ScreenSpaceTargets`] at `(width, height)`.
#[must_use]
pub fn estimate_screen_space_vram_bytes(width: u32, height: u32) -> usize {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let px = w.saturating_mul(h);
    // 1x depth (4) + normal/roughness (8) + ao_raw (4) + gtao (4) + ssr_raw (8) + ssr (8) = 36 bytes/px
    let full_res = px.saturating_mul(36);
    // R32Float Hi-Z pyramid (~4/3x full-res * 4 bytes)
    let hiz = px.saturating_mul(4).saturating_mul(4) / 3;
    full_res.saturating_add(hiz)
}

#[cfg(test)]
mod tests {
    use super::estimate_screen_space_vram_bytes;

    #[test]
    fn test_screen_space_vram_estimate_is_monotonic_and_non_zero() {
        let low = estimate_screen_space_vram_bytes(640, 360);
        let hd = estimate_screen_space_vram_bytes(1920, 1080);
        assert!(low > 0);
        assert!(hd > low);
        assert_eq!(estimate_screen_space_vram_bytes(0, 0), 41);
    }
}
