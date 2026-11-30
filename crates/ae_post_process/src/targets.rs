// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Intermediate color, MSAA resolve, and depth render-target allocation and sanitation helpers.

/// Linear 16-bit floating-point HDR format used for scene and bloom intermediate targets.
pub const SCENE_HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Depth texture format used by MSAA and post-process scene depth targets.
pub const POST_PROCESS_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Returns `true` when `features` supports color attachment rendering, texture sampling,
/// bilinear filtering, and MSAA 4x resolve for [`SCENE_HDR_FORMAT`].
#[must_use]
pub const fn supports_hdr_scene_format(features: wgpu::TextureFormatFeatures) -> bool {
    features
        .allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        && features
            .allowed_usages
            .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        && features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::FILTERABLE)
        && features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4)
        && features
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE)
}

/// Selects [`SCENE_HDR_FORMAT`] when supported by `adapter`, falling back to `fallback`.
#[must_use]
pub fn select_scene_hdr_format(
    adapter: &wgpu::Adapter,
    fallback: wgpu::TextureFormat,
) -> wgpu::TextureFormat {
    let features = adapter.get_texture_format_features(SCENE_HDR_FORMAT);
    if supports_hdr_scene_format(features) {
        SCENE_HDR_FORMAT
    } else {
        fallback
    }
}

/// Returns the uncompressed texel byte stride for VRAM estimation.
#[must_use]
pub const fn format_bytes_per_pixel(format: wgpu::TextureFormat) -> usize {
    match format {
        wgpu::TextureFormat::Rgba16Float
        | wgpu::TextureFormat::Rgba16Unorm
        | wgpu::TextureFormat::Rgba16Snorm
        | wgpu::TextureFormat::Rgba16Uint
        | wgpu::TextureFormat::Rgba16Sint => 8,
        wgpu::TextureFormat::Rgba32Float
        | wgpu::TextureFormat::Rgba32Uint
        | wgpu::TextureFormat::Rgba32Sint => 16,
        _ => 4,
    }
}

/// Sanitizes an arbitrary MSAA sample count into a WebGPU-valid tier (`1`, `2`, or `4`).
#[must_use]
pub const fn sanitize_msaa_samples(samples: u32) -> u32 {
    if samples >= 4 {
        4
    } else if samples >= 2 {
        2
    } else {
        1
    }
}

/// Sanitizes a bloom intensity scalar, clamping negative or non-finite inputs to `0.0`.
#[must_use]
pub const fn sanitize_bloom_intensity(intensity: f32) -> f32 {
    if intensity.is_finite() && intensity > 0.0 {
        intensity
    } else {
        0.0
    }
}

/// Estimates dynamic GPU VRAM usage (bytes) for post-process scene, depth, MSAA, and bloom targets.
#[must_use]
pub fn estimate_post_process_vram_bytes(
    width: u32,
    height: u32,
    msaa_samples: u32,
    scene_format: wgpu::TextureFormat,
) -> usize {
    let vp_w = width.max(1) as usize;
    let vp_h = height.max(1) as usize;
    let scene_bpp = format_bytes_per_pixel(scene_format);
    let depth_bpp = 4_usize;
    let base_targets = vp_w
        .saturating_mul(vp_h)
        .saturating_mul(scene_bpp.saturating_add(depth_bpp));
    let msaa = sanitize_msaa_samples(msaa_samples);
    let msaa_bytes = if msaa > 1 {
        vp_w.saturating_mul(vp_h)
            .saturating_mul(scene_bpp)
            .saturating_mul(msaa as usize)
    } else {
        0
    };
    let bloom_targets = vp_w
        .saturating_mul(vp_h)
        .saturating_mul(scene_bpp)
        .saturating_mul(2);
    base_targets
        .saturating_add(msaa_bytes)
        .saturating_add(bloom_targets)
}

