// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Out-of-core sample widget kit showcasing game-specific HUD widgets composed exclusively over
//! public `ae_ui` primitives: Minimap radar projection, `UiWorldAnchor` Nameplates, and pooled
//! Floating Damage Numbers.

pub mod floating_damage;
pub mod gallery_scene;
pub mod minimap;
pub mod nameplate;

pub use floating_damage::{DamageNumberEntry, FloatingDamagePool};
pub use gallery_scene::{GALLERY_CANVAS_SIZE, build_gallery_draw_stream};
pub use minimap::{MinimapBlip, MinimapConfig, MinimapProjectedBlip, project_minimap_blips};
pub use nameplate::{NameplateInput, NameplatePlacement, build_nameplate_placement};
