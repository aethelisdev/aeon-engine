// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Top Application Menu Bar & Floating Dropdown Subsystem
//!
//! Pure module root re-exporting the declarative top menubar descriptor builder,
//! state snapshot contract, semantic window control tags, and the About modal helper.

mod bar;
mod sections;
#[cfg(test)]
mod tests;

pub use bar::{
    ABOUT_MODAL_TAG, DROPDOWN_WIDTH, MENUBAR_HEIGHT, TopMenuBarState, VIEW_PANEL_IDS,
    WINDOW_CONTROL_TAG_CLOSE, WINDOW_CONTROL_TAG_MAXIMIZE, WINDOW_CONTROL_TAG_MINIMIZE,
    about_engine_descriptor, build_top_menu_bar, build_workbench_menubar_descriptor,
    render_about_modal_if_active,
};
