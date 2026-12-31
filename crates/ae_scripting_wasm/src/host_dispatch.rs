// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! VM-agnostic host state buffers, validated command queues, and synchronous read-query dispatch
//! shared cleanly across WebAssembly runtimes (`wasmi` and optional `wasmtime`).

pub mod animator;
pub mod buffers;
pub mod line;
pub mod physics_2d;
pub mod physics_2d_joint_abi;
pub mod physics_2d_queries;
pub mod queries;
pub mod scene;
pub mod slab;
pub mod sprite;
pub mod ui;
mod ui_queries;

pub use animator::HostAnimatorQuery;
pub use buffers::{HostStateBuffer, Vec3CommandKind};
pub use physics_2d::HostPhysics2DQuery;
pub use physics_2d_joint_abi::{
    WASM_JOINT_DESC_V1_BYTES, WASM_JOINT_FLAG_BREAK_FORCE, WASM_JOINT_FLAG_BREAK_TORQUE,
    WASM_JOINT_FLAG_DISTANCE_BOUNDS, WASM_JOINT_FLAG_LIMITS, WASM_JOINT_FLAG_LOCAL_ANCHOR_B,
    WASM_JOINT_FLAG_MOTOR, WASM_JOINT_FLAG_SPRING, WASM_JOINT_FLAG_TARGET_POINT,
};
pub use queries::{HostQueryResult, HostWorldQuery, resolve_world_query};
pub use scene::HostSceneQuery;
pub use slab::populate_frame_slab;
pub use sprite::HostSpriteQuery;
pub use ui::{GuestSpan, HostUiQuery};
