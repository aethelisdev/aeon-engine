// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared GPU cubemap sky capture, diffuse irradiance, and GGX specular prefilter pipelines.

use super::types::{
    CubeDownsampleUniform, CubeFaceUniform, CubePrefilterUniform, IRRADIANCE_SIZE,
    PREFILTER_MIP_COUNT, PREFILTER_SIZE,
};
use wgpu::util::DeviceExt;

const IBL_SKY_CAPTURE_SHADER_SOURCE: &str = concat!(
    include_str!("../shaders/atmosphere_common.wgsl"),
    "\n",
    include_str!("../shaders/ibl_sky_capture.wgsl"),
);

/// Number of cubemap mip levels downsampled prior to GGX prefilter importance sampling (`128 -> 4`).
pub const ENV_CUBEMAP_MIPS: u32 = 6;

/// Allocated `Rgba16Float` cubemap texture pairing its 6-layer cube `view` with individual 2D face views.
pub struct CubemapTarget {
    /// Whole-cubemap `TextureViewDimension::Cube` sampled by convolution and scene shaders.
    pub cube_view: wgpu::TextureView,
    /// Isolated single-mip cubemap views used during box-filter mipmap downsampling (`[mip]`).
    pub mip_cube_views: Vec<wgpu::TextureView>,
    /// Per-face, per-mip 2D `RENDER_ATTACHMENT` views `[mip][face]`.
    pub mip_face_views: Vec<[wgpu::TextureView; 6]>,
    /// Edge resolution at mip 0 in pixels.
    pub size: u32,
}

impl CubemapTarget {
    /// Allocates an `Rgba16Float` cubemap with `mip_level_count` mip levels on `device`.
    #[must_use]
    pub fn new(device: &wgpu::Device, label: &str, size: u32, mip_level_count: u32) -> Self {
        let safe_size = size.max(1);
        let safe_mips = mip_level_count.max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: safe_size,
                height: safe_size,
                depth_or_array_layers: 6,
            },
            mip_level_count: safe_mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let cube_view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            mip_level_count: Some(safe_mips),
            ..Default::default()
        });
        let mip_cube_views = (0..safe_mips)
            .map(|mip| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::Cube),
                    base_mip_level: mip,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let mip_face_views = (0..safe_mips)
            .map(|mip| {
                std::array::from_fn(|face| {
                    texture.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_mip_level: mip,
                        mip_level_count: Some(1),
                        base_array_layer: face as u32,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
            })
            .collect();
        Self {
            cube_view,
            mip_cube_views,
            mip_face_views,
            size: safe_size,
        }
    }
}

/// Reusable GPU IBL precomputation pipelines shared between the global sky IBL and local
/// reflection probes (`Downsample`, `Irradiance`, and 5-mip GGX `Prefilter`).
pub struct IblConvolver {
    sky_capture_pipeline: wgpu::RenderPipeline,
    downsample_pipeline: wgpu::RenderPipeline,
    irradiance_pipeline: wgpu::RenderPipeline,
    prefilter_pipeline: wgpu::RenderPipeline,
    cube_sampler: wgpu::Sampler,
    env_input_bgl: wgpu::BindGroupLayout,
    face_bind_groups: [wgpu::BindGroup; 6],
    downsample_bind_groups: Vec<[wgpu::BindGroup; 6]>,
    prefilter_bind_groups: Vec<[wgpu::BindGroup; 6]>,
}

