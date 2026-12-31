// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Optional native-JIT WebAssembly backend (`backend-wasmtime`) powered by Cranelift with
//! bounded virtual-memory reservations preventing `vm.max_map_count` exhaustion.

mod animator_stage;
pub mod engine;
pub mod instance;
pub mod linker;
mod physics_2d_stage;
mod scene_stage;
pub mod trap_trace;
mod ui_stage;

#[cfg(test)]
mod tests;

pub use engine::{
    WASMTIME_MAX_WASM_STACK_BYTES, WASMTIME_MEMORY_GUARD_SIZE_BYTES,
    WASMTIME_MEMORY_RESERVATION_BYTES, WasmtimeBackend, WasmtimeVirtualMemoryTuning,
};
pub use trap_trace::{WasmtimeQueryYield, format_wasmtime_trap};
