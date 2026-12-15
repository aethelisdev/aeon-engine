// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic 2D physics read cache, write-through shadow overlay, spatial query
//! bridge trait, and FIFO extension command definitions (`Rule 17.1` zero central accretion).

pub mod context;
pub mod types;

#[cfg(test)]
mod tests;

pub use types::{
    Physics2DBodyShadow, Physics2DBodySnapshot, Physics2DOverlapHit, Physics2DQueryBackend,
    Physics2DQueryFilter, Physics2DRayHit, Physics2DReadCache, Physics2DScriptCommand,
    Physics2DWriteShadow, resolve_body_snapshot,
};
