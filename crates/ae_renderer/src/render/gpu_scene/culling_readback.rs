// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Triple-buffered non-blocking GPU readback for [`super::GpuCullingSystem`] atomic counters and
//! surviving pass-0 indirect draw counts.
//!
//! Uses a ring of three `COPY_DST | MAP_READ` staging buffers polled with
//! `wgpu::PollType::Poll` so per-frame culling, Hi-Z occlusion, and surviving geometry stats stay
//! lock-free without introducing synchronous GPU stalls.

use super::culling_math::{DrawIndexedIndirectCmd, DrawIndirectCmd, NUM_PRIMITIVE_CULL_ROUTES};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

const RING_SLOTS: usize = 3;
const STATS_BYTES: u64 = 16;
const PRIM_CMD_BYTES: u64 = std::mem::size_of::<DrawIndirectCmd>() as u64;
const MODEL_CMD_BYTES: u64 = std::mem::size_of::<DrawIndexedIndirectCmd>() as u64;
const INITIAL_BUFFER_BYTES: u64 =
    STATS_BYTES + (NUM_PRIMITIVE_CULL_ROUTES as u64) * PRIM_CMD_BYTES + 256;

const SLOT_IDLE: u8 = 0;
const SLOT_MAPPING: u8 = 1;
const SLOT_READY_OK: u8 = 2;
const SLOT_READY_ERR: u8 = 3;

/// Decoded non-blocking GPU compute culling telemetry from the latest completed frame readback.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuCullReadbackStats {
    /// Total indirect instances surviving camera frustum and previous-frame Hi-Z culling (`pass 0`).
    pub main_visible: u32,
    /// Indirect instances culled by the GPU camera frustum test (`pass 0`).
    pub main_frustum_culled: u32,
    /// Indirect instances occluded by the previous-frame conservative `MAX` Hi-Z test (`pass 0`).
    pub main_hiz_culled: u32,
    /// Total indirect instances surviving directional shadow cascade frustum tests (`pass 1..=4`).
    pub shadow_visible: u32,
    /// Surviving pass-0 indirect instance counts ordered `[Triangle, Cube, Sphere, Cylinder, Capsule, Torus]`.
    pub prim_survived_counts: [u32; NUM_PRIMITIVE_CULL_ROUTES],
    /// Surviving pass-0 indirect instance counts indexed identically to `GpuSceneTracker::model_handles()`.
    pub model_survived_counts: Vec<u32>,
}

/// Computes packed staging byte layout `(stats_bytes, prim_bytes, model_bytes, total_bytes)`.
#[inline]
#[must_use]
pub(super) const fn compute_readback_layout(
    prim_routes: u32,
    model_routes: u32,
) -> (u64, u64, u64, u64) {
    let prim_bytes = (prim_routes as u64) * PRIM_CMD_BYTES;
    let model_bytes = (model_routes as u64) * MODEL_CMD_BYTES;
    let total = STATS_BYTES + prim_bytes + model_bytes;
    (STATS_BYTES, prim_bytes, model_bytes, total)
}

/// Decodes packed GPU readback bytes into `out` safely, returning `false` if truncated or malformed.
///
/// Expected layout: `[CullAtomicStats: 16B][pass-0 prim_indirect: prim_routes*16B][pass-0 model_indirect: model_routes*20B]`.
pub fn decode_cull_readback_bytes(
    bytes: &[u8],
    prim_routes: u32,
    model_routes: u32,
    out: &mut GpuCullReadbackStats,
) -> bool {
    let prim_count = prim_routes as usize;
    if prim_count > NUM_PRIMITIVE_CULL_ROUTES {
        return false;
    }
    let (_, prim_bytes, _, total_bytes) = compute_readback_layout(prim_routes, model_routes);
    if bytes.len() < total_bytes as usize {
        return false;
    }

    out.main_visible = read_u32_le(bytes, 0);
    out.main_frustum_culled = read_u32_le(bytes, 4);
    out.main_hiz_culled = read_u32_le(bytes, 8);
    out.shadow_visible = read_u32_le(bytes, 12);

    out.prim_survived_counts = [0; NUM_PRIMITIVE_CULL_ROUTES];
    for (i, dst) in out
        .prim_survived_counts
        .iter_mut()
        .take(prim_count)
        .enumerate()
    {
        let base = (STATS_BYTES as usize) + i * (PRIM_CMD_BYTES as usize);
        *dst = read_u32_le(bytes, base + 4);
    }

    out.model_survived_counts.clear();
    let model_base = (STATS_BYTES + prim_bytes) as usize;
    for i in 0..(model_routes as usize) {
        let base = model_base + i * (MODEL_CMD_BYTES as usize);
        out.model_survived_counts.push(read_u32_le(bytes, base + 4));
    }
    true
}

