// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU compute raymarching + bilateral upsampling orchestrator for Stage 6 volumetric fog.
//!
//! Allocates half-resolution `Rgba16Float` targets strictly while `VolumetricConfig::is_active()`
//! holds, and composites `inscatter + scene * transmittance` via ROP hardware blending onto the
//! single-sample HDR `Scene TX` buffer immediately after MSAA resolve (`0` copy textures).

use super::config::{
    VolumetricConfig, VolumetricLightInputs, VolumetricUniform, compute_volumetric_extent,
};
use std::borrow::Cow;
use wgpu::util::DeviceExt;

const WORKGROUP_SIZE: u32 = 8;

struct VolumetricResources {
    full_width: u32,
    full_height: u32,
    half_width: u32,
    half_height: u32,
    vol_view: wgpu::TextureView,
    compute_bg: Option<wgpu::BindGroup>,
    upsample_bg: Option<wgpu::BindGroup>,
    bound_prepass_gen: u64,
}

/// Descriptor grouping viewport extents, Z-prepass, and CSM resources for [`VolumetricFogPass::sync_targets`].
pub struct VolumetricSyncParams<'a> {
    pub full_width: u32,
    pub full_height: u32,
    pub config: VolumetricConfig,
    pub prepass_gen: u64,
    pub prepass_depth_view: Option<&'a wgpu::TextureView>,
    pub shadow_array_view: &'a wgpu::TextureView,
    pub shadow_sampler: &'a wgpu::Sampler,
}

/// Manages Stage 6 volumetric fog compute raymarching and depth-weighted bilateral upsampling.
pub struct VolumetricFogPass {
    uniform_buffer: wgpu::Buffer,
    compute_bgl: wgpu::BindGroupLayout,
    compute_pipeline: wgpu::ComputePipeline,
    upsample_bgl: wgpu::BindGroupLayout,
    upsample_pipeline: wgpu::RenderPipeline,
    scene_format: wgpu::TextureFormat,
    resources: Option<VolumetricResources>,
    last_uploaded_uniform: Option<VolumetricUniform>,
}

