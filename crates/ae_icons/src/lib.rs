// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared icon atlas single source of truth (`ae_icons`) for Aeon Engine.
//!
//! Centralizes embedded PNG bytes, array layer indices, and `[u_min, v_min, u_max, layer]`
//! UV coordinates so the editor UI, project launcher, and 3D viewport billboards share one
//! authoritative manifest with zero external dependencies.

pub mod atlas;

pub use atlas::*;
