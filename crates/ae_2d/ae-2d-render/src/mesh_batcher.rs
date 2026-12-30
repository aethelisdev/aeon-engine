// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Triangulated 2D Deformed Mesh Pipeline & Zero-Alloc Batcher (`Mesh2DBatcher`)
//!
//! Batches CPU-skinned triangulated 2D sprite meshes ordered deterministically by
//! [`SpriteSortKey`], rebases `u32` triangle indices into persistent GPU vertex/index buffers,
//! coalesces adjacent texture submissions, and issues indexed draw calls with zero per-frame heap
//! allocations once buffer capacities stabilize.

use crate::pipeline::{
    create_2d_camera_layout, create_2d_texture_layout, create_white_texture_bind_group,
};
use ae_2d_core::SpriteSortKey;
use cgmath::Matrix4;
use std::mem;

/// Single world-space vertex emitted by deformed 2D skeletal meshes.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable, PartialEq)]
pub struct Mesh2DVertex {
    /// Deformed planar world coordinate `[x, y]`.
    pub position: [f32; 2],
    /// Texture atlas UV coordinate `[u, v]`.
    pub uv: [f32; 2],
    /// Linear RGBA tint color.
    pub tint: [f32; 4],
}

impl Mesh2DVertex {
    /// Vertex attributes matching `shaders/mesh2d.wgsl`.
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: mem::size_of::<Mesh2DVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 2]>() as wgpu::BufferAddress,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: mem::size_of::<[f32; 4]>() as wgpu::BufferAddress,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        }
    }
}

/// GPU pipeline for deformed 2D triangulated sprite meshes sharing `Sprite2D` layout contracts.
pub struct Mesh2DPipeline {
    /// Compiled WGPU render pipeline with alpha blending.
    pub pipeline: wgpu::RenderPipeline,
    /// Bind group layout for camera uniform buffer (`@group(0)`).
    pub camera_layout: wgpu::BindGroupLayout,
    /// Bind group layout for diffuse texture and sampler (`@group(1)`).
    pub texture_layout: wgpu::BindGroupLayout,
}

impl Mesh2DPipeline {
    /// Creates the triangulated 2D mesh pipeline targeting `target_format` and `msaa_samples`.
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        msaa_samples: u32,
    ) -> Self {
        let camera_layout = create_2d_camera_layout(device, "Mesh2D Camera BindGroupLayout");
        let texture_layout = create_2d_texture_layout(device, "Mesh2D Texture BindGroupLayout");
        let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/mesh2d.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Mesh2D Pipeline Layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        let depth_stencil = depth_format.map(|format| wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Mesh2D Render Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(Mesh2DVertex::desc())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: msaa_samples.max(1),
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            camera_layout,
            texture_layout,
        }
    }
}

/// Coalesced indexed draw batch sharing `(sorting_layer, order_in_layer)` and full texture key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mesh2DBatch {
    /// Signed `(sorting_layer, order_in_layer)` decoded from [`SpriteSortKey`].
    pub sort_layer_order: (i32, i32),
    /// Full 64-bit `slotmap` FFI texture handle key (`0` uses fallback white texture).
    pub texture_id: u64,
    /// Starting offset into the uploaded GPU index buffer.
    pub first_index: u32,
    /// Number of indices (`triangles * 3`) drawn by this batch.
    pub index_count: u32,
}

#[derive(Debug, Clone, Copy)]
struct Mesh2DSubmission {
    sort_key: SpriteSortKey,
    texture_ffi: u64,
    src_vertex_start: usize,
    vertex_count: usize,
    src_index_start: usize,
    index_count: usize,
}

/// High-performance indexed triangle batcher for deformed 2D skeletal meshes.
pub struct Mesh2DBatcher {
    vertex_buffer: wgpu::Buffer,
    vertex_capacity: usize,
    index_buffer: wgpu::Buffer,
    index_capacity: usize,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    white_texture_bind_group: wgpu::BindGroup,
    staging_vertices: Vec<Mesh2DVertex>,
    staging_indices: Vec<u16>,
    submissions: Vec<Mesh2DSubmission>,
    sorted_vertices: Vec<Mesh2DVertex>,
    sorted_indices: Vec<u32>,
    batches: Vec<Mesh2DBatch>,
}

