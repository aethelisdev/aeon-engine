// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WGPU post-composite MSAA overlay renderer for solid filled 2D transform gizmos.
//!
//! Renders planar `TriangleList` gizmo meshes emitted by [`ae_gizmos::Gizmo2D::emit_overlay_triangles`]
//! directly inside the 2D `editor_overlays` MSAA pass so gizmo handles stay razor-sharp on top of
//! all 2D sprites and grid lines with zero steady-state allocations.

use crate::gizmo_renderer::gizmo_vertex_layout;
use ae_gizmos::{Gizmo2D, Gizmo2DScreenMetrics, GizmoVertex};
use cgmath::Matrix4;

const INITIAL_VERTEX_CAPACITY: usize = 512;

/// Self-contained WGPU overlay renderer for planar 2D transform gizmos.
pub struct Gizmo2DRenderer {
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    buffer_capacity: usize,
    vertex_count: u32,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertices_scratch: Vec<GizmoVertex>,
    cached_view_proj: Option<[[f32; 4]; 4]>,
}

impl Gizmo2DRenderer {
    /// Creates a new [`Gizmo2DRenderer`] targeting `surface_format` with hardware `msaa_samples`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) -> Self {
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Gizmo2D Uniform Buffer"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Gizmo2D BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Gizmo2D Bind Group"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Gizmo2D Pipeline Layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Gizmo2D Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/gizmo.wgsl").into()),
        });

        let pipeline = Self::build_pipeline(
            device,
            &pipeline_layout,
            &shader,
            surface_format,
            msaa_samples,
        );

        let vertex_buffer = Self::alloc_vertex_buffer(device, INITIAL_VERTEX_CAPACITY);

        Self {
            pipeline_layout,
            shader,
            pipeline,
            vertex_buffer,
            buffer_capacity: INITIAL_VERTEX_CAPACITY,
            vertex_count: 0,
            uniform_buffer,
            bind_group,
            vertices_scratch: Vec::with_capacity(INITIAL_VERTEX_CAPACITY),
            cached_view_proj: None,
        }
    }

    fn alloc_vertex_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Gizmo2D Vertex Buffer"),
            size: (std::mem::size_of::<GizmoVertex>() * capacity) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn build_pipeline(
        device: &wgpu::Device,
        pipeline_layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Gizmo2D Pipeline"),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(gizmo_vertex_layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: msaa_samples.max(1),
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        })
    }

    /// Rebuilds the 2D gizmo pipeline when overlay MSAA sample counts change.
    pub fn rebuild_pipeline(
        &mut self,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) {
        self.pipeline = Self::build_pipeline(
            device,
            &self.pipeline_layout,
            &self.shader,
            surface_format,
            msaa_samples,
        );
    }

    /// Returns `true` when prepared 2D gizmo triangle geometry should be drawn this frame.
    #[inline]
    #[must_use]
    pub const fn has_vertices(&self) -> bool {
        self.vertex_count > 0
    }

    /// Clears queued 2D gizmo vertices without deallocating GPU buffers.
    #[inline]
    pub fn clear(&mut self) {
        self.vertex_count = 0;
    }

    /// Regenerates and uploads solid 2D gizmo triangles and camera VP matrix into GPU buffers.
    ///
    /// Reuses persistent CPU and GPU scratch capacity after warm-up frames.
    pub fn prepare_overlay(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gizmo_2d: &Gizmo2D,
        metrics: &Gizmo2DScreenMetrics,
        view_proj: Matrix4<f32>,
    ) {
        self.vertices_scratch.clear();
        gizmo_2d.emit_overlay_triangles(metrics, &mut self.vertices_scratch);
        let tri_len = self.vertices_scratch.len() - (self.vertices_scratch.len() % 3);
        self.vertex_count = tri_len as u32;
        if tri_len == 0 {
            return;
        }

        if tri_len > self.buffer_capacity {
            self.buffer_capacity = tri_len.next_power_of_two();
            self.vertex_buffer = Self::alloc_vertex_buffer(device, self.buffer_capacity);
        }
        queue.write_buffer(
            &self.vertex_buffer,
            0,
            bytemuck::cast_slice(&self.vertices_scratch[..tri_len]),
        );

        let vp: [[f32; 4]; 4] = view_proj.into();
        if self.cached_view_proj != Some(vp) {
            queue.write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&vp));
            self.cached_view_proj = Some(vp);
        }
    }
}

impl ae_renderer::render::OverlayRenderer for Gizmo2DRenderer {
    fn draw_overlay<'a>(&'a self, _queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'a>) {
        if self.vertex_count == 0 {
            return;
        }
        let byte_len = (std::mem::size_of::<GizmoVertex>() * self.vertex_count as usize)
            as wgpu::BufferAddress;
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(0..byte_len));
        pass.draw(0..self.vertex_count, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_gizmos::{GizmoMode, GizmoSpace};

    #[test]
    fn test_gizmo_2d_triangle_mesh_alignment_matches_vertex_layout() {
        let mut g = Gizmo2D::new();
        g.sync_config(GizmoMode::Translate, GizmoSpace::World, 0.0);
        let metrics = Gizmo2DScreenMetrics::from_viewport([0.0, 0.0], 10.0, 720.0);
        let mut verts = Vec::new();
        g.emit_overlay_triangles(&metrics, &mut verts);
        assert_eq!(verts.len() % 3, 0);
        let layout = gizmo_vertex_layout();
        assert_eq!(
            layout.array_stride,
            std::mem::size_of::<GizmoVertex>() as u64
        );
    }
}
