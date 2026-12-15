// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-blocking triple-buffered hardware GPU pass timestamp profiler.
//!
//! Uses `wgpu::Features::TIMESTAMP_QUERY` and `TIMESTAMP_QUERY_INSIDE_ENCODERS` when
//! supported by the active adapter, resolving completed frames asynchronously without
//! blocking the main render loop (`device.poll(wgpu::PollType::Poll)`).

use ae_diagnostic::{GpuPassExecutionTimings, decode_timestamp_deltas_ms};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

const RING_SLOTS: usize = 3;
const GPU_SPAN_COUNT: usize = 5;
const GPU_QUERY_COUNT: u32 = (GPU_SPAN_COUNT as u32) * 2;
const QUERY_STRIDE_BYTES: u64 = wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT;
const QUERY_STRIDE_U64: usize = (QUERY_STRIDE_BYTES as usize) / 8;
const READBACK_BYTES: u64 = (GPU_SPAN_COUNT as u64) * QUERY_STRIDE_BYTES;

const SLOT_IDLE: u8 = 0;
const SLOT_MAPPING: u8 = 1;
const SLOT_READY_OK: u8 = 2;
const SLOT_READY_ERR: u8 = 3;

struct ProfilerSlot {
    query_set: wgpu::QuerySet,
    resolve_buffer: wgpu::Buffer,
    readback_buffer: wgpu::Buffer,
    state: Arc<AtomicU8>,
    active_mask: u8,
}

impl ProfilerSlot {
    fn new(device: &wgpu::Device, index: usize) -> Self {
        let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("Aeon GPU Profiler QuerySet"),
            ty: wgpu::QueryType::Timestamp,
            count: GPU_QUERY_COUNT,
        });
        let resolve_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Aeon GPU Profiler Resolve"),
            size: READBACK_BYTES,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Aeon GPU Profiler Readback"),
            size: READBACK_BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let _ = index;
        Self {
            query_set,
            resolve_buffer,
            readback_buffer,
            state: Arc::new(AtomicU8::new(SLOT_IDLE)),
            active_mask: 0,
        }
    }
}

/// Triple-buffered non-blocking WGPU timestamp profiler measuring per-stage GPU execution time.
pub struct GpuPassProfiler {
    slots: [ProfilerSlot; RING_SLOTS],
    ns_per_tick: f32,
}

