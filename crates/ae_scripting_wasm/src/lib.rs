// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sandboxed WebAssembly scripting runtime for `#![no_std]` Rust guest scripts.
//!
//! Provides the canonical C ABI contract, zero-copy per-frame `FrameContextSlab`, batched
//! transform exchange, `"name"` custom section parsing, VM-agnostic host dispatch, and
//! feature-isolated interpreter (`backend-wasmi`) execution.

#[cfg(any(feature = "backend-wasmi", feature = "backend-wasmtime"))]
pub(crate) mod abi_binder;
pub mod abi_contract;
pub mod host_dispatch;
#[cfg(feature = "live-compiler")]
pub mod live_compiler;
pub mod toolchain;
pub mod types;
pub mod wasm_sections;
#[cfg(feature = "backend-wasmi")]
pub mod wasm_widget;
#[cfg(feature = "backend-wasmi")]
pub mod wasmi_backend;
#[cfg(feature = "backend-wasmtime")]
pub mod wasmtime_backend;
pub mod workspace_gen;

#[cfg(test)]
mod animator_tests;
#[cfg(test)]
mod line_tests;
#[cfg(test)]
mod physics_2d_tests;
#[cfg(test)]
mod scene_tests;
#[cfg(test)]
mod sprite_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_parity_edge_tests;
#[cfg(test)]
mod ui_tests;
#[cfg(all(test, feature = "backend-wasmi"))]
mod wasm_widget_tests;

pub use abi_contract::{
    AEON_IMPORT_MODULE, EXPORT_APPLY_PROPERTY, EXPORT_DESCRIBE_PROPERTIES,
    EXPORT_DESERIALIZE_FIELDS, EXPORT_FRAME_CONTEXT_PTR, EXPORT_HOST_SCRATCH_PTR, EXPORT_MEMORY,
    EXPORT_ON_ACTIVE_SCENE_CHANGED, EXPORT_ON_AWAKE, EXPORT_ON_COLLISION_ENTER,
    EXPORT_ON_COLLISION_EXIT, EXPORT_ON_COLLISION_STAY, EXPORT_ON_CUSTOM_CALL, EXPORT_ON_DESTROY,
    EXPORT_ON_FIXED_UPDATE, EXPORT_ON_JOINT_BROKEN_2D, EXPORT_ON_LATE_UPDATE,
    EXPORT_ON_SCENE_LOAD_FAILED, EXPORT_ON_SCENE_LOADED, EXPORT_ON_SCENE_UNLOADED,
    EXPORT_ON_SCENE_UNLOADING, EXPORT_ON_SIGNAL, EXPORT_ON_START, EXPORT_ON_TIMER,
    EXPORT_ON_TRIGGER_ENTER, EXPORT_ON_TRIGGER_EXIT, EXPORT_ON_TRIGGER_STAY, EXPORT_ON_UPDATE,
    EXPORT_ON_VALIDATE, EXPORT_READ_PROPERTY, EXPORT_SERIALIZE_FIELDS, decode_property_descriptors,
    decode_state_snapshot, encode_state_snapshot, keycode_from_abi, mouse_button_from_abi,
};
pub use host_dispatch::{
    HostQueryResult, HostStateBuffer, HostWorldQuery, Vec3CommandKind, WASM_JOINT_DESC_V1_BYTES,
    WASM_JOINT_FLAG_BREAK_FORCE, WASM_JOINT_FLAG_BREAK_TORQUE, WASM_JOINT_FLAG_DISTANCE_BOUNDS,
    WASM_JOINT_FLAG_LIMITS, WASM_JOINT_FLAG_LOCAL_ANCHOR_B, WASM_JOINT_FLAG_MOTOR,
    WASM_JOINT_FLAG_SPRING, WASM_JOINT_FLAG_TARGET_POINT, populate_frame_slab, resolve_world_query,
};
#[cfg(feature = "live-compiler")]
pub use live_compiler::{
    CompileBatchResult, CompileDiagnosticSeverity, CompiledWasmArtifact, CompilerExecutor,
    CompilerOutputSnapshot, LiveCompileEvent, LiveCompilerConfig, LiveScriptCompiler,
    ScriptCompileDiagnostic,
};
pub use toolchain::{
    CommandOutputSnapshot, CompiledScriptLanguage, OsProcessProbe, ProcessProbe,
    RUST_WASM_TARGET_TRIPLE, ToolchainReport, ToolchainStatus, ensure_rust_wasm_target,
    ensure_rust_wasm_target_with, parse_rustup_installed_targets, probe_rust_sysroot_src,
    probe_rust_sysroot_src_with, probe_toolchain, probe_toolchain_with,
};
pub use types::{
    BatchTransformEntry, FrameContextSlab, FrameSlabAxisConfig, WasmRaycastHit, WasmSandboxLimits,
    WasmTrapReport, WasmVmPreference,
};
pub use wasm_sections::WasmDebugNames;
#[cfg(feature = "backend-wasmi")]
pub use wasm_widget::{
    EXPORT_UI_WIDGET_ON_EVENT, EXPORT_UI_WIDGET_RENDER_PATCH, EXPORT_UI_WIDGET_RESTORE_STATE,
    EXPORT_UI_WIDGET_SAVE_STATE, WasmWidgetError, WasmWidgetHost,
};
#[cfg(feature = "backend-wasmi")]
pub use wasmi_backend::WasmiBackend;
#[cfg(feature = "backend-wasmtime")]
pub use wasmtime_backend::{WasmtimeBackend, WasmtimeVirtualMemoryTuning};
pub use workspace_gen::{
    GeneratedScriptFiles, ScriptWorkspacePaths, WorkspaceGenError, create_script_from_template,
    generate_workspace_manifests, normalize_rel_posix_path, regenerate_ide_configs,
    validate_script_ident,
};