impl Mesh2DBatcher {
    /// Pre-allocated vertex capacity before buffer growth.
    pub const INITIAL_VERTICES: usize = 2048;
    /// Pre-allocated index capacity before buffer growth.
    pub const INITIAL_INDICES: usize = 4096;

    /// Constructs a [`Mesh2DBatcher`] aligned to `pipeline`.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, pipeline: &Mesh2DPipeline) -> Self {
        let vertex_capacity = Self::INITIAL_VERTICES;
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mesh2D Vertex Buffer"),
            size: (vertex_capacity * mem::size_of::<Mesh2DVertex>()) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let index_capacity = Self::INITIAL_INDICES;
        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mesh2D Index Buffer"),
            size: (index_capacity * mem::size_of::<u32>()) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Mesh2D Camera Uniform Buffer"),
            size: mem::size_of::<[[f32; 4]; 4]>() as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Mesh2D Camera BindGroup"),
            layout: &pipeline.camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        let white_texture_bind_group = create_white_texture_bind_group(
            device,
            queue,
            &pipeline.texture_layout,
            wgpu::FilterMode::Linear,
        );

        Self {
            vertex_buffer,
            vertex_capacity,
            index_buffer,
            index_capacity,
            camera_buffer,
            camera_bind_group,
            white_texture_bind_group,
            staging_vertices: Vec::with_capacity(Self::INITIAL_VERTICES),
            staging_indices: Vec::with_capacity(Self::INITIAL_INDICES),
            submissions: Vec::with_capacity(64),
            sorted_vertices: Vec::with_capacity(Self::INITIAL_VERTICES),
            sorted_indices: Vec::with_capacity(Self::INITIAL_INDICES),
            batches: Vec::with_capacity(32),
        }
    }

    /// Resets CPU staging vectors without freeing heap allocations.
    pub fn begin_frame(&mut self) {
        self.staging_vertices.clear();
        self.staging_indices.clear();
        self.submissions.clear();
        self.sorted_vertices.clear();
        self.sorted_indices.clear();
        self.batches.clear();
    }

    /// Queues a single deformed triangulated mesh ordered by `sort_key` with full `texture_ffi`.
    pub fn push_mesh(
        &mut self,
        sort_key: SpriteSortKey,
        texture_ffi: u64,
        vertices: &[Mesh2DVertex],
        indices: &[u16],
    ) {
        let tri_len = (indices.len() / 3) * 3;
        if vertices.is_empty() || tri_len == 0 {
            return;
        }
        let v_start = self.staging_vertices.len();
        let i_start = self.staging_indices.len();
        self.staging_vertices.extend_from_slice(vertices);
        self.staging_indices.extend_from_slice(&indices[..tri_len]);
        self.submissions.push(Mesh2DSubmission {
            sort_key,
            texture_ffi,
            src_vertex_start: v_start,
            vertex_count: vertices.len(),
            src_index_start: i_start,
            index_count: tri_len,
        });
    }

    /// Updates camera view-projection uniform buffer.
    pub fn update_camera(&self, queue: &wgpu::Queue, view_proj: &Matrix4<f32>) {
        let raw: [[f32; 4]; 4] = (*view_proj).into();
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&raw));
    }

    /// Packs sorted submissions into persistent GPU staging slices and uploads buffers cleanly.
    pub fn finish_and_upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        pack_sorted_mesh_batches(
            &mut self.submissions,
            &self.staging_vertices,
            &self.staging_indices,
            &mut self.sorted_vertices,
            &mut self.sorted_indices,
            &mut self.batches,
        );
        if self.batches.is_empty() {
            return;
        }

        if self.sorted_vertices.len() > self.vertex_capacity {
            self.vertex_capacity = self.sorted_vertices.len().next_power_of_two();
            self.vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Mesh2D Vertex Buffer (Resized)"),
                size: (self.vertex_capacity * mem::size_of::<Mesh2DVertex>())
                    as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if self.sorted_indices.len() > self.index_capacity {
            self.index_capacity = self.sorted_indices.len().next_power_of_two();
            self.index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Mesh2D Index Buffer (Resized)"),
                size: (self.index_capacity * mem::size_of::<u32>()) as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        queue.write_buffer(
            &self.vertex_buffer,
            0,
            bytemuck::cast_slice(&self.sorted_vertices),
        );
        queue.write_buffer(
            &self.index_buffer,
            0,
            bytemuck::cast_slice(&self.sorted_indices),
        );
    }

    /// Returns all sorted uploaded mesh batches for interleaved replay.
    #[inline]
    #[must_use]
    pub fn batches(&self) -> &[Mesh2DBatch] {
        &self.batches
    }

    /// Binds the mesh pipeline, camera `@group(0)`, and shared vertex/index buffers.
    pub fn bind_pipeline_and_buffers<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        pipeline: &'a Mesh2DPipeline,
    ) {
        rpass.set_pipeline(&pipeline.pipeline);
        rpass.set_bind_group(0, &self.camera_bind_group, &[]);
        rpass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        rpass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
    }

    /// Renders a single indexed mesh batch by index assuming [`Self::bind_pipeline_and_buffers`]
    /// is active on `rpass`.
    pub fn render_batch<'a, F>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        batch_idx: usize,
        lookup_texture: F,
    ) where
        F: Fn(u64) -> Option<&'a wgpu::BindGroup>,
    {
        let Some(batch) = self.batches.get(batch_idx) else {
            return;
        };
        let bind_group = lookup_texture(batch.texture_id).unwrap_or(&self.white_texture_bind_group);
        rpass.set_bind_group(1, bind_group, &[]);
        rpass.draw_indexed(
            batch.first_index..(batch.first_index + batch.index_count),
            0,
            0..1,
        );
    }

    /// Renders all sorted indexed batches into `rpass`.
    pub fn render<'a, F>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        pipeline: &'a Mesh2DPipeline,
        lookup_texture: F,
    ) where
        F: Fn(u64) -> Option<&'a wgpu::BindGroup>,
    {
        if self.batches.is_empty() {
            return;
        }
        self.bind_pipeline_and_buffers(rpass, pipeline);
        for idx in 0..self.batches.len() {
            self.render_batch(rpass, idx, &lookup_texture);
        }
    }
}

