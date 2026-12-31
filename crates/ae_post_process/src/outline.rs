// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Screen-space selection silhouette outline pipeline, GPU targets, and mask pass recorder.

use wgpu::util::DeviceExt;

/// Outline uniforms passed into `outline_composite.wgsl` (`48`-byte WebGPU alignment).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct OutlineUniforms {
    /// Target viewport width and height in pixels.
    pub viewport_size: [f32; 2],
    /// Explicit 16-byte WebGPU uniform padding.
    pub _padding: [f32; 2],
    /// Primary selection silhouette RGBA color.
    pub primary_color: [f32; 4],
    /// Secondary selection silhouette RGBA color.
    pub secondary_color: [f32; 4],
}

impl Default for OutlineUniforms {
    fn default() -> Self {
        Self {
            viewport_size: [1280.0, 720.0],
            _padding: [0.0, 0.0],
            primary_color: [1.0, 0.82, 0.15, 1.0],
            secondary_color: [1.0, 0.50, 0.05, 0.95],
        }
    }
}

/// Zero-allocation pass recorder allowing callers to submit mesh geometries into the selection mask pass
/// without coupling `ae_post_process` to scene/asset storage types.
pub struct OutlineMaskPassRecorder<'a, 'enc> {
    pass: wgpu::RenderPass<'enc>,
    device: &'a wgpu::Device,
}

impl<'a, 'enc> OutlineMaskPassRecorder<'a, 'enc> {
    /// Draws a non-indexed vertex buffer for one selected entity instance (`80`-byte instance payload).
    pub fn draw_vertices(
        &mut self,
        vertex_buffer: &'a wgpu::Buffer,
        vertex_count: u32,
        instance_bytes: &[u8],
    ) {
        let single_inst_buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Selected Single Instance Buffer"),
                contents: instance_bytes,
                usage: wgpu::BufferUsages::VERTEX,
            });
        self.pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        self.pass.set_vertex_buffer(1, single_inst_buf.slice(..));
        self.pass.draw(0..vertex_count, 0..1);
    }

    /// Draws an indexed vertex buffer (`Uint32` indices) for one selected model instance.
    pub fn draw_indexed(
        &mut self,
        vertex_buffer: &'a wgpu::Buffer,
        index_buffer: &'a wgpu::Buffer,
        index_count: u32,
        instance_bytes: &[u8],
    ) {
        let single_inst_buf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Selected Model Instance Buffer"),
                contents: instance_bytes,
                usage: wgpu::BufferUsages::VERTEX,
            });
        self.pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        self.pass.set_vertex_buffer(1, single_inst_buf.slice(..));
        self.pass
            .set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        self.pass.draw_indexed(0..index_count, 0, 0..1);
    }
}

/// Selection outline rendering system managing off-screen `Rg16Float` silhouette mask
/// generation and 16-tap anti-aliased edge composite passes.
pub struct SelectionOutlinePass {
    pub mask_pipeline: wgpu::RenderPipeline,
    pub composite_pipeline: wgpu::RenderPipeline,
    pub outline_bind_group_layout: wgpu::BindGroupLayout,
    pub outline_uniform_buffer: wgpu::Buffer,
    pub mask_sampler: wgpu::Sampler,
    pub mask_texture: Option<wgpu::Texture>,
    pub mask_view: Option<wgpu::TextureView>,
    pub mask_depth_texture: Option<wgpu::Texture>,
    pub mask_depth_view: Option<wgpu::TextureView>,
    pub composite_bind_group: Option<wgpu::BindGroup>,
    pub width: u32,
    pub height: u32,
}

