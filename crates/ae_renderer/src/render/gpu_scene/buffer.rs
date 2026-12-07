// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent GPU storage buffers (`instance_buffer`, `meta_buffer`) with safe geometric resize.

use super::allocator::GpuSceneSlotAllocator;
use super::sync::{GpuSceneSyncParams, GpuSceneTracker};
use super::types::{GpuInstanceMeta, GpuSceneDeltaBatch, GpuSceneSyncStats};
use ae_pbr::INSTANCE_SIZE;

const INITIAL_SLOT_CAPACITY: u32 = 256;

/// Persistent GPU scene storage pairing WGPU `Instance` and [`GpuInstanceMeta`] buffers with
/// [`GpuSceneTracker`] and reusable [`GpuSceneDeltaBatch`] staging buffers.
pub struct GpuSceneBuffer {
    /// Persistent GPU buffer storing per-slot `ae_pbr::Instance` matrices and tints.
    pub instance_buffer: wgpu::Buffer,
    /// Persistent GPU storage buffer storing per-slot [`GpuInstanceMeta`] culling & material tags.
    pub meta_buffer: wgpu::Buffer,
    /// Allocated slot capacity of both GPU buffers.
    pub capacity: u32,
    /// Incremental ECS change tracker and stable slot allocator.
    pub tracker: GpuSceneTracker,
    /// Retained CPU-side dirty slot batch populated by [`Self::sync_delta`].
    pub delta: GpuSceneDeltaBatch,
}

impl GpuSceneBuffer {
    /// Allocates persistent GPU scene storage buffers with an initial `256`-slot capacity (`32 KiB`).
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let capacity = INITIAL_SLOT_CAPACITY;
        let (instance_buffer, meta_buffer) = create_buffers(device, capacity);
        Self {
            instance_buffer,
            meta_buffer,
            capacity,
            tracker: GpuSceneTracker::default(),
            delta: GpuSceneDeltaBatch::default(),
        }
    }

    /// Synchronizes ECS additions, dirties, selection toggles, and despawns into [`Self::delta`]
    /// without scanning untouched static entities, returning summary statistics.
    pub fn sync_delta(&mut self, params: &GpuSceneSyncParams<'_>) -> GpuSceneSyncStats {
        self.tracker.sync_from_world(params, &mut self.delta)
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
        let new_capacity = required_slots
            .max(INITIAL_SLOT_CAPACITY)
            .next_power_of_two();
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
        true
    }

    /// Returns an immutable reference to the stable slot allocator.
    #[inline]
    #[must_use]
    pub const fn allocator(&self) -> &GpuSceneSlotAllocator {
        &self.tracker.allocator
    }

    /// Returns total allocated Video RAM footprint (in bytes) across both persistent scene buffers.
    #[inline]
    #[must_use]
    pub const fn vram_bytes(&self) -> usize {
        self.capacity as usize * (INSTANCE_SIZE + std::mem::size_of::<GpuInstanceMeta>())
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