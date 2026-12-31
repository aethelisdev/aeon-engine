// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical `#![no_std]` C-ABI POD structs, atomic slab/scratch buffers, and `"aeon"` host FFI
//! wrappers matching `ae_scripting_wasm` byte-for-byte.

use core::sync::atomic::{AtomicU32, Ordering};

/// Scratch transfer capacity matching `ae_scripting_wasm::HOST_SCRATCH_CAPACITY` (`16 KiB`).
pub const HOST_SCRATCH_CAPACITY: usize = 16 * 1024;
const SCRATCH_U32_WORDS: usize = HOST_SCRATCH_CAPACITY / 4;

/// Fixed 48-byte `#[repr(C)]` per-frame context written directly by the host into linear memory.
///
/// Mirrors `ae_scripting_wasm::FrameContextSlab` (`size = 48`, `align = 8`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameContext {
    /// Current step delta time in seconds (`dt` or `fixed_dt`).
    pub dt: f32,
    /// Fixed physics step delta time in seconds.
    pub fixed_dt: f32,
    /// Total accumulated Play elapsed time in seconds.
    pub elapsed_time: f32,
    /// Explicit alignment padding keeping `frame_count` 8-byte aligned.
    pub _pad0: u32,
    /// Monotonic variable-frame step counter.
    pub frame_count: u64,
    /// Clamped movement input axis `[x, y]`.
    pub move_xy: [f32; 2],
    /// Look input axis `[yaw, pitch]`.
    pub look_xy: [f32; 2],
    /// Hardware mouse delta `[dx, dy]` for the current frame.
    pub mouse_delta_xy: [f32; 2],
}

/// Packed 48-byte `#[repr(C)]` transform row exchanged via `batch_get/set_transforms`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BatchTransformEntry {
    /// Target entity identifier (`0` when skipping invalid slot).
    pub entity_bits: u64,
    /// Local translation `[x, y, z]`.
    pub position: [f32; 3],
    /// Local quaternion orientation `[x, y, z, w]`.
    pub rotation_quat: [f32; 4],
    /// Local non-uniform scale `[x, y, z]`.
    pub scale: [f32; 3],
}

/// Packed 24-byte `#[repr(C)]` velocity row exchanged via `batch_get/set_velocities`.
///
/// Mirrors `ae_scripting_wasm::BatchVelocityEntry` (`size = 24`, `align = 8`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BatchVelocityEntry {
    /// Target entity identifier (`0` when skipping invalid slot).
    pub entity_bits: u64,
    /// Linear velocity `[vx, vy, vz]` in world units per second.
    pub velocity: [f32; 3],
    /// Explicit alignment padding keeping stride 24 bytes (multiple of 8).
    pub _pad0: u32,
}

/// Packed 40-byte `#[repr(C)]` physics raycast hit result.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RaycastHit {
    /// Hit entity packed bits (`0` if no hit).
    pub entity_bits: u64,
    /// World-space contact point `[x, y, z]`.
    pub point: [f32; 3],
    /// World-space contact surface normal `[x, y, z]`.
    pub normal: [f32; 3],
    /// Distance from ray origin to hit point.
    pub distance: f32,
    /// Explicit alignment padding keeping stride a multiple of 8 bytes.
    pub _pad0: f32,
}

/// Packed 48-byte `#[repr(C)]` 2D physics spatial query hit result.
///
/// Mirrors `ae_scripting_wasm::WasmRaycastHit2D` byte-for-byte.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RaycastHit2D {
    /// Hit collider entity packed bits (`0` if no hit).
    pub collider_entity_bits: u64,
    /// Owning rigid-body entity bits (`0` when attached to body-less static collider).
    pub body_entity_bits: u64,
    /// World-space surface contact point `[x, y]`.
    pub point: [f32; 2],
    /// World-space outward contact normal `[x, y]`.
    pub normal: [f32; 2],
    /// Query shape centroid `[x, y]` at contact time.
    pub centroid: [f32; 2],
    /// Distance from ray/sweep origin to contact point.
    pub distance: f32,
    /// Normalized sweep fraction `[0.0, 1.0]`.
    pub fraction: f32,
}

/// Internal parameter bundle passed to `p2d_circle_cast_raw` and `p2d_box_cast_raw` keeping FFI adapters concise.
pub(crate) struct SweepCast2DRawParams {
    pub origin: [f32; 2],
    pub half_extents: [f32; 2],
    pub radius: f32,
    pub angle_rad: f32,
    pub direction: [f32; 2],
    pub max_dist: f32,
    pub layer_mask: u32,
    pub exclude_entity: u64,
    pub exclude_sensors: i32,
}