fn create_upsample_pipeline(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    scene_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Volumetric Bilateral Upsample Shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
            "../shaders/volumetric_upsample.wgsl"
        ))),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Volumetric Bilateral Upsample Layout"),
        bind_group_layouts: &[Some(bgl)],
        immediate_size: 0,
    });
    // Hardware blend: `out = src.rgb * 1 + dst.rgb * src.a` -> `inscatter + scene * transmittance`.
    let blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Volumetric Bilateral Upsample Pipeline"),
        layout: Some(&layout),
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
                format: scene_format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl VolumetricFogPass {
    /// Initializes compute raymarch and bilateral upsample pipelines without allocating targets.
    #[must_use]
    pub fn new(device: &wgpu::Device, scene_format: wgpu::TextureFormat) -> Self {
        let zero_u: VolumetricUniform = bytemuck::Zeroable::zeroed();
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Volumetric Fog Uniform Buffer"),
            contents: bytemuck::bytes_of(&zero_u),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let compute_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Volumetric Raymarch BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Depth,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        sample_type: wgpu::TextureSampleType::Depth,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Volumetric Fog Raymarch Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "../shaders/volumetric_fog.wgsl"
            ))),
        });
        let compute_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Volumetric Raymarch Pipeline Layout"),
            bind_group_layouts: &[Some(&compute_bgl)],
            immediate_size: 0,
        });
        let compute_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Volumetric Fog Raymarch"),
            layout: Some(&compute_layout),
            module: &compute_shader,
            entry_point: Some("cs_volumetric_fog"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let upsample_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Volumetric Bilateral Upsample BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Depth,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
            ],
        });
        let upsample_pipeline = create_upsample_pipeline(device, &upsample_bgl, scene_format);

        Self {
            uniform_buffer,
            compute_bgl,
            compute_pipeline,
            upsample_bgl,
            upsample_pipeline,
            scene_format,
            resources: None,
            last_uploaded_uniform: None,
        }
    }

    /// Rebuilds the upsample render pipeline when `scene_format` changes across surface resize.
    pub fn ensure_scene_format(
        &mut self,
        device: &wgpu::Device,
        scene_format: wgpu::TextureFormat,
    ) {
        if self.scene_format != scene_format {
            self.scene_format = scene_format;
            self.upsample_pipeline =
                create_upsample_pipeline(device, &self.upsample_bgl, scene_format);
        }
    }

    /// Returns `true` while half-resolution volumetric buffers are allocated.
    #[inline]
    #[must_use]
    pub const fn has_targets(&self) -> bool {
        self.resources.is_some()
    }

    /// Invalidates cached bind groups whenever Z-prepass or shadow array views are rebuilt.
    #[inline]
    pub fn invalidate_bindings(&mut self) {
        if let Some(ref mut res) = self.resources {
            res.compute_bg = None;
            res.upsample_bg = None;
        }
    }

    /// Synchronizes half-resolution target allocation and pre-built bind groups.
    pub fn sync_targets(&mut self, device: &wgpu::Device, params: VolumetricSyncParams<'_>) {
        if !params.config.is_active() {
            self.resources = None;
            return;
        }
        let Some(depth_view) = params.prepass_depth_view else {
            self.resources = None;
            return;
        };

        let fw = params.full_width.max(1);
        let fh = params.full_height.max(1);
        let (hw, hh) = compute_volumetric_extent(fw, fh);

        let needs_alloc = self
            .resources
            .as_ref()
            .is_none_or(|r| r.full_width != fw || r.full_height != fh);

        if needs_alloc {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Volumetric Fog Half-Res Target"),
                size: wgpu::Extent3d {
                    width: hw,
                    height: hh,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            });
            let vol_view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.resources = Some(VolumetricResources {
                full_width: fw,
                full_height: fh,
                half_width: hw,
                half_height: hh,
                vol_view,
                compute_bg: None,
                upsample_bg: None,
                bound_prepass_gen: u64::MAX,
            });
        }

        let Some(ref mut res) = self.resources else {
            return;
        };
        if res.compute_bg.is_none() || res.bound_prepass_gen != params.prepass_gen {
            res.compute_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Volumetric Raymarch BG"),
                layout: &self.compute_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(params.shadow_array_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(params.shadow_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&res.vol_view),
                    },
                ],
            }));
            res.upsample_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Volumetric Bilateral Upsample BG"),
                layout: &self.upsample_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&res.vol_view),
                    },
                ],
            }));
            res.bound_prepass_gen = params.prepass_gen;
        }
    }

    /// Encodes half-resolution volumetric raymarching and full-resolution bilateral upsampling
    /// onto the resolved single-sample HDR `scene_view` immediately prior to Bloom.
    pub fn execute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        scene_view: &wgpu::TextureView,
        inputs: &VolumetricLightInputs,
        config: VolumetricConfig,
    ) -> u32 {
        let Some(ref res) = self.resources else {
            return 0;
        };
        let (Some(compute_bg), Some(upsample_bg)) = (&res.compute_bg, &res.upsample_bg) else {
            return 0;
        };
        if !config.is_active() {
            return 0;
        }

        let uniform = VolumetricUniform::build(inputs, (res.full_width, res.full_height), config);
        if self.last_uploaded_uniform.as_ref() != Some(&uniform) {
            queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
            self.last_uploaded_uniform = Some(uniform);
        }

        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Volumetric Fog Half-Res Raymarch"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.compute_pipeline);
            cpass.set_bind_group(0, compute_bg, &[]);
            cpass.dispatch_workgroups(
                res.half_width.div_ceil(WORKGROUP_SIZE),
                res.half_height.div_ceil(WORKGROUP_SIZE),
                1,
            );
        }

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Volumetric Bilateral Upsample Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scene_view,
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
            rpass.set_pipeline(&self.upsample_pipeline);
            rpass.set_bind_group(0, upsample_bg, &[]);
            rpass.draw(0..3, 0..1);
        }
        1
    }
}
