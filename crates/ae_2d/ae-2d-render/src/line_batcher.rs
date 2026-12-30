// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Hardware-accelerated 2D ribbon pipeline and zero-steady-state-allocation batcher
//! for planar [`ae_line::LineVertex`] geometry interleaved with sprites and skeletal meshes.

use crate::pipeline::{create_2d_camera_layout, create_white_1x1_texture_view};
use ae_2d_core::SpriteSortKey;
use cgmath::Matrix4;
use std::collections::HashMap;
use std::mem;
use wgpu::util::DeviceExt;

const IDENTITY_COLS: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// Blend / depth-less compositing variant matching 3D `LineRenderModeKey` semantics in 2D.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Line2DBlendMode {
    /// Solid unblended fill forcing alpha `1.0` and disabling SDF edge fading.
    Opaque = 0,
    /// Alpha-tested unblended fill discarding below `Line2DUniform::render_params[3]`.
    Cutout = 1,
    /// Premultiplied blend (`One, OneMinusSrcAlpha`) fading emissive cleanly with vertex alpha.
    #[default]
    Alpha = 2,
    /// Premultiplied blend preserving pure additive glow when vertex alpha is `0.0`.
    Premultiplied = 3,
    /// Additive blend (`One, One`) fading emissive cleanly with vertex alpha.
    Additive = 4,
}

impl Line2DBlendMode {
    const ALL: [Self; 5] = [
        Self::Opaque,
        Self::Cutout,
        Self::Alpha,
        Self::Premultiplied,
        Self::Additive,
    ];

    const fn pipeline_index(self) -> usize {
        self as usize
    }

    const fn blend_state(self) -> Option<wgpu::BlendState> {
        match self {
            Self::Opaque | Self::Cutout => None,
            Self::Alpha | Self::Premultiplied => {
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)
            }
            Self::Additive => Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                // Match 3D line_blend_state: additive glow preserves destination alpha.
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::Zero,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            }),
        }
    }
}

/// Texture wrap policy matching 3D `LineSamplerMode` so `Stretch` never bleeds across UV seams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Line2DSamplerMode {
    /// `ClampToEdge` on both U and V axes.
    #[default]
    ClampUV,
    /// `Repeat` on U and `ClampToEdge` on V.
    RepeatUClampV,
}

/// Compact `32`-byte vertex layout byte-identical to `ae_line::LineVertex`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Line2DVertex {
    /// World-space or GPU-transformed local-space position (`12` B).
    pub position: [f32; 3],
    /// Linear HDR RGBA vertex color encoded as `Float16x4` (`8` B).
    pub color_hdr_f16: [u16; 4],
    /// Primary texture coordinates (`8` B, un-scrolled).
    pub uv: [f32; 2],
    /// Signed SDF edge coordinate encoded directly as `Float16x2` (`4` B).
    pub sdf_edge: [u16; 2],
}

const _: () = assert!(mem::size_of::<Line2DVertex>() == 32);

impl Line2DVertex {
    /// Vertex buffer layout matching `shaders/line2d.wgsl` (`@location(0..=3)`).
    #[must_use]
    pub const fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float16x4,
                },
                wgpu::VertexAttribute {
                    offset: 20,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 28,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float16x2,
                },
            ],
        }
    }
}

/// Sanitized per-draw uniform (`112` bytes, `16`-byte aligned) bound at `@group(1) @binding(0)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Line2DUniform {
    /// `[texture_scale_u, texture_scale_v, uv_scroll_u, uv_scroll_v]`.
    pub uv_transform: [f32; 4],
    /// `[elapsed_time, edge_softness_px, emissive_intensity, alpha_cutoff]`.
    pub render_params: [f32; 4],
    /// `[is_opaque_or_cutout, is_cutout, is_premultiplied, tex_is_premul]`.
    pub mode_flags: [f32; 4],
    /// Column-major object-to-world transform (`IDENTITY` for world-space tessellated buffers).
    pub model_matrix: [[f32; 4]; 4],
}

const _: () = assert!(mem::size_of::<Line2DUniform>() == 112);