/// Creates a depth texture view for the given surface dimensions and MSAA sample count.
pub(crate) fn create_depth_texture(
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
    sample_count: u32,
    label: &str,
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: config.width.max(1),
            height: config.height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: sanitize_msaa_samples(sample_count),
        dimension: wgpu::TextureDimension::D2,
        format: POST_PROCESS_DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Creates a single-sample or multisampled color render-target texture view.
pub(crate) fn create_target_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    sample_count: u32,
    label: &str,
) -> wgpu::TextureView {
    create_target_texture_and_view(device, width, height, format, sample_count, label).1
}

/// Creates both a color render-target texture and its associated view.
///
/// Returns the backing texture alongside its view so callers can inspect the exact
/// driver-selected `wgpu::TextureFormat` at runtime.
pub(crate) fn create_target_texture_and_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    sample_count: u32,
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: sanitize_msaa_samples(sample_count),
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

#[cfg(test)]
mod tests {
    use super::{
        SCENE_HDR_FORMAT, estimate_post_process_vram_bytes, format_bytes_per_pixel,
        sanitize_bloom_intensity, sanitize_msaa_samples, supports_hdr_scene_format,
    };

    #[test]
    fn test_sanitize_msaa_and_bloom_intensity() {
        assert_eq!(sanitize_msaa_samples(0), 1);
        assert_eq!(sanitize_msaa_samples(1), 1);
        assert_eq!(sanitize_msaa_samples(2), 2);
        assert_eq!(sanitize_msaa_samples(3), 2);
        assert_eq!(sanitize_msaa_samples(4), 4);
        assert_eq!(sanitize_msaa_samples(16), 4);

        assert_eq!(sanitize_bloom_intensity(1.25), 1.25);
        assert_eq!(sanitize_bloom_intensity(-0.5), 0.0);
        assert_eq!(sanitize_bloom_intensity(f32::NAN), 0.0);
        assert_eq!(sanitize_bloom_intensity(f32::INFINITY), 0.0);
    }

    #[test]
    fn test_supports_hdr_scene_format_capability_checks() {
        let full = wgpu::TextureFormatFeatures {
            allowed_usages: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING,
            flags: wgpu::TextureFormatFeatureFlags::FILTERABLE
                | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
        };
        assert!(supports_hdr_scene_format(full));

        let unfilterable = wgpu::TextureFormatFeatures {
            allowed_usages: full.allowed_usages,
            flags: wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
        };
        assert!(!supports_hdr_scene_format(unfilterable));

        let no_resolve = wgpu::TextureFormatFeatures {
            allowed_usages: wgpu::TextureUsages::RENDER_ATTACHMENT,
            flags: wgpu::TextureFormatFeatureFlags::FILTERABLE,
        };
        assert!(!supports_hdr_scene_format(no_resolve));
    }

    #[test]
    fn test_estimate_post_process_vram_bytes_with_hdr_and_zero_dims() {
        assert_eq!(format_bytes_per_pixel(SCENE_HDR_FORMAT), 8);
        assert_eq!(
            format_bytes_per_pixel(wgpu::TextureFormat::Bgra8UnormSrgb),
            4
        );

        let hdr_1x = estimate_post_process_vram_bytes(100, 100, 1, SCENE_HDR_FORMAT);
        let hdr_4x = estimate_post_process_vram_bytes(100, 100, 4, SCENE_HDR_FORMAT);
        // Scene (8) + Depth (4) + Bloom A/B (8 * 2 = 16) = 28 B/px at 1x MSAA
        assert_eq!(hdr_1x, 100 * 100 * 28);
        // Plus 4x MSAA HDR target (8 * 4 = 32 B/px) = 60 B/px
        assert_eq!(hdr_4x, 100 * 100 * 60);

        let sdr_1x =
            estimate_post_process_vram_bytes(100, 100, 1, wgpu::TextureFormat::Rgba8UnormSrgb);
        assert_eq!(sdr_1x, 100 * 100 * 16);
        assert_eq!(
            estimate_post_process_vram_bytes(0, 0, 0, SCENE_HDR_FORMAT),
            28
        );
    }
}