impl GpuPassProfiler {
    /// Initializes hardware timestamp query slots when the device supports encoder timestamps.
    ///
    /// Returns `None` cleanly on adapters without `TIMESTAMP_QUERY | TIMESTAMP_QUERY_INSIDE_ENCODERS`.
    #[must_use]
    pub fn try_new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        let required =
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if !device.features().contains(required) {
            return None;
        }
        let ns_per_tick = queue.get_timestamp_period();
        if !ns_per_tick.is_finite() || ns_per_tick <= 0.0 {
            return None;
        }
        let slots = std::array::from_fn(|i| ProfilerSlot::new(device, i));
        Some(Self { slots, ns_per_tick })
    }

    /// Non-blockingly polls completed timestamp readbacks, updates `latest`, and reserves an idle
    /// ring slot index for the incoming command encoder (returning `None` if all slots are busy).
    pub fn poll_and_reserve(
        &mut self,
        device: &wgpu::Device,
        latest: &mut GpuPassExecutionTimings,
    ) -> Option<usize> {
        latest.supported = true;
        let _ = device.poll(wgpu::PollType::Poll);

        for slot in &mut self.slots {
            match slot.state.load(Ordering::Acquire) {
                SLOT_READY_OK => {
                    {
                        if let Ok(view) = slot.readback_buffer.slice(..).get_mapped_range()
                            && view.len() >= READBACK_BYTES as usize
                        {
                            let words: &[u64] =
                                bytemuck::cast_slice(&view[..READBACK_BYTES as usize]);
                            let mut raw = [0u64; 10];
                            for i in 0..GPU_SPAN_COUNT {
                                let base = i * QUERY_STRIDE_U64;
                                raw[i * 2] = words[base];
                                raw[i * 2 + 1] = words[base + 1];
                            }
                            *latest = decode_timestamp_deltas_ms(
                                &raw,
                                slot.active_mask,
                                self.ns_per_tick,
                            );
                        }
                    }
                    slot.readback_buffer.unmap();
                    slot.active_mask = 0;
                    slot.state.store(SLOT_IDLE, Ordering::Release);
                }
                SLOT_READY_ERR => {
                    slot.active_mask = 0;
                    slot.state.store(SLOT_IDLE, Ordering::Release);
                }
                _ => {}
            }
        }

        self.slots.iter_mut().enumerate().find_map(|(idx, slot)| {
            if slot.state.load(Ordering::Acquire) == SLOT_IDLE {
                slot.active_mask = 0;
                Some(idx)
            } else {
                None
            }
        })
    }

    /// Writes the opening hardware timestamp for `span_idx` (`0..5`) into `encoder`.
    #[inline]
    pub fn write_span_start(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        slot_idx: usize,
        span_idx: usize,
    ) {
        if let Some(slot) = self.slots.get(slot_idx)
            && span_idx < GPU_SPAN_COUNT
        {
            encoder.write_timestamp(&slot.query_set, (span_idx as u32) * 2);
        }
    }

    /// Writes the closing hardware timestamp for `span_idx` (`0..5`) and records its bit in `active_mask`.
    #[inline]
    pub fn write_span_end(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        slot_idx: usize,
        span_idx: usize,
    ) {
        if let Some(slot) = self.slots.get_mut(slot_idx)
            && span_idx < GPU_SPAN_COUNT
        {
            slot.active_mask |= 1u8 << span_idx;
            encoder.write_timestamp(&slot.query_set, (span_idx as u32) * 2 + 1);
        }
    }

    /// Resolves strictly the active timestamp pairs recorded on `slot_idx` and copies to readback storage.
    pub fn resolve_and_copy(&self, encoder: &mut wgpu::CommandEncoder, slot_idx: usize) {
        let Some(slot) = self.slots.get(slot_idx) else {
            return;
        };
        if slot.active_mask == 0 {
            return;
        }
        for i in 0..GPU_SPAN_COUNT {
            if (slot.active_mask & (1u8 << i)) != 0 {
                let first = (i as u32) * 2;
                encoder.resolve_query_set(
                    &slot.query_set,
                    first..(first + 2),
                    &slot.resolve_buffer,
                    (i as u64) * QUERY_STRIDE_BYTES,
                );
            }
        }
        encoder.copy_buffer_to_buffer(
            &slot.resolve_buffer,
            0,
            &slot.readback_buffer,
            0,
            READBACK_BYTES,
        );
    }

    /// Kicks non-blocking `map_async(Read)` immediately after queue submission for `slot_idx`.
    pub fn begin_async_readback(&mut self, slot_idx: usize) {
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return;
        };
        if slot.active_mask == 0 {
            return;
        }
        slot.state.store(SLOT_MAPPING, Ordering::Release);
        let state_ref = Arc::clone(&slot.state);
        slot.readback_buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |res| {
                let next = if res.is_ok() {
                    SLOT_READY_OK
                } else {
                    SLOT_READY_ERR
                };
                state_ref.store(next, Ordering::Release);
            });
    }

    /// Field-level helper recording a closing timestamp directly on `profiler` so split-borrowing
    /// avoids aliasing `frame_scratch` inside `RenderState`.
    #[inline]
    pub(crate) fn end_span_opt(
        profiler: &mut Option<Self>,
        encoder: &mut wgpu::CommandEncoder,
        slot: Option<usize>,
        span_idx: usize,
    ) {
        if let (Some(p), Some(s)) = (profiler.as_mut(), slot) {
            p.write_span_end(encoder, s, span_idx);
        }
    }
}

impl crate::render::RenderState {
    #[inline]
    pub(crate) fn gpu_poll_and_reserve(&mut self) -> Option<usize> {
        self.gpu_profiler
            .as_mut()
            .and_then(|p| p.poll_and_reserve(&self.device, &mut self.last_gpu_timings))
    }

    #[inline]
    pub(crate) fn gpu_span_begin(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        slot: Option<usize>,
        span_idx: usize,
    ) {
        if let (Some(p), Some(s)) = (self.gpu_profiler.as_ref(), slot) {
            p.write_span_start(encoder, s, span_idx);
        }
    }

    #[inline]
    pub(crate) fn gpu_span_end(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        slot: Option<usize>,
        span_idx: usize,
    ) {
        if let (Some(p), Some(s)) = (self.gpu_profiler.as_mut(), slot) {
            p.write_span_end(encoder, s, span_idx);
        }
    }

    #[inline]
    pub(crate) fn gpu_resolve_and_copy(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        slot: Option<usize>,
    ) {
        if let (Some(p), Some(s)) = (self.gpu_profiler.as_ref(), slot) {
            p.resolve_and_copy(encoder, s);
        }
    }

    #[inline]
    pub(crate) fn gpu_begin_readback(&mut self, slot: Option<usize>) {
        if let (Some(p), Some(s)) = (self.gpu_profiler.as_mut(), slot) {
            p.begin_async_readback(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpu_profiler_query_buffer_alignment_and_constants() {
        assert_eq!(GPU_QUERY_COUNT, 10);
        assert_eq!(QUERY_STRIDE_BYTES % wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT, 0);
        assert_eq!(READBACK_BYTES % wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT, 0);
        assert_eq!(READBACK_BYTES % wgpu::COPY_BUFFER_ALIGNMENT, 0);
    }
}
