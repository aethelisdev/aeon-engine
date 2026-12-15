// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! VM-agnostic host state buffers, validated command queues, and synchronous read-query dispatch
//! shared cleanly across WebAssembly runtimes (`wasmi` and optional `wasmtime`).

pub mod animator;
pub mod buffers;
pub mod physics_2d;
pub mod queries;

pub use buffers::{HostStateBuffer, Vec3CommandKind, populate_frame_slab};
pub use physics_2d::HostPhysics2DQuery;
pub use queries::{HostQueryResult, HostWorldQuery, resolve_world_query};
