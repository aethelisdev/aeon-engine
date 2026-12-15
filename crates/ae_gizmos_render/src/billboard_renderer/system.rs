// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Viewport 3D Billboard System
//!
//! Subsystem for collecting entity billboard badges, updating GPU buffers,
//! and rendering via the `OverlayRenderer` trait inside the 3D forward pass.

use super::collector::{BillboardCollectScratch, populate_billboard_vertices};
use super::pipeline::BillboardPipeline;
use ae_ecs::Entity;
use ae_gizmos::{BillboardUniform, BillboardVertex};
use cgmath::Matrix4;

/// Parameters for preparing billboard overlays before render pass execution.
pub struct BillboardPrepareParams<'a> {
    /// WGPU command queue for buffer writes.
    pub queue: &'a wgpu::Queue,
    /// WGPU device for buffer allocation/resizing.
    pub device: &'a wgpu::Device,
    /// ECS world containing scene entities and components.
    pub world: &'a ae_ecs::World,
    /// Combined camera view-projection matrix.
    pub view_proj: Matrix4<f32>,
    /// Viewport logical screen dimensions in pixels `[width, height]`.
    pub viewport_size: [f32; 2],
    /// Currently selected entities in the editor.
    pub selected_entities: &'a [Entity],
    /// Entity currently under cursor hover, if any.
    pub hovered_entity: Option<Entity>,
}

/// Standalone manager and renderer for 3D camera-facing viewport billboards.
pub struct BillboardSystem {
    /// Render pipeline and texture array bindings.
    pub pipeline: BillboardPipeline,
    /// Dynamic vertex buffer for instanced billboard quads.
    vertex_buffer: wgpu::Buffer,
    /// Camera view-projection uniform buffer.
    uniform_buffer: wgpu::Buffer,
    /// Camera uniform bind group.
    camera_bind_group: wgpu::BindGroup,
    /// Active vertex count for the current frame.
    vertex_count: u32,
    /// Maximum vertex capacity before buffer reallocation.
    buffer_capacity: usize,
    /// Reusable CPU staging buffer preventing per-frame vertex allocations.
    vertices_scratch: Vec<BillboardVertex>,
    /// Retained selection lookup scratch storage preventing per-frame hash allocations.
    collect_scratch: BillboardCollectScratch,
    /// Last uploaded camera VP matrix and viewport size to skip static uniform writes.
    cached_uniform: Option<([[f32; 4]; 4], [f32; 2])>,
    /// Last uploaded vertex buffer byte signature to skip static vertex uploads.
    cached_vertex_signature: Option<(usize, u64)>,
}

impl BillboardSystem {
    /// Default vertex allocation capacity (128 quads * 6 vertices = 768 vertices).
    const INITIAL_CAPACITY: usize = 768;

    /// Creates a new `BillboardSystem` with GPU buffers and post-tonemap MSAA pipeline.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) -> Self {
        let pipeline = BillboardPipeline::new(device, queue, surface_format, msaa_samples);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Billboard Camera Uniform Buffer"),
            size: std::mem::size_of::<BillboardUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Billboard Camera Bind Group"),
            layout: &pipeline.camera_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let buffer_capacity = Self::INITIAL_CAPACITY;
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Billboard Dynamic Vertex Buffer"),
            size: (buffer_capacity * std::mem::size_of::<BillboardVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            vertex_buffer,
            uniform_buffer,
            camera_bind_group,
            vertex_count: 0,
            buffer_capacity,
            vertices_scratch: Vec::with_capacity(buffer_capacity),
            collect_scratch: BillboardCollectScratch::default(),
            cached_uniform: None,
            cached_vertex_signature: None,
        }
    }

    /// Rebuilds the billboard render pipeline when Pass 3 overlay MSAA sample count changes.
    pub fn rebuild_pipeline(
        &mut self,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) {
        self.pipeline
            .rebuild_pipeline(device, surface_format, msaa_samples);
    }

    /// Prepares billboard vertices from the ECS world and uploads only when vertex or camera state changes.
    pub fn prepare_overlay(&mut self, params: BillboardPrepareParams<'_>) {
        let viewport_size = [
            params.viewport_size[0].max(1.0),
            params.viewport_size[1].max(1.0),
        ];
        let view_proj: [[f32; 4]; 4] = params.view_proj.into();

        let signature = populate_billboard_vertices(
            params.world,
            params.selected_entities,
            params.hovered_entity,
            &mut self.collect_scratch,
            &mut self.vertices_scratch,
        );

        self.vertex_count = self.vertices_scratch.len() as u32;
        if self.vertex_count == 0 {
            self.cached_vertex_signature = Some(signature);
            return;
        }

        if self.cached_uniform != Some((view_proj, viewport_size)) {
            let uniform = BillboardUniform {
                view_proj,
                viewport_size,
                icon_size_px: 28.0,
                _pad: 0.0,
            };
            params
                .queue
                .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
            self.cached_uniform = Some((view_proj, viewport_size));
        }

        if self.cached_vertex_signature != Some(signature) {
            if self.vertices_scratch.len() > self.buffer_capacity {
                self.buffer_capacity = self.vertices_scratch.len().next_power_of_two();
                self.vertex_buffer = params.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Billboard Dynamic Vertex Buffer (Resized)"),
                    size: (self.buffer_capacity * std::mem::size_of::<BillboardVertex>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }

            params.queue.write_buffer(
                &self.vertex_buffer,
                0,
                bytemuck::cast_slice(&self.vertices_scratch),
            );
            self.cached_vertex_signature = Some(signature);
        }
    }
}

/// Implements `OverlayRenderer` to integrate  with forward render pass.
impl ae_renderer::render::OverlayRenderer for BillboardSystem {
    fn draw_overlay<'a>(&'a self, _queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'a>) {
        if self.vertex_count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline.pipeline);
        pass.set_bind_group(0, &self.camera_bind_group, &[]);
        pass.set_bind_group(1, &self.pipeline.texture_bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.draw(0..self.vertex_count, 0..1);
    }
}