fn pack_sorted_mesh_batches(
    submissions: &mut [Mesh2DSubmission],
    staging_vertices: &[Mesh2DVertex],
    staging_indices: &[u16],
    out_vertices: &mut Vec<Mesh2DVertex>,
    out_indices: &mut Vec<u32>,
    out_batches: &mut Vec<Mesh2DBatch>,
) {
    out_vertices.clear();
    out_indices.clear();
    out_batches.clear();
    if submissions.is_empty() {
        return;
    }

    submissions.sort_by_key(|s| (s.sort_key, s.texture_ffi));

    for sub in submissions.iter() {
        let base_vertex = out_vertices.len() as u32;
        let v_end = sub.src_vertex_start + sub.vertex_count;
        out_vertices.extend_from_slice(&staging_vertices[sub.src_vertex_start..v_end]);

        let first_idx_pos = out_indices.len() as u32;
        let i_end = sub.src_index_start + sub.index_count;
        let max_local = sub.vertex_count as u16;
        for &raw_idx in &staging_indices[sub.src_index_start..i_end] {
            let clamped = if raw_idx < max_local { raw_idx } else { 0 };
            out_indices.push(base_vertex + u32::from(clamped));
        }

        let layer_order = sub.sort_key.layer_and_order();
        let tex_id = sub.texture_ffi;
        if let Some(last) = out_batches.last_mut()
            && last.sort_layer_order == layer_order
            && last.texture_id == tex_id
        {
            last.index_count += sub.index_count as u32;
        } else {
            out_batches.push(Mesh2DBatch {
                sort_layer_order: layer_order,
                texture_id: tex_id,
                first_index: first_idx_pos,
                index_count: sub.index_count as u32,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mesh2d_batch_packing_sorts_rebases_and_coalesces() {
        let mut staging_v = Vec::new();
        let mut staging_i = Vec::new();
        let v_a = [
            Mesh2DVertex {
                position: [0.0, 0.0],
                uv: [0.0, 0.0],
                tint: [1.0; 4],
            },
            Mesh2DVertex {
                position: [1.0, 0.0],
                uv: [1.0, 0.0],
                tint: [1.0; 4],
            },
            Mesh2DVertex {
                position: [0.0, 1.0],
                uv: [0.0, 1.0],
                tint: [1.0; 4],
            },
        ];
        staging_v.extend_from_slice(&v_a);
        staging_i.extend_from_slice(&[0u16, 1, 2]);
        staging_v.extend_from_slice(&v_a);
        staging_i.extend_from_slice(&[0u16, 1, 2, 99]); // trailing unpaired index dropped

        let mut subs = vec![
            Mesh2DSubmission {
                sort_key: SpriteSortKey::from_layer_order_texture(2, 0, 10),
                texture_ffi: 10,
                src_vertex_start: 0,
                vertex_count: 3,
                src_index_start: 0,
                index_count: 3,
            },
            Mesh2DSubmission {
                sort_key: SpriteSortKey::from_layer_order_texture(0, 0, 10),
                texture_ffi: 10,
                src_vertex_start: 3,
                vertex_count: 3,
                src_index_start: 3,
                index_count: 3,
            },
        ];

        let mut out_v = Vec::new();
        let mut out_i = Vec::new();
        let mut out_b = Vec::new();
        pack_sorted_mesh_batches(
            &mut subs, &staging_v, &staging_i, &mut out_v, &mut out_i, &mut out_b,
        );

        assert_eq!(out_v.len(), 6);
        assert_eq!(out_i, vec![0, 1, 2, 3, 4, 5]);
        // Separate (layer, order) buckets remain split for exact interleaved sorting.
        assert_eq!(
            out_b,
            vec![
                Mesh2DBatch {
                    sort_layer_order: (0, 0),
                    texture_id: 10,
                    first_index: 0,
                    index_count: 3,
                },
                Mesh2DBatch {
                    sort_layer_order: (2, 0),
                    texture_id: 10,
                    first_index: 3,
                    index_count: 3,
                },
            ]
        );

        // Matching (layer, order, texture_ffi) submissions coalesce into one indexed draw call.
        let mut same_subs = vec![
            Mesh2DSubmission {
                sort_key: SpriteSortKey::from_layer_order_texture(1, 4, 10),
                texture_ffi: (1u64 << 32) | 10,
                src_vertex_start: 0,
                vertex_count: 3,
                src_index_start: 0,
                index_count: 3,
            },
            Mesh2DSubmission {
                sort_key: SpriteSortKey::from_layer_order_texture(1, 4, 10),
                texture_ffi: (1u64 << 32) | 10,
                src_vertex_start: 3,
                vertex_count: 3,
                src_index_start: 3,
                index_count: 3,
            },
        ];
        pack_sorted_mesh_batches(
            &mut same_subs,
            &staging_v,
            &staging_i,
            &mut out_v,
            &mut out_i,
            &mut out_b,
        );
        assert_eq!(
            out_b,
            vec![Mesh2DBatch {
                sort_layer_order: (1, 4),
                texture_id: (1u64 << 32) | 10,
                first_index: 0,
                index_count: 6,
            }]
        );

        // Distinct slotmap generations with identical lower 32 bits must stay split!
        let mut gen_subs = vec![
            Mesh2DSubmission {
                sort_key: SpriteSortKey::from_layer_order_texture(1, 4, 10),
                texture_ffi: (1u64 << 32) | 10,
                src_vertex_start: 0,
                vertex_count: 3,
                src_index_start: 0,
                index_count: 3,
            },
            Mesh2DSubmission {
                sort_key: SpriteSortKey::from_layer_order_texture(1, 4, 10),
                texture_ffi: (3u64 << 32) | 10,
                src_vertex_start: 3,
                vertex_count: 3,
                src_index_start: 3,
                index_count: 3,
            },
        ];
        pack_sorted_mesh_batches(
            &mut gen_subs,
            &staging_v,
            &staging_i,
            &mut out_v,
            &mut out_i,
            &mut out_b,
        );
        assert_eq!(out_b.len(), 2);
        assert_ne!(out_b[0].texture_id, out_b[1].texture_id);
    }
}
