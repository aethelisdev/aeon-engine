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
    synced_version: u64,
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
            synced_version: 0,
        })
    }

    /// Rebuilds the bindless descriptor array from `textures` only when `textures.version()` changed.
    pub(crate) fn sync_from_registry(
        &mut self,
        device: &wgpu::Device,
        textures: &crate::unified_renderer::texture_registry::UiTextureRegistry,
    ) {
        if self.bind_group.is_some() && self.synced_version == textures.version() {
            return;
        }
        let mut views = Vec::with_capacity(textures.slot_count());
        textures.collect_views(&mut views);
        let _ = self.update_views(device, &views, textures.white_view());
        self.synced_version = textures.version();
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

/// Expands `base_uniforms` into per-`(uniform_index, texture_index)` entries stamping
/// `hdr_params[2] = texture_index` so bindless shaders index the texture array from uniform
/// control flow (zero `NON_UNIFORM_INDEXING` requirement).
pub(crate) fn expand_bindless_uniforms(
    batches: &[crate::unified_renderer::pass_plan::UiDrawBatch],
    base_uniforms: &[crate::unified_renderer::pipeline::UiPassUniforms],
    out_uniforms: &mut Vec<crate::unified_renderer::pipeline::UiPassUniforms>,
    out_batch_indices: &mut Vec<u32>,
) {
    out_uniforms.clear();
    out_batch_indices.clear();
    let mut cache = std::collections::HashMap::<(u32, u32), u32>::new();
    for batch in batches {
        let key = (batch.uniform_index, batch.texture_index);
        let idx = *cache.entry(key).or_insert_with(|| {
            let mut u = base_uniforms
                .get(batch.uniform_index as usize)
                .copied()
                .unwrap_or_else(|| base_uniforms[0]);
            u.hdr_params[2] = batch.texture_index as f32;
            let id = out_uniforms.len() as u32;
            out_uniforms.push(u);
            id
        });
        out_batch_indices.push(idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unified_renderer::mask_stack::UiStencilBatchOp;
    use crate::unified_renderer::pass_plan::UiDrawBatch;
    use crate::unified_renderer::pipeline::UiPassUniforms;

    #[test]
    fn expand_bindless_uniforms_stamps_texture_slot_and_coalesces_pairs() {
        let base = vec![UiPassUniforms {
            view_proj: [[0.0; 4]; 4],
            mask_inv_row0: [[0.0; 4]; 4],
            mask_inv_row1: [[0.0; 4]; 4],
            mask_shape: [[0.0; 4]; 4],
            mask_meta: [0.0; 4],
            gamut_row0: [1.0, 0.0, 0.0, 0.0],
            gamut_row1: [0.0, 1.0, 0.0, 0.0],
            gamut_row2: [0.0, 0.0, 1.0, 0.0],
            hdr_params: [1.0, 0.0, 0.0, 0.0],
        }];
        let make_batch = |tex: u32| UiDrawBatch {
            canvas_index: 0,
            texture_index: tex,
            uniform_index: 0,
            stencil_op: UiStencilBatchOp::None,
            backdrop_capture_id: None,
            scissor_rect: None,
            index_start: 0,
            index_count: 6,
        };
        let batches = vec![make_batch(1), make_batch(4), make_batch(1)];
        let mut uniforms = Vec::new();
        let mut indices = Vec::new();
        expand_bindless_uniforms(&batches, &base, &mut uniforms, &mut indices);
        assert_eq!(uniforms.len(), 2);
        assert_eq!(indices, vec![0, 1, 0]);
        assert!((uniforms[0].hdr_params[2] - 1.0).abs() < 1e-6);
        assert!((uniforms[1].hdr_params[2] - 4.0).abs() < 1e-6);
    }

    #[test]
    fn bindless_pool_matches_device_feature_and_falls_back_cleanly() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Some(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .ok()
        else {
            return;
        };
        let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        else {
            return;
        };
        let pool = UiBindlessTexturePool::try_new(&device);
        assert_eq!(pool.is_some(), supports_bindless_textures(&device));
        let renderer = crate::UnifiedUiRenderer::new(&device, &queue);
        assert_eq!(
            renderer.is_bindless_active(),
            supports_bindless_textures(&device)
        );
    }
}
