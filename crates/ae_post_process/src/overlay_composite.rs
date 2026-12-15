// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Post-tonemap hardware-MSAA overlay render and premultiplied-alpha composite pass.
//!
//! Draws unlit editor overlays (`GizmoRenderer`, `BillboardSystem`) into an isolated multisampled
//! off-screen attachment matching the swapchain surface format, resolves subpixels on GPU, and
//! composites onto `target_view` without incurring HDR bloom or tonemapping distortion.

use crate::targets::{create_target_view, sanitize_msaa_samples};

/// Manages optional hardware MSAA intermediate targets and premultiplied-alpha compositing for
/// post-tonemap editor overlays (`Pass 3` in 3D, post-sprite in 2D).
///
/// When `msaa_samples <= 1`, intermediate attachments are omitted/released and overlays draw directly
/// onto `target_view` with zero extra GPU passes or VRAM overhead.
pub struct MsaaOverlayPass {
    surface_format: wgpu::TextureFormat,
    msaa_samples: u32,
    width: u32,
    height: u32,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    composite_pipeline: wgpu::RenderPipeline,
    msaa_view: Option<wgpu::TextureView>,
    resolve_view: Option<wgpu::TextureView>,
    composite_bind_group: Option<wgpu::BindGroup>,
}

impl MsaaOverlayPass {
    /// Allocates sampler, bind group layout, and premultiplied-alpha composite pipeline for `surface_format`.
    ///
    /// Off-screen MSAA and resolve textures are allocated lazily on first execution when
    /// `msaa_samples > 1`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("MSAA Overlay Composite BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
            ],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("MSAA Overlay Composite Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let shader =
            device.create_shader_module(wgpu::include_wgsl!("./shaders/overlay_composite.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("MSAA Overlay Composite Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("MSAA Overlay Composite Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            surface_format,
            msaa_samples: sanitize_msaa_samples(msaa_samples),
            width: 0,
            height: 0,
            bind_group_layout,
            sampler,
            composite_pipeline,
            msaa_view: None,
            resolve_view: None,
            composite_bind_group: None,
        }
    }

    /// Returns the sanitized MSAA sample count currently configured for overlay rendering.
    #[must_use]
    pub const fn msaa_samples(&self) -> u32 {
        self.msaa_samples
    }

    /// Ensures off-screen MSAA and resolve textures match `(width, height, msaa_samples)`.
    ///
    /// Releases intermediate textures cleanly whenever `msaa_samples <= 1` or target extents collapse.
    pub fn ensure_targets(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        msaa_samples: u32,
    ) {
        let samples = sanitize_msaa_samples(msaa_samples);
        if samples <= 1 || width == 0 || height == 0 {
            self.msaa_samples = samples;
            self.width = 0;
            self.height = 0;
            self.msaa_view = None;
            self.resolve_view = None;
            self.composite_bind_group = None;
            return;
        }

        if self.msaa_view.is_some()
            && self.msaa_samples == samples
            && self.width == width
            && self.height == height
        {
            return;
        }

        let msaa_view = create_target_view(
            device,
            width,
            height,
            self.surface_format,
            samples,
            "Editor Overlay MSAA Target",
        );
        let resolve_view = create_target_view(
            device,
            width,
            height,
            self.surface_format,
            1,
            "Editor Overlay Resolve Target",
        );
        let composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("MSAA Overlay Composite Bind Group"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolve_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });

        self.msaa_samples = samples;
        self.width = width;
        self.height = height;
        self.msaa_view = Some(msaa_view);
        self.resolve_view = Some(resolve_view);
        self.composite_bind_group = Some(composite_bind_group);
    }

    /// Begins the editor overlay render pass after [`Self::ensure_targets`] has configured targets.
    ///
    /// Returns a `wgpu::RenderPass` targeting the MSAA attachment with `resolve_target` when
    /// `msaa_samples > 1`, or targeting `target_view` directly when single-sample. Call
    /// [`Self::composite_if_needed`] after dropping the returned pass to blend the resolved MSAA
    /// overlay onto `target_view`.
    #[must_use]
    pub fn begin_overlay_pass<'a>(
        &'a self,
        encoder: &'a mut wgpu::CommandEncoder,
        target_view: &'a wgpu::TextureView,
    ) -> wgpu::RenderPass<'a> {
        if self.msaa_samples > 1
            && let (Some(msaa_view), Some(resolve_view)) = (&self.msaa_view, &self.resolve_view)
        {
            return encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Editor Overlay MSAA Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: msaa_view,
                    resolve_target: Some(resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Editor Overlay Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// Composites the hardware-resolved MSAA overlay texture onto `target_view` using
    /// premultiplied-alpha blending when `msaa_samples > 1`.
    ///
    /// No-op when `msaa_samples <= 1` because overlays rendered directly onto `target_view`.
    pub fn composite_if_needed(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
    ) {
        if self.msaa_samples <= 1 {
            return;
        }
        let Some(composite_bg) = &self.composite_bind_group else {
            return;
        };

        let mut composite_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Editor Overlay Composite Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        composite_pass.set_pipeline(&self.composite_pipeline);
        composite_pass.set_bind_group(0, composite_bg, &[]);
        composite_pass.draw(0..3, 0..1);
    }
}