#[inline]
fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    let mut raw = [0_u8; 4];
    raw.copy_from_slice(&bytes[offset..offset + 4]);
    u32::from_le_bytes(raw)
}

struct CullReadbackSlot {
    buffer: wgpu::Buffer,
    cap_bytes: u64,
    copy_bytes: u64,
    prim_routes: u32,
    model_routes: u32,
    has_copy: bool,
    state: Arc<AtomicU8>,
}

impl CullReadbackSlot {
    fn new(device: &wgpu::Device) -> Self {
        Self {
            buffer: create_readback_buffer(device, INITIAL_BUFFER_BYTES),
            cap_bytes: INITIAL_BUFFER_BYTES,
            copy_bytes: 0,
            prim_routes: 0,
            model_routes: 0,
            has_copy: false,
            state: Arc::new(AtomicU8::new(SLOT_IDLE)),
        }
    }

    fn ensure_capacity(&mut self, device: &wgpu::Device, needed_bytes: u64) {
        if needed_bytes <= self.cap_bytes {
            return;
        }
        let next_cap = needed_bytes.max(INITIAL_BUFFER_BYTES).next_power_of_two();
        self.buffer.destroy();
        self.buffer = create_readback_buffer(device, next_cap);
        self.cap_bytes = next_cap;
    }
}

fn create_readback_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("GpuCulling Stats Readback Staging"),
        size: size.max(16),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    })
}

/// Non-blocking triple-buffered readback orchestrator for [`super::GpuCullingSystem`].
pub(crate) struct GpuCullReadbackRing {
    slots: [CullReadbackSlot; RING_SLOTS],
    latest: GpuCullReadbackStats,
    has_latest: bool,
}

