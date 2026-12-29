// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared icon catalog single source of truth (`ae_icons`) for Aeon Engine.
//!
//! Centralizes standalone normalized SVG sources ([`icon_id::IconId`]) alongside legacy
//! embedded PNG atlas metadata ([`atlas`]) so editor UI, project launcher, and viewport
//! billboards share one authoritative zero-dependency manifest.

pub mod atlas;
pub mod icon_id;
#[cfg(feature = "svg-raster")]
pub mod raster;

pub use atlas::*;
pub use icon_id::IconId;
