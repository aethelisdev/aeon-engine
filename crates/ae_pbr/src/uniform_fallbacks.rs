// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Owned `1x1` neutral fallback textures, samplers, and global probe uniform buffer for `@group(1)`.

use crate::ibl::ReflectionProbeUniform;
use wgpu::util::DeviceExt;

/// Owned fallback texture views, probe buffer, and samplers bound into `@group(1)` alongside scene lighting
/// until IBL (Stage 3) and GTAO/SSR (Stage 5) replace them with live render targets.
pub(crate) struct EnvironmentFallbackBindings {
    pub ibl_irradiance_view: wgpu::TextureView,
    pub ibl_prefiltered_view: wgpu::TextureView,
    pub ibl_brdf_lut_view: wgpu::TextureView,
    pub ibl_sampler: wgpu::Sampler,
    pub gtao_view: wgpu::TextureView,
    pub ssr_view: wgpu::TextureView,
    pub screen_sampler: wgpu::Sampler,
    pub sky_lut_fallback_view: wgpu::TextureView,
    pub sky_lut_sampler: wgpu::Sampler,
    pub sky_trans_sampler: wgpu::Sampler,
    pub global_probe_buffer: wgpu::Buffer,
}

impl EnvironmentFallbackBindings {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let black_cube =
            create_1x1_cube_view(device, queue, "IBL Fallback Black Cube", [0, 0, 0, 255]);
        let black_cube_prefilter =
            create_1x1_cube_view(device, queue, "IBL Fallback Prefilter Cube", [0, 0, 0, 255]);
        let brdf_lut = create_1x1_2d_view(device, queue, "IBL Fallback BRDF LUT", [255, 0, 0, 255]);
        let gtao = create_1x1_2d_view(device, queue, "GTAO Fallback White", [255, 255, 255, 255]);
        let ssr = create_1x1_2d_view(device, queue, "SSR Fallback Transparent", [0, 0, 0, 0]);
        let sky_lut_fallback_view = create_1x1_2d_view(
            device,
            queue,
            "Sky LUT Fallback White",
            [255, 255, 255, 255],
        );

        let ibl_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("IBL Linear Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let screen_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Screen Space Linear Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        // Sky-View LUT wraps azimuthally (`U = Repeat`) while clamping zenith/nadir (`V = ClampToEdge`).
        let sky_lut_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Sky-View LUT Wrap-U Clamp-V Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let sky_trans_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Atmosphere Transmittance Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let global_probe_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Global Sky ReflectionProbe Buffer"),
            contents: bytemuck::bytes_of(&ReflectionProbeUniform::global_sky()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        Self {
            ibl_irradiance_view: black_cube,
            ibl_prefiltered_view: black_cube_prefilter,
            ibl_brdf_lut_view: brdf_lut,
            ibl_sampler,
            gtao_view: gtao,
            ssr_view: ssr,
            screen_sampler,
            sky_lut_fallback_view,
            sky_lut_sampler,
            sky_trans_sampler,
            global_probe_buffer,
        }
    }
}

fn create_1x1_2d_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> wgpu::TextureView {
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &rgba,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_1x1_cube_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: [u8; 4],
) -> wgpu::TextureView {
    let mut cube_bytes = [0u8; 24];
    for face in cube_bytes.as_chunks_mut::<4>().0 {
        face.copy_from_slice(&rgba);
    }
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &cube_bytes,
    );
    tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    })
}