impl GpuCullReadbackRing {
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            slots: std::array::from_fn(|_| CullReadbackSlot::new(device)),
            latest: GpuCullReadbackStats::default(),
            has_latest: false,
        }
    }

    #[inline]
    pub const fn invalidate_latest(&mut self) {
        self.has_latest = false;
    }

    #[inline]
    #[must_use]
    pub const fn latest(&self) -> Option<&GpuCullReadbackStats> {
        if self.has_latest {
            Some(&self.latest)
        } else {
            None
        }
    }

    /// Polls any completed async readbacks without blocking and optionally reserves an idle ring
    /// slot sized for `(prim_routes, model_routes)` when `reserve_slot` is `true`.
    pub fn poll_and_reserve(
        &mut self,
        device: &wgpu::Device,
        reserve_slot: bool,
        prim_routes: u32,
        model_routes: u32,
    ) -> Option<usize> {
        let _ = device.poll(wgpu::PollType::Poll);

        for slot in &mut self.slots {
            match slot.state.load(Ordering::Acquire) {
                SLOT_READY_OK => {
                    let read_len = slot.copy_bytes;
                    if read_len >= STATS_BYTES
                        && let Ok(view) = slot.buffer.slice(0..read_len).get_mapped_range()
                        && decode_cull_readback_bytes(
                            &view,
                            slot.prim_routes,
                            slot.model_routes,
                            &mut self.latest,
                        )
                    {
                        self.has_latest = true;
                    }
                    slot.buffer.unmap();
                    slot.has_copy = false;
                    slot.state.store(SLOT_IDLE, Ordering::Release);
                }
                SLOT_READY_ERR => {
                    slot.has_copy = false;
                    slot.state.store(SLOT_IDLE, Ordering::Release);
                }
                _ => {}
            }
        }

        if !reserve_slot {
            return None;
        }

        let (_, _, _, needed_bytes) = compute_readback_layout(prim_routes, model_routes);
        let idx = self
            .slots
            .iter()
            .position(|slot| slot.state.load(Ordering::Acquire) == SLOT_IDLE)?;
        let slot = &mut self.slots[idx];
        slot.ensure_capacity(device, needed_bytes);
        slot.prim_routes = prim_routes;
        slot.model_routes = model_routes;
        slot.copy_bytes = needed_bytes;
        slot.has_copy = false;
        Some(idx)
    }

    /// Encodes GPU buffer-to-buffer copies from `stats`, pass-0 `prim_indirect`, and pass-0
    /// `model_indirect` into `slot_idx`.
    pub fn record_copy(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        slot_idx: usize,
        stats_buf: &wgpu::Buffer,
        prim_buf: &wgpu::Buffer,
        model_buf: &wgpu::Buffer,
    ) {
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return;
        };
        let (stats_bytes, prim_bytes, model_bytes, total_bytes) =
            compute_readback_layout(slot.prim_routes, slot.model_routes);
        if total_bytes > slot.cap_bytes {
            return;
        }
        encoder.copy_buffer_to_buffer(stats_buf, 0, &slot.buffer, 0, stats_bytes);
        if prim_bytes > 0 {
            encoder.copy_buffer_to_buffer(prim_buf, 0, &slot.buffer, stats_bytes, prim_bytes);
        }
        if model_bytes > 0 {
            encoder.copy_buffer_to_buffer(
                model_buf,
                0,
                &slot.buffer,
                stats_bytes + prim_bytes,
                model_bytes,
            );
        }
        slot.copy_bytes = total_bytes;
        slot.has_copy = true;
    }

    /// Submits non-blocking `map_async(Read)` for `slot_idx` right after `queue.submit`.
    pub fn begin_async_readback(&mut self, slot_idx: usize) {
        let Some(slot) = self.slots.get_mut(slot_idx) else {
            return;
        };
        if !slot.has_copy || slot.copy_bytes == 0 {
            return;
        }
        slot.state.store(SLOT_MAPPING, Ordering::Release);
        let state_ref = Arc::clone(&slot.state);
        slot.buffer
            .slice(0..slot.copy_bytes)
            .map_async(wgpu::MapMode::Read, move |res| {
                let next = if res.is_ok() {
                    SLOT_READY_OK
                } else {
                    SLOT_READY_ERR
                };
                state_ref.store(next, Ordering::Release);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_cull_readback_bytes_decodes_golden_and_rejects_malformed_slices() {
        // Golden layout: 6 primitive routes + 2 model routes -> 16 + 96 + 40 = 152 bytes.
        let mut raw = Vec::new();
        for w in [42_u32, 128, 847, 99] {
            raw.extend_from_slice(&w.to_le_bytes());
        }
        let expected_prims = [0_u32, 40, 2, 0, 0, 0];
        for (prim_idx, &count) in expected_prims.iter().enumerate() {
            for w in [36_u32, count, (prim_idx as u32) * 3, 0] {
                raw.extend_from_slice(&w.to_le_bytes());
            }
        }
        for &count in &[11_u32, 7] {
            for w in [120_u32, count, 0, 0, 0] {
                raw.extend_from_slice(&w.to_le_bytes());
            }
        }

        let mut stats = GpuCullReadbackStats::default();
        assert!(decode_cull_readback_bytes(&raw, 6, 2, &mut stats));
        assert_eq!(stats.main_visible, 42);
        assert_eq!(stats.main_frustum_culled, 128);
        assert_eq!(stats.main_hiz_culled, 847);
        assert_eq!(stats.shadow_visible, 99);
        assert_eq!(stats.prim_survived_counts, expected_prims);
        assert_eq!(stats.model_survived_counts, vec![11, 7]);

        // Negative boundary checks: truncated byte slice and out-of-range primitive route count.
        assert!(!decode_cull_readback_bytes(
            &raw[..raw.len() - 4],
            6,
            2,
            &mut stats
        ));
        assert!(!decode_cull_readback_bytes(&raw, 7, 2, &mut stats));
    }
}
