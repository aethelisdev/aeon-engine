// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic 2D physics read cache, sorted write-through shadow overlay, spatial query
//! bridge trait, dynamic joint descriptor/token types, and FIFO extension command definitions
//! (`Rule 17.1` zero central accretion).

pub mod cache;
pub mod commands;
pub mod context;
pub mod shadow;
pub mod types;

#[cfg(test)]
mod tests;

pub use cache::{
    Physics2DReadCache, allocate_dynamic_joint_token, resolve_body_snapshot,
    resolve_collider_enabled, resolve_collider_offset, resolve_collider_size,
    resolve_collider_snapshot, resolve_gravity_scale, resolve_joint_alive,
};
pub use commands::Physics2DScriptCommand;
pub use shadow::{Physics2DBodyShadow, Physics2DColliderShadow, Physics2DWriteShadow};
pub use types::{
    DynamicJointKind2D, DynamicJointScriptSpec2D, MAX_DYNAMIC_JOINT_EPOCH, MAX_DYNAMIC_JOINT_LANE,
    MAX_DYNAMIC_JOINT_SEQ, Physics2DBodySnapshot, Physics2DColliderSnapshot, Physics2DOverlapHit,
    Physics2DQueryBackend, Physics2DQueryFilter, Physics2DRayHit, QUERY_ALL, QUERY_SENSORS_ONLY,
    QUERY_SOLIDS_ONLY, is_valid_sensor_mode, pack_dynamic_joint_token,
};
