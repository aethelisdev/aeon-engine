// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Graphics Preferences Tab Subsystem
//!
//! Orchestrates the rendering of Shadows, Performance, Anti-Aliasing, Post-Processing,
//! Environment & Sky, and Procedural Clouds preference cards.

pub mod environment;
pub mod panel;
pub mod pbr_pipeline;
pub mod performance;
pub mod post_processing;
pub mod shadows;
pub mod types;
pub mod viewport_2d;

pub use panel::{build_graphics_tab, build_graphics_tab_for_mode};
pub use pbr_pipeline::{build_pbr_pipeline_card, build_screen_space_lighting_card};
pub use types::*;
