// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::mem;

use cgmath::Matrix4;
use wgpu::util::DeviceExt;

use crate::instance::{SpriteInstance, SpriteVertex};
use crate::pipeline::{Sprite2DPipeline, create_white_texture_bind_group};
use ae_2d_core::SpriteSortKey;

/// Default quad vertices centered at origin with standard normalized UVs.
const QUAD_VERTICES: [SpriteVertex; 4] = [
    SpriteVertex {
        position: [-0.5, -0.5],
        uv: [0.0, 1.0],
    },
    SpriteVertex {
        position: [0.5, -0.5],
        uv: [1.0, 1.0],
    },
    SpriteVertex {
        position: [0.5, 0.5],
        uv: [1.0, 0.0],
    },
    SpriteVertex {
        position: [-0.5, 0.5],
        uv: [0.0, 0.0],
    },
];

/// Triangle index indices forming two triangles for the quad.
const QUAD_INDICES: [u16; 6] = [0, 1, 2, 2, 3, 0];

/// Represents a single render batch sharing a `(sorting_layer, order_in_layer)` and full texture key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteBatch {
    /// Signed `(sorting_layer, order_in_layer)` decoded from [`SpriteSortKey`].
    pub sort_layer_order: (i32, i32),

    /// Full 64-bit `slotmap` FFI texture handle key (`0` uses fallback white texture).
    pub texture_id: u64,

    /// Start instance index in the instance buffer.
    pub start_instance: u32,

    /// Number of instances in this batch.
    pub instance_count: u32,
}

/// High-performance instanced 2D Sprite batcher.
///
/// Collects sprite draw commands, sorts them using 64-bit sort keys, packs instance buffers,
/// and issues batched draw calls with zero steady-state heap allocations in per-frame hot loops.
pub struct SpriteBatcher {
    quad_vertex_buffer: wgpu::Buffer,
    quad_index_buffer: wgpu::Buffer,
    instance_buffer: wgpu::Buffer,
    instance_buffer_capacity: usize,

    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,

    /// Reusable CPU scratchpad for sorting keys and full 64-bit texture handles.
    scratch_keys: Vec<(SpriteSortKey, u64, SpriteInstance)>,

    /// Reusable packed GPU instance staging buffer preventing per-frame heap allocations.
    packed_instances: Vec<SpriteInstance>,

    /// Reusable batch ranges.
    batches: Vec<SpriteBatch>,

    /// Default 1x1 white texture and bind group for untextured tinted sprites.
    pub white_texture_bind_group: wgpu::BindGroup,
}

impl SpriteBatcher {
    /// Initial instance buffer capacity (instances).
    pub const INITIAL_CAPACITY: usize = 1024;

    /// Creates a new `SpriteBatcher` with preallocated quad geometry and dynamic instance buffers.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, pipeline: &Sprite2DPipeline) -> Self {
        let quad_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sprite2D Quad Vertex Buffer"),
            contents: bytemuck::cast_slice(&QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let quad_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sprite2D Quad Index Buffer"),
            contents: bytemuck::cast_slice(&QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        let instance_buffer_capacity = Self::INITIAL_CAPACITY;
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite2D Instance Buffer"),
            size: (instance_buffer_capacity * mem::size_of::<SpriteInstance>())
                as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sprite2D Camera Uniform Buffer"),
            size: mem::size_of::<[[f32; 4]; 4]>() as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Sprite2D Camera BindGroup"),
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
            wgpu::FilterMode::Nearest,
        );

        Self {
            quad_vertex_buffer,
            quad_index_buffer,
            instance_buffer,
            instance_buffer_capacity,
            camera_buffer,
            camera_bind_group,
            scratch_keys: Vec::with_capacity(Self::INITIAL_CAPACITY),
            packed_instances: Vec::with_capacity(Self::INITIAL_CAPACITY),
            batches: Vec::with_capacity(32),
            white_texture_bind_group,
        }
    }

    /// Clears the CPU scratchpad for beginning a new frame.
    ///
    /// Reuses vector allocation capacity without deallocating.
    pub fn begin_frame(&mut self) {
        self.scratch_keys.clear();
        self.packed_instances.clear();
        self.batches.clear();
    }