impl SelectionOutlinePass {
    /// Creates a `SelectionOutlinePass` using caller-supplied mesh and instance vertex layouts.
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        camera_bgl: &wgpu::BindGroupLayout,
        mesh_vertex_layout: wgpu::VertexBufferLayout<'_>,
        instance_vertex_layout: wgpu::VertexBufferLayout<'_>,
    ) -> Self {
        let outline_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Selection Outline Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let (mask_pipeline, composite_pipeline) = create_outline_pipelines(
            device,
            surface_format,
            camera_bgl,
            &outline_bind_group_layout,
            mesh_vertex_layout,
            instance_vertex_layout,
        );

        let initial_uniforms = OutlineUniforms::default();
        let outline_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Outline Uniform Buffer"),
            contents: bytemuck::cast_slice(&[initial_uniforms]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let mask_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Selection Mask Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        Self {
            mask_pipeline,
            composite_pipeline,
            outline_bind_group_layout,
            outline_uniform_buffer,
            mask_sampler,
            mask_texture: None,
            mask_view: None,
            mask_depth_texture: None,
            mask_depth_view: None,
            composite_bind_group: None,
            width: 0,
            height: 0,
        }
    }

    /// Resizes selection mask targets and updates composite uniform dimensions.
    pub fn resize(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) {
        if width == 0 || height == 0 || (self.width == width && self.height == height) {
            return;
        }
        self.width = width;
        self.height = height;

        let uniforms = OutlineUniforms {
            viewport_size: [width as f32, height as f32],
            ..Default::default()
        };
        queue.write_buffer(
            &self.outline_uniform_buffer,
            0,
            bytemuck::cast_slice(&[uniforms]),
        );

        let mask_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Selection Mask Texture (RG16Float)"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mask_view = mask_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Selection Mask Depth Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let composite_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Outline Composite Bind Group"),
            layout: &self.outline_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.mask_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.outline_uniform_buffer.as_entire_binding(),
                },
            ],
        });

        self.mask_texture = Some(mask_texture);
        self.mask_view = Some(mask_view);
        self.mask_depth_texture = Some(depth_texture);
        self.mask_depth_view = Some(depth_view);
        self.composite_bind_group = Some(composite_bind_group);
    }

    /// Executes selection mask generation via `record_masks` followed by silhouette compositing.
    pub fn execute_pass<'a>(
        &self,
        device: &'a wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        camera_bind_group: &'a wgpu::BindGroup,
        has_selection: bool,
        record_masks: impl FnOnce(&mut OutlineMaskPassRecorder<'a, '_>),
    ) {
        if !has_selection {
            return;
        }
        let (Some(mask_view), Some(depth_view), Some(composite_bg)) = (
            self.mask_view.as_ref(),
            self.mask_depth_view.as_ref(),
            self.composite_bind_group.as_ref(),
        ) else {
            return;
        };

        {
            let mut mask_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Selection Mask Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: mask_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            mask_pass.set_pipeline(&self.mask_pipeline);
            mask_pass.set_bind_group(0, camera_bind_group, &[]);
            let mut recorder = OutlineMaskPassRecorder {
                pass: mask_pass,
                device,
            };
            record_masks(&mut recorder);
        }

        let mut composite_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Outline Composite Pass"),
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

fn create_outline_pipelines(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    outline_bind_group_layout: &wgpu::BindGroupLayout,
    mesh_vertex_layout: wgpu::VertexBufferLayout<'_>,
    instance_vertex_layout: wgpu::VertexBufferLayout<'_>,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let mask_shader =
        device.create_shader_module(wgpu::include_wgsl!("shaders/selection_mask.wgsl"));
    let composite_shader =
        device.create_shader_module(wgpu::include_wgsl!("shaders/outline_composite.wgsl"));

    let mask_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Selection Mask Pipeline Layout"),
        bind_group_layouts: &[Some(camera_bind_group_layout)],
        immediate_size: 0,
    });

    let mask_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Selection Mask Pipeline"),
        layout: Some(&mask_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &mask_shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(mesh_vertex_layout), Some(instance_vertex_layout)],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &mask_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rg16Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    let composite_pipeline_layout =
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Outline Composite Pipeline Layout"),
            bind_group_layouts: &[Some(outline_bind_group_layout)],
            immediate_size: 0,
        });

    let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Outline Composite Pipeline"),
        layout: Some(&composite_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &composite_shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &composite_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: surface_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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

    (mask_pipeline, composite_pipeline)
}

#[cfg(test)]
mod tests {
    use super::OutlineUniforms;

    #[test]
    fn test_outline_uniforms_16_byte_alignment() {
        assert_eq!(std::mem::size_of::<OutlineUniforms>(), 48);
        assert_eq!(std::mem::size_of::<OutlineUniforms>() % 16, 0);
    }

    #[test]
    fn test_outline_composite_fs_main_ends_with_return_for_fxc() {
        let src = include_str!("shaders/outline_composite.wgsl");
        let fs_start = src
            .find("fn fs_main(")
            .expect("outline_composite.wgsl must define fs_main");
        let fs_body = &src[fs_start..];
        let last_stmt = fs_body
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty() && *line != "}" && !line.starts_with("//"))
            .expect("fs_main must contain a terminating statement");
        assert!(
            last_stmt.starts_with("return "),
            "fs_main must end with an explicit return (not trailing discard) for HLSL FXC, got: {last_stmt}"
        );
    }
}
