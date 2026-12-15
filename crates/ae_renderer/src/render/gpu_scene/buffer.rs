// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent GPU storage buffers (`instance_buffer`, `meta_buffer`), sparse scatter uploader,
//! and safe geometric resize with retained copy preservation.

use super::allocator::GpuSceneSlotAllocator;
use super::scatter::{GpuScatterTarget, GpuScatterUploader, GpuSceneUploadStats};
use super::sync::{GpuSceneSyncParams, GpuSceneTracker};
use super::types::{GpuInstanceMeta, GpuSceneDeltaBatch, GpuSceneSyncStats};
use ae_pbr::INSTANCE_SIZE;

const INITIAL_SLOT_CAPACITY: u32 = 256;

/// Persistent GPU scene storage pairing WGPU `Instance` and [`GpuInstanceMeta`] buffers with
/// [`GpuSceneTracker`], [`GpuSceneDeltaBatch`], and [`GpuScatterUploader`].
pub struct GpuSceneBuffer {
    /// Persistent GPU buffer storing per-slot `ae_pbr::Instance` matrices and tints.
    pub instance_buffer: wgpu::Buffer,
    /// Persistent GPU storage buffer storing per-slot [`GpuInstanceMeta`] culling & material tags.
    pub meta_buffer: wgpu::Buffer,
    /// Allocated slot capacity of both GPU buffers.
    pub capacity: u32,
    dst_generation: u64,
    /// Incremental ECS change tracker and stable slot allocator.
    pub tracker: GpuSceneTracker,
    /// Retained CPU-side dirty slot batch accumulated until GPU upload runs.
    pub delta: GpuSceneDeltaBatch,
    merge_scratch_delta: GpuSceneDeltaBatch,
    pending_sync_unflushed: bool,
    /// Sparse staging and compute scatter uploader.
    pub scatter: GpuScatterUploader,
    /// Upload mode and byte telemetry from the most recent [`Self::stage_pending_uploads`] call.
    pub last_upload_stats: GpuSceneUploadStats,
}