    /// Submits a sprite instance paired with its full 64-bit `slotmap` FFI texture key.
    ///
    /// Preserving the full 64-bit key prevents stale generation lookups when texture slots are
    /// freed and reused across frames.
    pub fn push_instance(
        &mut self,
        key: SpriteSortKey,
        texture_ffi: u64,
        instance: SpriteInstance,
    ) {
        self.scratch_keys.push((key, texture_ffi, instance));
    }

    /// Updates the camera view-projection uniform buffer.
    pub fn update_camera(&self, queue: &wgpu::Queue, view_proj: &Matrix4<f32>) {
        let raw: [[f32; 4]; 4] = (*view_proj).into();
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&raw));
    }

    /// Prepares GPU buffers and creates batches by sorting submitted sprite instances.
    ///
    /// Automatically reallocates GPU instance buffer if sprite count exceeds current capacity.
    pub fn finish_and_upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.scratch_keys.is_empty() {
            return;
        }

        // Sort instances by their 64-bit key (layer, order/Y, texture) then full generation key.
        self.scratch_keys
            .sort_by_key(|(key, tex_ffi, _)| (*key, *tex_ffi));

        let total_instances = self.scratch_keys.len();

        // Reallocate GPU instance buffer if needed
        if total_instances > self.instance_buffer_capacity {
            self.instance_buffer_capacity = total_instances.next_power_of_two();
            self.instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Sprite2D Instance Buffer (Resized)"),
                size: (self.instance_buffer_capacity * mem::size_of::<SpriteInstance>())
                    as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        // Build continuous batch ranges partitioned by (layer, order, full texture FFI).
        self.packed_instances.clear();
        let mut current_layer_order = self.scratch_keys[0].0.layer_and_order();
        let mut current_texture_id = self.scratch_keys[0].1;
        let mut start_idx = 0u32;
        let mut count = 0u32;

        for (idx, (key, tex_id, instance)) in self.scratch_keys.iter().enumerate() {
            let layer_order = key.layer_and_order();
            if layer_order != current_layer_order || *tex_id != current_texture_id {
                self.batches.push(SpriteBatch {
                    sort_layer_order: current_layer_order,
                    texture_id: current_texture_id,
                    start_instance: start_idx,
                    instance_count: count,
                });
                current_layer_order = layer_order;
                current_texture_id = *tex_id;
                start_idx = idx as u32;
                count = 0;
            }
            self.packed_instances.push(*instance);
            count += 1;
        }

        if count > 0 {
            self.batches.push(SpriteBatch {
                sort_layer_order: current_layer_order,
                texture_id: current_texture_id,
                start_instance: start_idx,
                instance_count: count,
            });
        }

        queue.write_buffer(
            &self.instance_buffer,
            0,
            bytemuck::cast_slice(&self.packed_instances),
        );
    }

    /// Returns all sorted uploaded sprite batches for interleaved replay.
    #[inline]
    #[must_use]
    pub fn batches(&self) -> &[SpriteBatch] {
        &self.batches
    }

    /// Binds the sprite pipeline, camera `@group(0)`, and shared quad/instance/index buffers.
    pub fn bind_pipeline_and_buffers<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        pipeline: &'a Sprite2DPipeline,
    ) {
        rpass.set_pipeline(&pipeline.pipeline);
        rpass.set_bind_group(0, &self.camera_bind_group, &[]);
        rpass.set_vertex_buffer(0, self.quad_vertex_buffer.slice(..));
        rpass.set_vertex_buffer(1, self.instance_buffer.slice(..));
        rpass.set_index_buffer(self.quad_index_buffer.slice(..), wgpu::IndexFormat::Uint16);
    }

    /// Renders a single sprite batch range by index assuming [`Self::bind_pipeline_and_buffers`]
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
            0..6,
            0,
            batch.start_instance..(batch.start_instance + batch.instance_count),
        );
    }

    /// Renders all batches into the provided render pass.
    ///
    /// The `lookup_texture` closure retrieves the texture bind group corresponding to a full
    /// 64-bit `slotmap` FFI texture key.
    pub fn render<'a, F>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        pipeline: &'a Sprite2DPipeline,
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
