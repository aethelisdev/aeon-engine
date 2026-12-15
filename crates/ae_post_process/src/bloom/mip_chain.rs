// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Progressive half-resolution HDR mip pyramid (`1/2 -> 1/64`) and zero-allocation GPU pass encoders.

use super::pipelines::BloomPipelines;
use crate::targets::{MAX_BLOOM_MIPS, compute_bloom_mip_dimensions, create_target_view};

struct BloomMipLevel {
    render_view: wgpu::TextureView,
    sample_bind_group: wgpu::BindGroup,
}

/// Pre-allocated hierarchy of progressively halved HDR render targets for bloom filtering.
///
/// Owns per-level `TextureView` targets and pre-bound `@group(0)` sampler descriptors so
/// per-frame execution performs zero heap or WGPU descriptor allocations.
pub(crate) struct BloomMipChain {
    levels: Vec<BloomMipLevel>,
}

impl BloomMipChain {
    /// Allocates the bloom mip pyramid matching `(width, height)` in `hdr_format`.
    pub fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        hdr_format: wgpu::TextureFormat,
        bind_group_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> Self {
        let mut chain = Self {
            levels: Vec::with_capacity(MAX_BLOOM_MIPS),
        };
        chain.rebuild(
            device,
            width,
            height,
            hdr_format,
            bind_group_layout,
            sampler,
        );
        chain
    }

    /// Reallocates all mip textures/bind groups after surface or viewport dimension changes.
    pub fn rebuild(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        hdr_format: wgpu::TextureFormat,
        bind_group_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) {
        self.levels.clear();
        let dims = compute_bloom_mip_dimensions(width, height, MAX_BLOOM_MIPS);
        for (idx, [mw, mh]) in dims.into_iter().enumerate() {
            let label = format!("Bloom Mip {idx} ({mw}x{mh})");
            let view = create_target_view(device, mw, mh, hdr_format, 1, &label);
            let sample_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Bloom Mip Bind Group"),
                layout: bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            });
            self.levels.push(BloomMipLevel {
                render_view: view,
                sample_bind_group,
            });
        }
    }

    /// Returns the number of allocated pyramid levels (`>= 1`).
    #[must_use]
    #[inline]
    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// Returns the `@group(0)` bind group sampling the highest-resolution accumulated bloom level (`Mip[0]`).
    #[inline]
    pub fn top_sample_bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.levels.first().map(|lvl| &lvl.sample_bind_group)
    }

    /// Encodes the full prefilter -> downsample -> additive tent-upsample bloom pyramid.
    pub fn encode_pyramid(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipelines: &BloomPipelines,
        scene_bind_group: &wgpu::BindGroup,
        params_bind_group: &wgpu::BindGroup,
    ) {
        let Some(first) = self.levels.first() else {
            return;
        };

        // 1. Prefilter + Karis Average: Scene TX -> Mip[0] (1/2 resolution)
        encode_fullscreen_pass(
            encoder,
            &first.render_view,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            &pipelines.prefilter,
            &[scene_bind_group, params_bind_group],
        );

        // 2. Progressive 13-tap Downsample: Mip[i-1] -> Mip[i]
        for idx in 1..self.levels.len() {
            encode_fullscreen_pass(
                encoder,
                &self.levels[idx].render_view,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                &pipelines.downsample,
                &[&self.levels[idx - 1].sample_bind_group],
            );
        }

        // 3. Progressive 3x3 Tent Upsample (Hardware Additive One+One): Mip[i] -> Mip[i-1]
        for idx in (1..self.levels.len()).rev() {
            encode_fullscreen_pass(
                encoder,
                &self.levels[idx - 1].render_view,
                wgpu::LoadOp::Load,
                &pipelines.upsample,
                &[&self.levels[idx].sample_bind_group, params_bind_group],
            );
        }
    }
}

pub(crate) fn encode_fullscreen_pass(
    encoder: &mut wgpu::CommandEncoder,
    target_view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    pipeline: &wgpu::RenderPipeline,
    bind_groups: &[&wgpu::BindGroup],
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target_view,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    for (slot, bg) in bind_groups.iter().enumerate() {
        pass.set_bind_group(slot as u32, *bg, &[]);
    }
    pass.draw(0..6, 0..1);
}
