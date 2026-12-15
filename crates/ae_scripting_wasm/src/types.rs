// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared C-ABI data structures, VM backend preference, sandbox execution quotas, and
//! structured trap diagnostics for `ae_scripting_wasm`.

use bytemuck::{Pod, Zeroable};

pub use ae_scripting::WasmVmPreference;

/// Lifecycle bitmask bit enabling `ae_on_update` dispatch.
pub const WASM_TICK_UPDATE: u8 = 1 << 0;
/// Lifecycle bitmask bit enabling `ae_on_fixed_update` dispatch.
pub const WASM_TICK_FIXED_UPDATE: u8 = 1 << 1;
/// Lifecycle bitmask bit enabling `ae_on_late_update` dispatch.
pub const WASM_TICK_LATE_UPDATE: u8 = 1 << 2;
/// Lifecycle bitmask enabling all variable/fixed/late per-frame WASM ticks by default.
pub const WASM_TICK_ALL: u8 = WASM_TICK_UPDATE | WASM_TICK_FIXED_UPDATE | WASM_TICK_LATE_UPDATE;

/// Configurable axis names populated into [`FrameContextSlab`] prior to guest execution.
///
/// Driven by `ActionMap` profile identifiers so projects with custom axis bindings can configure
/// zero-ABI slab inputs without hardcoded string checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSlabAxisConfig {
    /// Horizontal movement axis name queried from `InputManager::get_axis`.
    pub move_x_axis: &'static str,
    /// Forward/vertical movement axis name queried from `InputManager::get_axis`.
    pub move_y_axis: &'static str,
    /// Horizontal look axis name queried from `InputManager::get_axis`.
    pub look_x_axis: &'static str,
    /// Vertical look axis name queried from `InputManager::get_axis`.
    pub look_y_axis: &'static str,
}

impl Default for FrameSlabAxisConfig {
    fn default() -> Self {
        Self {
            move_x_axis: "MoveRight",
            move_y_axis: "MoveForward",
            look_x_axis: "LookRight",
            look_y_axis: "LookUp",
        }
    }
}

/// Per-instance resource and safety limits enforced across all WASM VM backends.
///
/// Prevents infinite loops, runaway allocations, oversized guest strings, and massive batch copies
/// from stalling or panicking the host engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasmSandboxLimits {
    /// Maximum virtual fuel units granted per single guest callback invocation.
    pub max_fuel_per_call: u64,
    /// Maximum linear memory size in bytes per script instance (`16 MiB` default).
    pub max_memory_bytes: usize,
    /// Maximum WebAssembly indirect call table elements per instance.
    pub max_table_elements: usize,
    /// Maximum WebAssembly call recursion depth before stack-overflow trap.
    pub max_stack_recursion: usize,
    /// Maximum entities transferred in a single `ae_batch_get_transforms` / `ae_batch_set_transforms`.
    pub max_batch_items: usize,
    /// Maximum byte length accepted for guest UTF-8 strings, signals, or custom call payloads.
    pub max_string_bytes: usize,
    /// ActionMap axis configuration written into [`FrameContextSlab`].
    pub slab_axes: FrameSlabAxisConfig,
}

impl Default for WasmSandboxLimits {
    fn default() -> Self {
        Self {
            max_fuel_per_call: 2_000_000,
            max_memory_bytes: 16 * 1024 * 1024,
            max_table_elements: 4_096,
            max_stack_recursion: 256,
            max_batch_items: 4_096,
            max_string_bytes: 64 * 1024,
            slab_axes: FrameSlabAxisConfig::default(),
        }
    }
}

/// Fixed `#[repr(C)]` read-only per-frame context written directly into guest linear memory
/// prior to guest callbacks so scripts read time and movement inputs with zero ABI crossings.
///
/// Binary layout (48 bytes total, 8-byte aligned):
/// - `0..4`: `dt: f32`
/// - `4..8`: `fixed_dt: f32`
/// - `8..12`: `elapsed_time: f32`
/// - `12..16`: `_pad0: u32`
/// - `16..24`: `frame_count: u64`
/// - `24..32`: `move_xy: [f32; 2]`
/// - `32..40`: `look_xy: [f32; 2]`
/// - `40..48`: `mouse_delta_xy: [f32; 2]`
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct FrameContextSlab {
    /// Current step delta time in seconds (`dt` or `fixed_dt`).
    pub dt: f32,
    /// Latest fixed physics step delta time in seconds.
    pub fixed_dt: f32,
    /// Total accumulated Play session elapsed time in seconds.
    pub elapsed_time: f32,
    /// Explicit alignment padding keeping `frame_count` 8-byte aligned.
    pub _pad0: u32,
    /// Monotonic variable-frame step counter.
    pub frame_count: u64,
    /// Movement axis vector `[right, forward]` clamped to `[-1.0, 1.0]`.
    pub move_xy: [f32; 2],
    /// Look axis vector `[yaw, pitch]`.
    pub look_xy: [f32; 2],
    /// Relative hardware mouse delta `(dx, dy)` in logical pixels for the current frame.
    pub mouse_delta_xy: [f32; 2],
}