impl IblConvolver {
    /// Compiles sky-capture, irradiance, and GGX prefilter pipelines on `device`.
    #[must_use]
    pub fn new(device: &wgpu::Device, sky_bgl: &wgpu::BindGroupLayout) -> Self {
        let cube_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("IBL Convolve Env Cube Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let env_input_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("IBL Convolve Env Input BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let face_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("IBL Cube Face Uniform BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let face_bind_groups = std::array::from_fn(|face| {
            let uniform = CubeFaceUniform {
                face_index: face as u32,
                ..CubeFaceUniform::default()
            };
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("IBL Cube Face Uniform Buffer"),
                contents: bytemuck::bytes_of(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("IBL Cube Face BindGroup"),
                layout: &face_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf.as_entire_binding(),
                }],
            })
        });

        let prefilter_bind_groups = (0..PREFILTER_MIP_COUNT)
            .map(|mip| {
                let roughness = mip as f32 / (PREFILTER_MIP_COUNT - 1) as f32;
                std::array::from_fn(|face| {
                    let uniform = CubePrefilterUniform {
                        face_index: face as u32,
                        roughness,
                        env_resolution: PREFILTER_SIZE as f32,
                        max_env_mip: (ENV_CUBEMAP_MIPS - 2) as f32,
                    };
                    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("IBL Prefilter Uniform Buffer"),
                        contents: bytemuck::bytes_of(&uniform),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("IBL Prefilter BindGroup"),
                        layout: &face_bgl,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buf.as_entire_binding(),
                        }],
                    })
                })
            })
            .collect();

        let downsample_bind_groups = (0..(ENV_CUBEMAP_MIPS - 1))
            .map(|step| {
                let src_res = (PREFILTER_SIZE >> step).max(4) as f32;
                let texel_delta = 1.0 / src_res;
                std::array::from_fn(|face| {
                    let uniform = CubeDownsampleUniform {
                        face_index: face as u32,
                        texel_delta,
                        _pad0: 0.0,
                        _pad1: 0.0,
                    };
                    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("IBL Downsample Uniform Buffer"),
                        contents: bytemuck::bytes_of(&uniform),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("IBL Downsample BindGroup"),
                        layout: &face_bgl,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buf.as_entire_binding(),
                        }],
                    })
                })
            })
            .collect();

        let sky_capture_pipeline = create_fullscreen_cube_pipeline(
            device,
            "IBL Sky Capture Pipeline",
            &[sky_bgl, &face_bgl],
            &device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("IBL Sky Capture LUT Shader"),
                source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
                    IBL_SKY_CAPTURE_SHADER_SOURCE,
                )),
            }),
        );
        let downsample_pipeline = create_fullscreen_cube_pipeline(
            device,
            "IBL Cubemap Downsample Pipeline",
            &[&env_input_bgl, &face_bgl],
            &device
                .create_shader_module(wgpu::include_wgsl!("../shaders/ibl_cube_downsample.wgsl")),
        );
        let irradiance_pipeline = create_fullscreen_cube_pipeline(
            device,
            "IBL Irradiance Pipeline",
            &[&env_input_bgl, &face_bgl],
            &device.create_shader_module(wgpu::include_wgsl!("../shaders/ibl_irradiance.wgsl")),
        );
        let prefilter_pipeline = create_fullscreen_cube_pipeline(
            device,
            "IBL Prefilter Pipeline",
            &[&env_input_bgl, &face_bgl],
            &device.create_shader_module(wgpu::include_wgsl!("../shaders/ibl_prefilter.wgsl")),
        );

        Self {
            sky_capture_pipeline,
            downsample_pipeline,
            irradiance_pipeline,
            prefilter_pipeline,
            cube_sampler,
            env_input_bgl,
            face_bind_groups,
            downsample_bind_groups,
            prefilter_bind_groups,
        }
    }

    /// Captures procedural `sky_bind_group` radiance into all 6 faces of `target_env`.
    pub fn capture_sky_cubemap(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        sky_bind_group: &wgpu::BindGroup,
        target_env: &CubemapTarget,
    ) {
        for (face, face_bg) in self.face_bind_groups.iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("IBL Sky Capture Face Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_env.mip_face_views[0][face],
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.sky_capture_pipeline);
            pass.set_bind_group(0, sky_bind_group, &[]);
            pass.set_bind_group(1, face_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Downsamples `source_env` mip chain (mips `1..N`), then convolves it into diffuse
    /// `irradiance_target` (`32x32x6`) and 5-mip GGX `prefilter_target` (`128x128x6x5`).
    /// Works identically for sky IBL and local reflection probes.
    pub fn convolve_cubemap(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source_env: &CubemapTarget,
        irradiance_target: &CubemapTarget,
        prefilter_target: &CubemapTarget,
    ) {
        let env_mips = source_env
            .mip_cube_views
            .len()
            .min(self.downsample_bind_groups.len() + 1);
        for dst_mip in 1..env_mips {
            let src_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("IBL Downsample Source Mip BindGroup"),
                layout: &self.env_input_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(
                            &source_env.mip_cube_views[dst_mip - 1],
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.cube_sampler),
                    },
                ],
            });
            for (face, dst_view) in source_env.mip_face_views[dst_mip].iter().enumerate() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("IBL Env Mip Downsample Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: dst_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.downsample_pipeline);
                pass.set_bind_group(0, &src_bg, &[]);
                pass.set_bind_group(1, &self.downsample_bind_groups[dst_mip - 1][face], &[]);
                pass.draw(0..3, 0..1);
            }
        }

        let env_input_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("IBL Convolve Env Input BindGroup"),
            layout: &self.env_input_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source_env.cube_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.cube_sampler),
                },
            ],
        });

        for (face, face_bg) in self.face_bind_groups.iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("IBL Irradiance Face Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &irradiance_target.mip_face_views[0][face],
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.irradiance_pipeline);
            pass.set_bind_group(0, &env_input_bg, &[]);
            pass.set_bind_group(1, face_bg, &[]);
            pass.draw(0..3, 0..1);
        }

        let mip_count = prefilter_target
            .mip_face_views
            .len()
            .min(self.prefilter_bind_groups.len());
        for (mip, face_views) in prefilter_target
            .mip_face_views
            .iter()
            .take(mip_count)
            .enumerate()
        {
            for (face, view) in face_views.iter().enumerate() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("IBL Prefilter Mip Face Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.prefilter_pipeline);
                pass.set_bind_group(0, &env_input_bg, &[]);
                pass.set_bind_group(1, &self.prefilter_bind_groups[mip][face], &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// Allocates standard `(env, irradiance, prefilter)` targets matching engine cubemap specs.
    #[must_use]
    pub fn allocate_probe_targets(
        device: &wgpu::Device,
        env_size: u32,
        label_prefix: &str,
    ) -> (CubemapTarget, CubemapTarget, CubemapTarget) {
        let env_mips = env_size
            .ilog2()
            .saturating_sub(1)
            .clamp(1, ENV_CUBEMAP_MIPS);
        let env = CubemapTarget::new(device, &format!("{label_prefix} Env"), env_size, env_mips);
        let irr = CubemapTarget::new(
            device,
            &format!("{label_prefix} Irradiance"),
            IRRADIANCE_SIZE,
            1,
        );
        let pre = CubemapTarget::new(
            device,
            &format!("{label_prefix} Prefilter"),
            PREFILTER_SIZE,
            PREFILTER_MIP_COUNT,
        );
        (env, irr, pre)
    }
}

fn create_fullscreen_cube_pipeline(
    device: &wgpu::Device,
    label: &str,
    layouts: &[&wgpu::BindGroupLayout],
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    let bgl_opts: Vec<Option<&wgpu::BindGroupLayout>> = layouts.iter().copied().map(Some).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &bgl_opts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}
