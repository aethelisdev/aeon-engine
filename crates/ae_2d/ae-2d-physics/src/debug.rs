// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Authoritative `curr_isometry` 2D physics wireframe, contact, joint, and query ray inspection.

pub mod extract;
pub mod types;

pub use extract::extract_debug_snapshot_2d;
pub use types::{
    MAX_DEBUG_RAYS_2D, Physics2DBodySleepState, Physics2DDebugBodyMetrics, Physics2DDebugCollider,
    Physics2DDebugContact, Physics2DDebugJoint, Physics2DDebugOptions, Physics2DDebugRay,
    Physics2DDebugShape, Physics2DDebugSnapshot, Physics2DDebugStats,
};
