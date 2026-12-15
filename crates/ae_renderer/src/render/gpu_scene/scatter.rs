// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sparse CPU staging and WGSL compute scatter uploader for [`super::GpuSceneBuffer`].
//!
//! Coalesces small or contiguous delta runs directly into GPU destination offsets via
//! `queue.write_buffer`, and switches to a `@workgroup_size(64)` compute scatter pass for
//! non-contiguous multi-slot updates (`> 8` disjoint ranges) with `0` bytes uploaded when idle.

use super::types::{GpuInstanceMeta, GpuInstanceSlot, GpuSceneDeltaBatch};
use ae_pbr::{INSTANCE_SIZE, Instance};
use std::borrow::Cow;

const INITIAL_STAGING_CAPACITY: u32 = 256;
const MAX_DIRECT_CONTIGUOUS_RANGES: usize = 8;
const SCATTER_WORKGROUP_SIZE: u32 = 64;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct ScatterUniform {
    update_count: u32,
    dst_capacity: u32,
    _pad0: u32,
    _pad1: u32,
}

/// Inclusive-start contiguous slot run within [`GpuSceneDeltaBatch`] uploaded via one `write_buffer`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ContiguousSlotRange {
    /// Starting index inside the [`GpuSceneDeltaBatch`] staging vectors.
    pub delta_start: usize,
    /// Number of adjacent slots in this contiguous run (`>= 1`).
    pub count: usize,
    /// Starting destination [`GpuInstanceSlot`] on the GPU.
    pub dst_start_slot: u32,
}

/// Borrowed destination GPU storage buffers passed to [`GpuScatterUploader::stage`].
pub struct GpuScatterTarget<'a> {
    /// Destination retained `ae_pbr::Instance` GPU buffer.
    pub instance_buffer: &'a wgpu::Buffer,
    /// Destination retained [`GpuInstanceMeta`] GPU buffer.
    pub meta_buffer: &'a wgpu::Buffer,
    /// Current allocated slot capacity of the destination buffers.
    pub capacity: u32,
    /// Monotonic destination buffer generation incremented on reallocation.
    pub generation: u64,
}
/// Upload strategy selected for a frame's [`GpuSceneDeltaBatch`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum GpuSceneUploadPlan {
    /// Zero dirty slots this frame (`0` bytes uploaded, `0` compute dispatches).
    #[default]
    Idle,
    /// Delta coalesced into at most 8 contiguous direct `queue.write_buffer` ranges.
    DirectRanges { range_count: u32 },
    /// Sparse scattered updates staged for `@workgroup_size(64)` compute scatter dispatch.
    ComputeScatter { dirty_count: u32 },
}

/// Telemetry summarizing per-frame GPU scene upload work.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuSceneUploadStats {
    /// Selected upload execution mode.
    pub mode: GpuSceneUploadPlan,
    /// Total bytes written CPU -> GPU across direct or staging transfers (`0` when [`GpuSceneUploadPlan::Idle`]).
    pub uploaded_bytes: u64,
}

/// Groups adjacent in-bounds slots into contiguous runs, returning `false` when more than
/// `MAX_DIRECT_CONTIGUOUS_RANGES` disjoint ranges exist (signaling compute scatter instead).
///
/// Out-of-bounds slots (`slot.0 >= max_slot`) are skipped safely without corrupting bounds.
pub fn coalesce_contiguous_ranges(
    slots: &[GpuInstanceSlot],
    max_slot: u32,
    out_ranges: &mut Vec<ContiguousSlotRange>,
) -> bool {
    out_ranges.clear();
    let mut active: Option<ContiguousSlotRange> = None;

    for (idx, &slot) in slots.iter().enumerate() {
        if slot.0 >= max_slot {
            continue;
        }
        match active {
            Some(mut cur)
                if idx == cur.delta_start + cur.count
                    && slot.0 == cur.dst_start_slot + cur.count as u32 =>
            {
                cur.count += 1;
                active = Some(cur);
            }
            Some(finished) => {
                if out_ranges.len() + 1 >= MAX_DIRECT_CONTIGUOUS_RANGES {
                    out_ranges.clear();
                    return false;
                }
                out_ranges.push(finished);
                active = Some(ContiguousSlotRange {
                    delta_start: idx,
                    count: 1,
                    dst_start_slot: slot.0,
                });
            }
            None => {
                active = Some(ContiguousSlotRange {
                    delta_start: idx,
                    count: 1,
                    dst_start_slot: slot.0,
                });
            }
        }
    }

    if let Some(last) = active {
        out_ranges.push(last);
    }
    true
}

/// Owns the WGSL compute scatter pipeline, resizable sparse staging buffers, and cached
/// bind group for [`super::GpuSceneBuffer`].
pub struct GpuScatterUploader {
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    uniform_buffer: wgpu::Buffer,
    staging_slots: wgpu::Buffer,
    staging_instances: wgpu::Buffer,
    staging_metas: wgpu::Buffer,
    staging_capacity: u32,
    max_workgroups_per_dim: u32,
    bind_group: Option<wgpu::BindGroup>,
    bound_dst_generation: u64,
    pending_scatter_count: u32,
    ranges_scratch: Vec<ContiguousSlotRange>,
    filtered_slots_scratch: Vec<u32>,
    filtered_instances_scratch: Vec<Instance>,
    filtered_metas_scratch: Vec<GpuInstanceMeta>,
}