impl Default for Line2DUniform {
    fn default() -> Self {
        Self {
            uv_transform: [1.0, 1.0, 0.0, 0.0],
            render_params: [0.0, 1.0, 1.0, 0.5],
            mode_flags: [0.0, 0.0, 0.0, 0.0],
            model_matrix: IDENTITY_COLS,
        }
    }
}

/// Compiled WGPU pipeline bank covering all 5 [`Line2DBlendMode`] variants and dual samplers.
pub struct Line2DPipeline {
    pipelines: [wgpu::RenderPipeline; 5],
    /// `@group(0)` camera uniform bind-group layout.
    pub camera_layout: wgpu::BindGroupLayout,
    /// `@group(1)` per-draw uniform + texture + sampler bind-group layout.
    pub draw_layout: wgpu::BindGroupLayout,
    sampler_clamp: wgpu::Sampler,
    sampler_repeat_u: wgpu::Sampler,
}

impl Line2DPipeline {
    /// Builds all 5 blend-mode 2D ribbon pipelines targeting `target_format`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        msaa_samples: u32,
    ) -> Self {
        let camera_layout = create_2d_camera_layout(device, "Line2D Camera BindGroupLayout");
        let draw_layout = create_line2d_draw_layout(device);
        let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/line2d.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Line2D Pipeline Layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&draw_layout)],
            immediate_size: 0,
        });

        let depth_stencil = depth_format.map(|format| wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        let pipelines = Line2DBlendMode::ALL.map(|mode| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Line2D Render Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(Line2DVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: mode.blend_state(),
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
                depth_stencil: depth_stencil.clone(),
                multisample: wgpu::MultisampleState {
                    count: msaa_samples.max(1),
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        });

        let sampler_clamp = create_line2d_sampler(device, "Line2D Sampler ClampUV", false);
        let sampler_repeat_u = create_line2d_sampler(device, "Line2D Sampler RepeatUClampV", true);

        Self {
            pipelines,
            camera_layout,
            draw_layout,
            sampler_clamp,
            sampler_repeat_u,
        }
    }

    /// Returns the compiled pipeline for `mode`.
    #[inline]
    #[must_use]
    pub fn pipeline_for(&self, mode: Line2DBlendMode) -> &wgpu::RenderPipeline {
        &self.pipelines[mode.pipeline_index()]
    }

    /// Returns the sampler matching `mode`.
    #[inline]
    #[must_use]
    pub fn sampler_for(&self, mode: Line2DSamplerMode) -> &wgpu::Sampler {
        match mode {
            Line2DSamplerMode::ClampUV => &self.sampler_clamp,
            Line2DSamplerMode::RepeatUClampV => &self.sampler_repeat_u,
        }
    }
}

/// Metadata describing one submitted 2D ribbon draw entry.
#[derive(Debug, Clone, Copy)]
pub struct Line2DDrawDesc {
    /// Stable entity identifier bits used to cache uniform buffers and bind groups.
    pub entity_id: u64,
    /// Canonical sorting key (`sorting_layer`, `order_in_layer`, `texture_id`).
    pub sort_key: SpriteSortKey,
    /// Blend / compositing variant for this ribbon.
    pub blend_mode: Line2DBlendMode,
    /// Texture sampler wrap policy (`ClampUV` vs `RepeatUClampV`).
    pub sampler_mode: Line2DSamplerMode,
    /// Texture handle FFI key (`0` uses fallback 1x1 white texture).
    pub texture_id: u64,
    /// Monotonic hot-reload revision of the bound texture (`0` for fallback white).
    pub texture_revision: u64,
    /// Per-draw GPU uniform payload uploaded for this frame.
    pub uniform: Line2DUniform,
}

/// Uploaded draw range stored inside [`Line2DBatcher`] for interleaved replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line2DBatch {
    /// Signed `(sorting_layer, order_in_layer)` decoded from [`SpriteSortKey`].
    pub sort_layer_order: (i32, i32),
    /// Entity identifier indexing the cached uniform buffer and bind group.
    pub entity_id: u64,
    /// Disambiguates duplicate direct `push_line` calls sharing the same `entity_id`.
    pub uniform_slot: u32,
    /// Blend variant selecting the active render pipeline.
    pub blend_mode: Line2DBlendMode,
    /// Starting index offset inside the shared GPU index buffer.
    pub first_index: u32,
    /// Number of indices (`triangles * 3`) drawn by this entry.
    pub index_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Line2DBindGroupKey {
    texture_id: u64,
    texture_revision: u64,
    sampler_mode: Line2DSamplerMode,
}

