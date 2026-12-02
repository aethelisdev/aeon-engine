// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sandboxed, thread-safe Rhai gameplay scripting backend implementing
//! [`ae_scripting::ScriptBackend`] and [`ae_scripting::ScriptInstance`].
//!
//! Zero `unsafe`, zero `RefCell`, isolated per-entity `Scope`, `Vec3`/`EntityHandle`/
//! `BatchTransform`/`EnumValue` custom types, full host queries, and bounded execution quotas.

pub mod api;
pub mod backend;
pub mod bridge;
pub mod instance;
pub mod properties;
pub mod types;

pub use backend::RhaiBackend;
pub use instance::RhaiInstance;
pub use types::{
    BatchTransform, EntityHandle, RhaiAssetPath, RhaiColorRgba, RhaiEntityGuid, RhaiEnumValue,
    RhaiRaycastHit, RhaiSandboxLimits, RhaiTimeSnapshot, RhaiVec3,
};