impl GpuSceneBuffer {
    /// Allocates persistent GPU scene storage buffers (`32 KiB`) and the sparse compute scatter
    /// uploader pipeline.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let capacity = INITIAL_SLOT_CAPACITY;
        let (instance_buffer, meta_buffer) = create_buffers(device, capacity);
        Self {
            instance_buffer,
            meta_buffer,
            capacity,
            dst_generation: 0,
            tracker: GpuSceneTracker::default(),
            delta: GpuSceneDeltaBatch::default(),
            merge_scratch_delta: GpuSceneDeltaBatch::default(),
            pending_sync_unflushed: false,
            scatter: GpuScatterUploader::new(device),
            last_upload_stats: GpuSceneUploadStats::default(),
        }
    }

    /// Synchronizes ECS additions, dirties, selection toggles, and despawns into [`Self::delta`]
    /// without scanning untouched static entities, safely preserving any unflushed prior frame
    /// deltas if a previous render pass was skipped.
    pub fn sync_delta(&mut self, params: &GpuSceneSyncParams<'_>) -> GpuSceneSyncStats {
        if !self.pending_sync_unflushed {
            let stats = self.tracker.sync_from_world(params, &mut self.delta);
            self.pending_sync_unflushed = !self.delta.is_empty();
            return stats;
        }
        let stats = self
            .tracker
            .sync_from_world(params, &mut self.merge_scratch_delta);
        self.delta.merge_from(&self.merge_scratch_delta);
        self.merge_scratch_delta.clear();
        self.pending_sync_unflushed = !self.delta.is_empty();
        stats
    }

    /// Stages all accumulated [`Self::delta`] updates to the GPU (`0` bytes when empty), growing
    /// destination storage buffers geometrically if needed and clearing [`Self::delta`].
    pub fn stage_pending_uploads(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> GpuSceneUploadStats {
        if self.delta.is_empty() {
            self.pending_sync_unflushed = false;
            self.last_upload_stats = GpuSceneUploadStats::default();
            return self.last_upload_stats;
        }
        self.ensure_capacity(device, queue, self.tracker.allocator.high_water_mark());
        let stats = self.scatter.stage(
            device,
            queue,
            GpuScatterTarget {
                instance_buffer: &self.instance_buffer,
                meta_buffer: &self.meta_buffer,
                capacity: self.capacity,
                generation: self.dst_generation,
            },
            &self.delta,
        );
        self.delta.clear();
        self.pending_sync_unflushed = false;
        self.last_upload_stats = stats;
        stats
    }

    /// Encodes the GPU compute scatter pass onto `encoder` when [`Self::stage_pending_uploads`]
    /// selected sparse compute scatter, returning the recorded compute dispatch count (`0` or `1`).
    pub fn record_scatter_pass(&mut self, encoder: &mut wgpu::CommandEncoder) -> u32 {
        self.scatter.record_compute_pass(encoder)
    }

    /// Grows GPU buffers geometrically (`next_power_of_two`) when `required_slots > self.capacity`,
    /// preserving retained buffer contents via GPU copy and calling `.destroy()` on old buffers to
    /// prevent driver VRAM leaks.
    ///
    /// Returns `true` when buffers were reallocated.
    pub fn ensure_capacity(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        required_slots: u32,
    ) -> bool {
        if required_slots <= self.capacity {
            return false;
        }
        let max_slots =
            super::culling_math::max_storage_elements_for_device(device, INSTANCE_SIZE as u64).min(
                super::culling_math::max_storage_elements_for_device(
                    device,
                    std::mem::size_of::<GpuInstanceMeta>() as u64,
                ),
            );
        let new_capacity = super::culling_math::compute_scaled_buffer_capacity(
            required_slots,
            INITIAL_SLOT_CAPACITY,
            max_slots,
        );
        if new_capacity <= self.capacity {
            log::error!(
                "GpuSceneBuffer reached GPU storage binding limit ({} slots); clamping requested {required_slots} slots",
                self.capacity
            );
            return false;
        }
        let (new_instance_buf, new_meta_buf) = create_buffers(device, new_capacity);

        let copy_slots = u64::from(self.capacity);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("GpuSceneBuffer Resize Copy Encoder"),
        });
        encoder.copy_buffer_to_buffer(
            &self.instance_buffer,
            0,
            &new_instance_buf,
            0,
            copy_slots * INSTANCE_SIZE as u64,
        );
        encoder.copy_buffer_to_buffer(
            &self.meta_buffer,
            0,
            &new_meta_buf,
            0,
            copy_slots * std::mem::size_of::<GpuInstanceMeta>() as u64,
        );
        queue.submit(std::iter::once(encoder.finish()));

        self.instance_buffer.destroy();
        self.meta_buffer.destroy();
        self.instance_buffer = new_instance_buf;
        self.meta_buffer = new_meta_buf;
        self.capacity = new_capacity;
        self.dst_generation = self.dst_generation.wrapping_add(1);
        true
    }

    /// Returns an immutable reference to the stable slot allocator.
    #[inline]
    #[must_use]
    pub const fn allocator(&self) -> &GpuSceneSlotAllocator {
        &self.tracker.allocator
    }

    /// Returns the monotonic generation counter incremented whenever `instance_buffer` or
    /// `meta_buffer` is reallocated on capacity growth.
    #[inline]
    #[must_use]
    pub const fn buffer_generation(&self) -> u64 {
        self.dst_generation
    }

    /// Returns total allocated Video RAM footprint (in bytes) across destination and scatter buffers.
    #[inline]
    #[must_use]
    pub const fn vram_bytes(&self) -> usize {
        self.capacity as usize * (INSTANCE_SIZE + std::mem::size_of::<GpuInstanceMeta>())
            + self.scatter.vram_bytes()
    }
}

fn create_buffers(device: &wgpu::Device, capacity: u32) -> (wgpu::Buffer, wgpu::Buffer) {
    let slots = u64::from(capacity.max(1));
    let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuScene Retained Instance Buffer"),
        size: slots * INSTANCE_SIZE as u64,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::VERTEX
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let meta_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuScene Retained Meta Buffer"),
        size: slots * std::mem::size_of::<GpuInstanceMeta>() as u64,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    (instance_buffer, meta_buffer)
}
