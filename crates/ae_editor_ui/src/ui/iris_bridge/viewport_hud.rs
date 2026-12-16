// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Iris UI Viewport HUD Subsystem
//!
//! Provides the root orchestration entry points for building 3D Viewport Toolbar,
//! Orientation Compass, Camera HUD, and Play Mode overlays in Iris UI.

pub mod camera_hud;
pub mod compass;
pub mod panel;
pub mod physics_2d_debug_hud;
pub mod play_hud;
pub mod popup;
pub mod toolbar;
pub mod types;

pub use panel::build_viewport_hud_scope;
pub(crate) use panel::sync_viewport_play_hud;
pub use physics_2d_debug_hud::TAG_PHYSICS_2D_DEBUG_TRIGGER;
pub use types::{
    TAG_CAMERA_HUD, TAG_COMPASS_CANVAS, TAG_GIZMO_PAN, TAG_GIZMO_ROTATE, TAG_GIZMO_SCALE,
    TAG_GIZMO_SELECT, TAG_GIZMO_SPACE_TOGGLE, TAG_GIZMO_TRANSLATE, TAG_PLAY_EXIT,
    TAG_PLAY_GUIDE_BADGE, TAG_PLAY_RESUME, TAG_SNAP_GRID_DROPDOWN, TAG_SNAP_GRID_TOGGLE,
    TAG_VIEWPORT_CAMERA_MODE, TAG_VIEWPORT_SHADING_MODE, ViewportHudState,
};