struct CachedLine2DUniform {
    buffer: wgpu::Buffer,
    last_uniform: Line2DUniform,
    bind_group_key: Option<Line2DBindGroupKey>,
    bind_group: Option<wgpu::BindGroup>,
    last_frame: u64,
}

struct Line2DSubmission {
    desc: Line2DDrawDesc,
    uniform_slot: u32,
    src_vertex_start: usize,
    vertex_count: usize,
    src_index_start: usize,
    index_count: usize,
}

/// Reusable dynamic vertex/index batcher with per-entity cached uniform bind groups for 2D lines.
pub struct Line2DBatcher {
    vertex_buffer: wgpu::Buffer,
    vertex_capacity: usize,
    index_buffer: wgpu::Buffer,
    index_capacity: usize,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    white_texture_view: wgpu::TextureView,
    uniform_cache: HashMap<(u64, u32), CachedLine2DUniform>,
    slot_counts: HashMap<u64, u32>,
    frame_stamp: u64,
    last_uniform_writes: u64,
    staging_vertices: Vec<Line2DVertex>,
    staging_indices: Vec<u32>,
    submissions: Vec<Line2DSubmission>,
    sorted_vertices: Vec<Line2DVertex>,
    sorted_indices: Vec<u32>,
    batches: Vec<Line2DBatch>,
}

impl Line2DBatcher {
    /// Initial shared vertex capacity before geometric growth.
    pub const INITIAL_VERTICES: usize = 2048;
    /// Initial shared index capacity before geometric growth.
    pub const INITIAL_INDICES: usize = 4096;
    /// Grace window in frames before idle per-entity uniform buffers/bind groups are evicted.
    pub const MAX_IDLE_FRAMES: u64 = 120;

    /// Constructs a [`Line2DBatcher`] paired with `pipeline`.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, pipeline: &Line2DPipeline) -> Self {
        let vertex_capacity = Self::INITIAL_VERTICES;
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Line2D Vertex Buffer"),
            size: (vertex_capacity * mem::size_of::<Line2DVertex>()) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let index_capacity = Self::INITIAL_INDICES;
        let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Line2D Index Buffer"),
            size: (index_capacity * mem::size_of::<u32>()) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Line2D Camera Uniform Buffer"),
            size: mem::size_of::<[[f32; 4]; 4]>() as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Line2D Camera BindGroup"),
            layout: &pipeline.camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        let white_texture_view =
            create_white_1x1_texture_view(device, queue, "Line2D White Fallback Texture");