/// Packed `#[repr(C)]` entity transform entry transferred across `ae_batch_get_transforms` and
/// `ae_batch_set_transforms` in a single host boundary call.
///
/// Binary layout (48 bytes total, 8-byte aligned, zero internal padding holes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct BatchTransformEntry {
    /// Target entity identifier (`Entity::to_bits().get()`).
    pub entity_bits: u64,
    /// Local translation `[x, y, z]`.
    pub position: [f32; 3],
    /// Local rotation quaternion `[x, y, z, w]`.
    pub rotation_quat: [f32; 4],
    /// Local non-uniform scale `[x, y, z]`.
    pub scale: [f32; 3],
}

/// Packed `#[repr(C)]` entity linear velocity entry transferred across
/// `ae_batch_get_velocities` and `ae_batch_set_velocities` in a single host boundary call.
///
/// Binary layout (24 bytes total, 8-byte aligned, zero internal padding holes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct BatchVelocityEntry {
    /// Target entity identifier (`Entity::to_bits().get()`).
    pub entity_bits: u64,
    /// Linear velocity vector `[vx, vy, vz]` in world meters per second.
    pub velocity: [f32; 3],
    /// Explicit alignment padding keeping struct stride 24 bytes (multiple of 8).
    pub _pad0: u32,
}

/// Packed `#[repr(C)]` physics raycast result written to guest memory by `ae_physics_raycast`.
///
/// Binary layout (40 bytes total, 8-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct WasmRaycastHit {
    /// Hit entity packed bits (`0` when no collider matched).
    pub entity_bits: u64,
    /// World-space contact point `[x, y, z]`.
    pub point: [f32; 3],
    /// World-space surface normal `[x, y, z]`.
    pub normal: [f32; 3],
    /// Distance from ray origin to hit point in world units.
    pub distance: f32,
    /// Explicit alignment padding to keep stride a multiple of 8 bytes.
    pub _pad0: f32,
}

/// Packed `#[repr(C)]` 2D physics spatial query hit written to guest memory by `ae_p2d_*` casts.
///
/// Binary layout (48 bytes total, 8-byte aligned, zero implicit padding).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct WasmRaycastHit2D {
    /// Hit collider entity packed bits (`0` when no collider matched).
    pub collider_entity_bits: u64,
    /// Owning rigid-body entity bits (`0` when body-less static collider).
    pub body_entity_bits: u64,
    /// World-space contact point `[x, y]`.
    pub point: [f32; 2],
    /// World-space outward surface normal `[x, y]`.
    pub normal: [f32; 2],
    /// Swept shape centroid `[x, y]` at contact time.
    pub centroid: [f32; 2],
    /// Distance from origin to contact.
    pub distance: f32,
    /// Normalized sweep fraction `[0.0, 1.0]`.
    pub fraction: f32,
}

/// Structured WASM trap report emitted when guest execution fails (`OutOfFuel`, memory OOB,
/// division by zero, unreachable, or explicit abort).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmTrapReport {
    /// Human-readable error summary ready for Console and `ScriptRuntimeStatus::Faulted`.
    pub summary: String,
    /// Entry exported callback name invoked when the trap occurred.
    pub entry_export: String,
    /// Optional module debug name extracted from the binary `"name"` custom section.
    pub module_name: Option<String>,
    /// Resolved function names available from the binary `"name"` custom section or runtime stack trace.
    pub trace_frames: Vec<String>,
}

impl WasmTrapReport {
    /// Builds a uniform formatted [`WasmTrapReport`] shared across Wasmi and Wasmtime backends.
    #[must_use]
    pub fn build(
        script_path: &str,
        entry_export: &str,
        trap_label: &str,
        module_name: Option<String>,
        trace_frames: Vec<String>,
    ) -> Self {
        let trace_joined = trace_frames.join(" <- ");
        let summary = format!(
            "WASM trap in '{script_path}' ({entry_export}): {trap_label} [trace: {trace_joined}]"
        );
        Self {
            summary,
            entry_export: entry_export.to_string(),
            module_name,
            trace_frames,
        }
    }
}
