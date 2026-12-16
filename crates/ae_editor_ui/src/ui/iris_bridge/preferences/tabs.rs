// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Preferences Tab Renderers
//!
//! Submodules providing modular content builders for all Preferences sections.

pub mod addons;
pub mod editor;
pub mod experimental;
pub mod general;
pub mod graphics;
pub mod input;
pub mod keymap;
pub mod modules_tab;
pub mod navigation;
pub mod physics_2d;
pub mod scripting;
pub mod system;

pub use addons::build_addons_tab;
pub use editor::build_editor_tab;
pub use experimental::build_experimental_tab;
pub use general::build_general_tab;
pub use graphics::{build_graphics_tab, build_graphics_tab_for_mode};
pub use input::build_input_tab;
pub use keymap::{build_keymap_tab, build_keymap_tab_for_mode};
pub use modules_tab::{build_modules_tab, build_modules_tab_for_mode};
pub use navigation::build_navigation_tab;
pub use physics_2d::build_physics_2d_tab;
pub use scripting::build_scripting_tab;
pub use system::build_system_tab;

/// Shared aligned column layout for dropdown selectors across all Preferences tabs.
pub(crate) const PREF_COMBO_LAYOUT: irisui::prelude::ComboRowLayout =
    irisui::prelude::ComboRowLayout::new(170.0, 180.0);