        Self {
            vertex_buffer,
            vertex_capacity,
            index_buffer,
            index_capacity,
            camera_buffer,
            camera_bind_group,
            white_texture_view,
            uniform_cache: HashMap::new(),
            slot_counts: HashMap::new(),
            frame_stamp: 0,
            last_uniform_writes: 0,
            staging_vertices: Vec::with_capacity(Self::INITIAL_VERTICES),
            staging_indices: Vec::with_capacity(Self::INITIAL_INDICES),
            submissions: Vec::with_capacity(64),
            sorted_vertices: Vec::with_capacity(Self::INITIAL_VERTICES),
            sorted_indices: Vec::with_capacity(Self::INITIAL_INDICES),
            batches: Vec::with_capacity(64),
        }
    }

    /// Resets CPU staging vectors without freeing capacity and advances the cache frame stamp.
    pub fn begin_frame(&mut self) {
        self.frame_stamp = self.frame_stamp.wrapping_add(1);
        self.last_uniform_writes = 0;
        self.slot_counts.clear();
        self.staging_vertices.clear();
        self.staging_indices.clear();
        self.submissions.clear();
        self.sorted_vertices.clear();
        self.sorted_indices.clear();
        self.batches.clear();
    }

    /// Updates the `@group(0)` orthographic camera view-projection matrix.
    pub fn update_camera(&self, queue: &wgpu::Queue, view_proj: &Matrix4<f32>) {
        let raw: [[f32; 4]; 4] = (*view_proj).into();
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&raw));
    }

    /// Queues one tessellated ribbon draw; empty or non-triangular slices are ignored.
    pub fn push_line(&mut self, desc: Line2DDrawDesc, vertices: &[Line2DVertex], indices: &[u32]) {
        let tri_len = (indices.len() / 3) * 3;
        if vertices.is_empty() || tri_len == 0 {
            return;
        }
        let src_vertex_start = self.staging_vertices.len();
        let src_index_start = self.staging_indices.len();
        self.staging_vertices.extend_from_slice(vertices);
        self.staging_indices.extend_from_slice(&indices[..tri_len]);
        let slot = self.slot_counts.entry(desc.entity_id).or_insert(0);
        let uniform_slot = *slot;
        *slot = slot.wrapping_add(1);
        self.submissions.push(Line2DSubmission {
            desc,
            uniform_slot,
            src_vertex_start,
            vertex_count: vertices.len(),
            src_index_start,
            index_count: tri_len,
        });
    }

    /// Sorts submissions, packs GPU vertex/index buffers, refreshes cached per-entity uniform
    /// bind groups, and prunes unused cache entries.
    pub fn finish_and_upload<'a, F>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &Line2DPipeline,
        lookup_texture_view: F,
    ) where
        F: Fn(u64) -> Option<&'a wgpu::TextureView>,
    {
        pack_sorted_line_batches(
            &mut self.submissions,
            &self.staging_vertices,
            &self.staging_indices,
            &mut self.sorted_vertices,
            &mut self.sorted_indices,
            &mut self.batches,
        );

        let stamp = self.frame_stamp;
        if !self.batches.is_empty() {
            self.grow_geometry_buffers_if_needed(device);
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

            for sub in &self.submissions {
                let d = sub.desc;
                let bg_key = Line2DBindGroupKey {
                    texture_id: d.texture_id,
                    texture_revision: d.texture_revision,
                    sampler_mode: d.sampler_mode,
                };
                let cache_key = (d.entity_id, sub.uniform_slot);
                let mut created = false;
                let entry = self.uniform_cache.entry(cache_key).or_insert_with(|| {
                    created = true;
                    CachedLine2DUniform {
                        buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Line2D Draw Uniform Buffer"),
                            contents: bytemuck::bytes_of(&d.uniform),
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        }),
                        last_uniform: d.uniform,
                        bind_group_key: None,
                        bind_group: None,
                        last_frame: stamp,
                    }
                });
                if created {
                    self.last_uniform_writes += 1;
                } else if entry.last_uniform != d.uniform {
                    queue.write_buffer(&entry.buffer, 0, bytemuck::bytes_of(&d.uniform));
                    entry.last_uniform = d.uniform;
                    self.last_uniform_writes += 1;
                }
                entry.last_frame = stamp;

                if entry.bind_group_key != Some(bg_key) || entry.bind_group.is_none() {
                    let view =
                        lookup_texture_view(d.texture_id).unwrap_or(&self.white_texture_view);
                    let sampler = pipeline.sampler_for(d.sampler_mode);
                    entry.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Line2D Draw BindGroup"),
                        layout: &pipeline.draw_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: entry.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(sampler),
                            },
                        ],
                    }));
                    entry.bind_group_key = Some(bg_key);
                }
            }
        }

        // Evict idle uniform buffers/bind groups after MAX_IDLE_FRAMES so single-frame hides do
        // not churn GPU allocations while despawned lines are reclaimed deterministically.
        self.uniform_cache
            .retain(|_, v| stamp.wrapping_sub(v.last_frame) <= Self::MAX_IDLE_FRAMES);
    }

    /// Returns the number of cached per-entity uniform buffers/bind groups currently retained.
    #[inline]
    #[must_use]
    pub fn cached_uniform_count(&self) -> usize {
        self.uniform_cache.len()
    }

    /// Returns how many uniform buffer uploads occurred during the most recent `finish_and_upload`.
    #[inline]
    #[must_use]
    pub fn last_uniform_writes(&self) -> u64 {
        self.last_uniform_writes
    }

    fn grow_geometry_buffers_if_needed(&mut self, device: &wgpu::Device) {
        if self.sorted_vertices.len() > self.vertex_capacity {
            self.vertex_capacity = self.sorted_vertices.len().next_power_of_two();
            self.vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Line2D Vertex Buffer (Resized)"),
                size: (self.vertex_capacity * mem::size_of::<Line2DVertex>())
                    as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if self.sorted_indices.len() > self.index_capacity {
            self.index_capacity = self.sorted_indices.len().next_power_of_two();
            self.index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Line2D Index Buffer (Resized)"),
                size: (self.index_capacity * mem::size_of::<u32>()) as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
    }

    /// Returns all sorted uploaded ribbon batches for interleaved replay.
    #[inline]
    #[must_use]
    pub fn batches(&self) -> &[Line2DBatch] {
        &self.batches
    }

    /// Binds shared vertex, index, and camera `@group(0)` state before drawing line batches.
    pub fn bind_shared_state<'a>(&'a self, rpass: &mut wgpu::RenderPass<'a>) {
        rpass.set_bind_group(0, &self.camera_bind_group, &[]);
        rpass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        rpass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
    }

    /// Records a single batch draw by index, switching pipeline only when `last_blend` changes.
    pub fn render_batch<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        pipeline: &'a Line2DPipeline,
        batch_idx: usize,
        last_blend: &mut Option<Line2DBlendMode>,
    ) {
        let Some(batch) = self.batches.get(batch_idx) else {
            return;
        };
        let Some(bg) = self
            .uniform_cache
            .get(&(batch.entity_id, batch.uniform_slot))
            .and_then(|c| c.bind_group.as_ref())
        else {
            return;
        };
        if *last_blend != Some(batch.blend_mode) {
            rpass.set_pipeline(pipeline.pipeline_for(batch.blend_mode));
            *last_blend = Some(batch.blend_mode);
        }
        rpass.set_bind_group(1, bg, &[]);
        rpass.draw_indexed(
            batch.first_index..(batch.first_index + batch.index_count),
            0,
            0..1,
        );
    }

    /// Renders all queued 2D ribbon batches in sorted order.
    pub fn render<'a>(&'a self, rpass: &mut wgpu::RenderPass<'a>, pipeline: &'a Line2DPipeline) {
        if self.batches.is_empty() {
            return;
        }
        self.bind_shared_state(rpass);
        let mut last_blend = None;
        for idx in 0..self.batches.len() {
            self.render_batch(rpass, pipeline, idx, &mut last_blend);
        }
    }
}