impl GpuScatterUploader {
    /// Initializes the WGSL compute scatter pipeline and small initial staging buffers.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GpuScene Scatter Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "../../shaders/gpu_scene_scatter.wgsl"
            ))),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GpuScene Scatter BGL"),
            entries: &[
                bgl_buffer_entry(0, wgpu::BufferBindingType::Uniform),
                bgl_buffer_entry(1, wgpu::BufferBindingType::Storage { read_only: true }),
                bgl_buffer_entry(2, wgpu::BufferBindingType::Storage { read_only: true }),
                bgl_buffer_entry(3, wgpu::BufferBindingType::Storage { read_only: true }),
                bgl_buffer_entry(4, wgpu::BufferBindingType::Storage { read_only: false }),
                bgl_buffer_entry(5, wgpu::BufferBindingType::Storage { read_only: false }),
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GpuScene Scatter Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("GpuScene Scatter Pipeline"),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some("cs_scatter"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GpuScene Scatter Uniform Buffer"),
            size: std::mem::size_of::<ScatterUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let staging_capacity = INITIAL_STAGING_CAPACITY;
        let (staging_slots, staging_instances, staging_metas) =
            create_staging_buffers(device, staging_capacity);

        let max_workgroups_per_dim = device
            .limits()
            .max_compute_workgroups_per_dimension
            .clamp(1, super::culling_math::MAX_COMPUTE_WORKGROUPS_PER_DIM);

        Self {
            pipeline,
            bind_group_layout,
            uniform_buffer,
            staging_slots,
            staging_instances,
            staging_metas,
            staging_capacity,
            max_workgroups_per_dim,
            bind_group: None,
            bound_dst_generation: u64::MAX,
            pending_scatter_count: 0,
            ranges_scratch: Vec::with_capacity(MAX_DIRECT_CONTIGUOUS_RANGES),
            filtered_slots_scratch: Vec::new(),
            filtered_instances_scratch: Vec::new(),
            filtered_metas_scratch: Vec::new(),
        }
    }

    /// Stages `delta` updates to GPU destination buffers directly (`<= 8` contiguous runs) or via
    /// sparse staging buffers for [`Self::record_compute_pass`], uploading `0` bytes when empty.
    pub fn stage(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: GpuScatterTarget<'_>,
        delta: &GpuSceneDeltaBatch,
    ) -> GpuSceneUploadStats {
        self.pending_scatter_count = 0;
        if delta.is_empty() || target.capacity == 0 {
            return GpuSceneUploadStats::default();
        }

        if coalesce_contiguous_ranges(&delta.slots, target.capacity, &mut self.ranges_scratch) {
            if self.ranges_scratch.is_empty() {
                return GpuSceneUploadStats::default();
            }
            let mut uploaded_bytes = 0_u64;
            let meta_stride = std::mem::size_of::<GpuInstanceMeta>() as u64;
            let inst_stride = INSTANCE_SIZE as u64;
            for range in &self.ranges_scratch {
                let end = range.delta_start + range.count;
                let dst_slot = u64::from(range.dst_start_slot);
                let inst_bytes = bytemuck::cast_slice(&delta.instances[range.delta_start..end]);
                let meta_bytes = bytemuck::cast_slice(&delta.metas[range.delta_start..end]);
                queue.write_buffer(target.instance_buffer, dst_slot * inst_stride, inst_bytes);
                queue.write_buffer(target.meta_buffer, dst_slot * meta_stride, meta_bytes);
                uploaded_bytes += inst_bytes.len() as u64 + meta_bytes.len() as u64;
            }
            return GpuSceneUploadStats {
                mode: GpuSceneUploadPlan::DirectRanges {
                    range_count: self.ranges_scratch.len() as u32,
                },
                uploaded_bytes,
            };
        }

        self.filtered_slots_scratch.clear();
        self.filtered_instances_scratch.clear();
        self.filtered_metas_scratch.clear();
        for (i, &slot) in delta.slots.iter().enumerate() {
            if slot.0 < target.capacity {
                self.filtered_slots_scratch.push(slot.0);
                self.filtered_instances_scratch.push(delta.instances[i]);
                self.filtered_metas_scratch.push(delta.metas[i]);
            }
        }
        let dirty_count = self.filtered_slots_scratch.len() as u32;
        if dirty_count == 0 {
            return GpuSceneUploadStats::default();
        }

        let staging_resized = self.ensure_staging_capacity(device, dirty_count);
        let dispatch_count = dirty_count.min(self.staging_capacity);
        if dispatch_count == 0 {
            return GpuSceneUploadStats::default();
        }
        if staging_resized
            || self.bind_group.is_none()
            || self.bound_dst_generation != target.generation
        {
            self.bind_group = Some(create_scatter_bind_group(
                device,
                &self.bind_group_layout,
                &ScatterBindSources {
                    uniform_buffer: &self.uniform_buffer,
                    staging_slots: &self.staging_slots,
                    staging_instances: &self.staging_instances,
                    staging_metas: &self.staging_metas,
                },
                &target,
            ));
            self.bound_dst_generation = target.generation;
        }

        let uniform = ScatterUniform {
            update_count: dispatch_count,
            dst_capacity: target.capacity,
            _pad0: 0,
            _pad1: 0,
        };
        let used = dispatch_count as usize;
        let slot_bytes = bytemuck::cast_slice(&self.filtered_slots_scratch[..used]);
        let inst_bytes = bytemuck::cast_slice(&self.filtered_instances_scratch[..used]);
        let meta_bytes = bytemuck::cast_slice(&self.filtered_metas_scratch[..used]);
        let uniform_bytes = bytemuck::bytes_of(&uniform);

        queue.write_buffer(&self.uniform_buffer, 0, uniform_bytes);
        queue.write_buffer(&self.staging_slots, 0, slot_bytes);
        queue.write_buffer(&self.staging_instances, 0, inst_bytes);
        queue.write_buffer(&self.staging_metas, 0, meta_bytes);

        self.pending_scatter_count = dispatch_count;
        GpuSceneUploadStats {
            mode: GpuSceneUploadPlan::ComputeScatter {
                dirty_count: dispatch_count,
            },
            uploaded_bytes: (uniform_bytes.len()
                + slot_bytes.len()
                + inst_bytes.len()
                + meta_bytes.len()) as u64,
        }
    }

    /// Dispatches the compute scatter pass onto `encoder` when [`Self::stage`] queued sparse writes,
    /// returning the number of compute dispatches recorded (`1` when active, `0` otherwise).
    pub fn record_compute_pass(&mut self, encoder: &mut wgpu::CommandEncoder) -> u32 {
        let count = self.pending_scatter_count;
        if count == 0 {
            return 0;
        }
        let Some(ref bind_group) = self.bind_group else {
            self.pending_scatter_count = 0;
            return 0;
        };
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("GpuScene Sparse Scatter Pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            let (gx, gy) = super::culling_math::compute_2d_dispatch_dims(
                count,
                SCATTER_WORKGROUP_SIZE,
                self.max_workgroups_per_dim,
            );
            pass.dispatch_workgroups(gx, gy, 1);
        }
        self.pending_scatter_count = 0;
        1
    }

    /// Returns allocated VRAM bytes across uniform and sparse staging buffers.
    #[inline]
    #[must_use]
    pub const fn vram_bytes(&self) -> usize {
        std::mem::size_of::<ScatterUniform>()
            + self.staging_capacity as usize
                * (std::mem::size_of::<u32>()
                    + INSTANCE_SIZE
                    + std::mem::size_of::<GpuInstanceMeta>())
    }

    fn ensure_staging_capacity(&mut self, device: &wgpu::Device, required: u32) -> bool {
        if required <= self.staging_capacity {
            return false;
        }
        let max_slots =
            super::culling_math::max_storage_elements_for_device(device, INSTANCE_SIZE as u64);
        let new_cap = super::culling_math::compute_scaled_buffer_capacity(
            required,
            INITIAL_STAGING_CAPACITY,
            max_slots,
        );
        if new_cap <= self.staging_capacity {
            log::error!(
                "GpuScene scatter staging reached GPU storage limit ({} elements); truncating batch from {required}",
                self.staging_capacity
            );
            return false;
        }
        let (new_slots, new_instances, new_metas) = create_staging_buffers(device, new_cap);
        self.staging_slots.destroy();
        self.staging_instances.destroy();
        self.staging_metas.destroy();
        self.staging_slots = new_slots;
        self.staging_instances = new_instances;
        self.staging_metas = new_metas;
        self.staging_capacity = new_cap;
        true
    }
}

fn bgl_buffer_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn create_staging_buffers(
    device: &wgpu::Device,
    capacity: u32,
) -> (wgpu::Buffer, wgpu::Buffer, wgpu::Buffer) {
    let count = u64::from(capacity.max(1));
    let staging_slots = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuScene Staging Slots"),
        size: count * std::mem::size_of::<u32>() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let staging_instances = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuScene Staging Instances"),
        size: count * INSTANCE_SIZE as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let staging_metas = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuScene Staging Metas"),
        size: count * std::mem::size_of::<GpuInstanceMeta>() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    (staging_slots, staging_instances, staging_metas)
}

struct ScatterBindSources<'a> {
    uniform_buffer: &'a wgpu::Buffer,
    staging_slots: &'a wgpu::Buffer,
    staging_instances: &'a wgpu::Buffer,
    staging_metas: &'a wgpu::Buffer,
}

fn create_scatter_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sources: &ScatterBindSources<'_>,
    target: &GpuScatterTarget<'_>,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("GpuScene Scatter Bind Group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: sources.uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: sources.staging_slots.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: sources.staging_instances.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: sources.staging_metas.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: target.instance_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: target.meta_buffer.as_entire_binding(),
            },
        ],
    })
}
