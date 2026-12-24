// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Optional `TEXTURE_BINDING_ARRAY` bindless texture descriptor pool gated strictly on
//! [`supports_bindless_textures`](crate::unified_renderer::pipeline::supports_bindless_textures). Devices without
//! `TEXTURE_BINDING_ARRAY` transparently fall back to CPU batch coalescing.

use crate::unified_renderer::pipeline::supports_bindless_textures;
use std::num::NonZeroU32;

/// Maximum texture views bound in a single bindless array descriptor when supported by the GPU.
pub const MAX_BINDLESS_UI_TEXTURES: u32 = 128;

/// Optional GPU bindless texture array layout and active bind group.
pub struct UiBindlessTexturePool {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bind_group: Option<wgpu::BindGroup>,
    bound_count: u32,
}

impl UiBindlessTexturePool {
    /// Returns `Some(pool)` when `device` supports `wgpu::Features::TEXTURE_BINDING_ARRAY`, or
    /// `None` so the renderer uses the CPU `coalesce_draw_batches_into` fallback.
    #[must_use]
    pub fn try_new(device: &wgpu::Device) -> Option<Self> {
        if !supports_bindless_textures(device) {
            return None;
        }
        let max_count = NonZeroU32::new(MAX_BINDLESS_UI_TEXTURES)?;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ae_ui_bindless_textures_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: Some(max_count),
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ae_ui_bindless_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Some(Self {
            layout,
            sampler,
            bind_group: None,
            bound_count: 0,
        })
    }

    /// Rebuilds the bindless descriptor array from `views` (clamped to [`MAX_BINDLESS_UI_TEXTURES`],
    /// padded with `fallback` when shorter than the declared array count).
    ///
    /// Returns the number of distinct texture views actively mapped.
    pub fn update_views<'a>(
        &mut self,
        device: &wgpu::Device,
        views: &[&'a wgpu::TextureView],
        fallback: &'a wgpu::TextureView,
    ) -> u32 {
        let cap = MAX_BINDLESS_UI_TEXTURES as usize;
        let mut padded: Vec<&wgpu::TextureView> = Vec::with_capacity(cap);
        let active = views.len().min(cap);
        padded.extend_from_slice(&views[..active]);
        padded.resize(cap, fallback);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ae_ui_bindless_textures_bg"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureViewArray(&padded),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.bind_group = Some(bind_group);
        self.bound_count = active as u32;
        self.bound_count
    }

    /// Borrows the bindless [`wgpu::BindGroupLayout`].
    #[must_use]
    pub const fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Borrows the currently compiled bindless [`wgpu::BindGroup`], if populated.
    #[must_use]
    pub const fn bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.bind_group.as_ref()
    }

    /// Returns the number of distinct textures currently bound inside the descriptor array.
    #[must_use]
    pub const fn bound_count(&self) -> u32 {
        self.bound_count
    }
}