fn create_line2d_draw_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Line2D Draw BindGroupLayout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn create_line2d_sampler(device: &wgpu::Device, label: &str, repeat_u: bool) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        address_mode_u: if repeat_u {
            wgpu::AddressMode::Repeat
        } else {
            wgpu::AddressMode::ClampToEdge
        },
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

fn pack_sorted_line_batches(
    submissions: &mut [Line2DSubmission],
    staging_vertices: &[Line2DVertex],
    staging_indices: &[u32],
    out_vertices: &mut Vec<Line2DVertex>,
    out_indices: &mut Vec<u32>,
    out_batches: &mut Vec<Line2DBatch>,
) {
    out_vertices.clear();
    out_indices.clear();
    out_batches.clear();
    if submissions.is_empty() {
        return;
    }

    submissions.sort_by_key(|s| (s.desc.sort_key, s.desc.entity_id, s.uniform_slot));

    for sub in submissions.iter() {
        let base_vertex = out_vertices.len() as u32;
        let v_end = sub.src_vertex_start + sub.vertex_count;
        out_vertices.extend_from_slice(&staging_vertices[sub.src_vertex_start..v_end]);

        let first_index = out_indices.len() as u32;
        let i_end = sub.src_index_start + sub.index_count;
        let max_local = sub.vertex_count as u32;
        for &raw_idx in &staging_indices[sub.src_index_start..i_end] {
            let clamped = if raw_idx < max_local { raw_idx } else { 0 };
            out_indices.push(base_vertex + clamped);
        }

        out_batches.push(Line2DBatch {
            sort_layer_order: sub.desc.sort_key.layer_and_order(),
            entity_id: sub.desc.entity_id,
            uniform_slot: sub.uniform_slot,
            blend_mode: sub.desc.blend_mode,
            first_index,
            index_count: sub.index_count as u32,
        });
    }
}