/// Light color (`rgb`) and scalar intensity queried via `get_light_params`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LightParams {
    /// Linear RGB light tint `[r, g, b]`.
    pub color: [f32; 3],
    /// Luminous intensity multiplier.
    pub intensity: f32,
}

#[repr(C, align(8))]
pub(crate) struct AtomicFrameSlab([AtomicU32; 12]);

impl AtomicFrameSlab {
    const fn new() -> Self {
        Self([const { AtomicU32::new(0) }; 12])
    }

    pub(crate) fn ptr_i32(&self) -> i32 {
        self.0.as_ptr() as usize as i32
    }

    pub(crate) fn load(&self) -> FrameContext {
        let lo = self.0[4].load(Ordering::Relaxed) as u64;
        let hi = self.0[5].load(Ordering::Relaxed) as u64;
        FrameContext {
            dt: f32::from_bits(self.0[0].load(Ordering::Relaxed)),
            fixed_dt: f32::from_bits(self.0[1].load(Ordering::Relaxed)),
            elapsed_time: f32::from_bits(self.0[2].load(Ordering::Relaxed)),
            _pad0: self.0[3].load(Ordering::Relaxed),
            frame_count: lo | (hi << 32),
            move_xy: [
                f32::from_bits(self.0[6].load(Ordering::Relaxed)),
                f32::from_bits(self.0[7].load(Ordering::Relaxed)),
            ],
            look_xy: [
                f32::from_bits(self.0[8].load(Ordering::Relaxed)),
                f32::from_bits(self.0[9].load(Ordering::Relaxed)),
            ],
            mouse_delta_xy: [
                f32::from_bits(self.0[10].load(Ordering::Relaxed)),
                f32::from_bits(self.0[11].load(Ordering::Relaxed)),
            ],
        }
    }
}

pub(crate) static FRAME_SLAB: AtomicFrameSlab = AtomicFrameSlab::new();

#[repr(C, align(8))]
pub(crate) struct AtomicScratchBuffer([AtomicU32; SCRATCH_U32_WORDS]);

impl AtomicScratchBuffer {
    const fn new() -> Self {
        Self([const { AtomicU32::new(0) }; SCRATCH_U32_WORDS])
    }

    pub(crate) fn ptr_i32(&self) -> i32 {
        self.0.as_ptr() as usize as i32
    }
}

pub(crate) static HOST_SCRATCH: AtomicScratchBuffer = AtomicScratchBuffer::new();

#[derive(Clone, Copy)]
pub(crate) struct P2dOverlapTarget {
    pub(crate) layer_mask: u32,
    pub(crate) sensor_mode: i32,
    pub(crate) exclude_entity: u64,
    pub(crate) out_ptr: *mut u64,
    pub(crate) cap: i32,
}

#[cfg(target_arch = "wasm32")]
#[path = "ffi_wasm32.rs"]
mod wasm_imports;

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm_imports::*;

#[cfg(target_arch = "wasm32")]
#[path = "ffi_sprite_wasm32.rs"]
mod wasm_sprite_imports;

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm_sprite_imports::*;

#[cfg(target_arch = "wasm32")]
#[path = "ffi_animator_wasm32.rs"]
mod wasm_animator_imports;

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm_animator_imports::*;

#[cfg(target_arch = "wasm32")]
#[path = "ffi_ui_wasm32.rs"]
mod wasm_ui_imports;

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm_ui_imports::*;

#[cfg(target_arch = "wasm32")]
#[path = "ffi_scene_wasm32.rs"]
mod wasm_scene_imports;

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm_scene_imports::*;

#[cfg(not(target_arch = "wasm32"))]
#[path = "ffi_host_stub.rs"]
mod host_stub;

#[cfg(not(target_arch = "wasm32"))]
pub use host_stub::host_test_last_scheduled_timer;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use host_stub::*;

#[cfg(not(target_arch = "wasm32"))]
#[path = "ffi_sprite_host_stub.rs"]
mod host_sprite_stub;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use host_sprite_stub::*;

#[cfg(not(target_arch = "wasm32"))]
#[path = "ffi_animator_host_stub.rs"]
mod host_animator_stub;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use host_animator_stub::*;

#[cfg(not(target_arch = "wasm32"))]
#[path = "ffi_ui_host_stub.rs"]
mod host_ui_stub;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use host_ui_stub::*;

#[cfg(not(target_arch = "wasm32"))]
#[path = "ffi_scene_host_stub.rs"]
mod host_scene_stub;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use host_scene_stub::*;
