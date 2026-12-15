// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Spatial queries (`raycast`, `linecast`, `shape_cast`, `cast_body_colliders`, `overlap`,
//! `closest_point`, `distance`, `is_touching`, `get_contacts`) reading Rapier `curr_isometry`
//! with Spike-3 `auto_sync_transforms` support and zero-allocation `*_into` variants.

pub mod contacts;
pub mod spatial;
pub mod types;

pub use types::{
    ContactFilter2D, ContactInfo2D, DistanceResult2D, Hit2D, OverlapHit2D, QuerySensorMode2D,
    ShapeSweep2D,
};
