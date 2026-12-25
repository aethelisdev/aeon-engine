// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-window OS surface manager allowing detached dialogs and tear-off dock panes to run as
//! independent OS windows sharing the host application's single `wgpu::Device` and `Queue`.
//!
//! Defaults to custom application-drawn frameless chrome (`decorations = false`) with built-in
//! 8-directional edge resizing and titlebar drag/double-click maximize; native OS chrome is opt-in.

pub mod dock_bridge;
pub mod manager;
pub mod surface;

pub use dock_bridge::{
    DOCK_FLOATING_WINDOW_ID_BASE, DetachedDockSync, dock_floating_window_id,
    parse_dock_floating_window_id,
};
pub use manager::{SecondaryWindowDispatch, SecondaryWindowGpuHandles, SecondaryWindowManager};
pub use surface::{SecondaryWindowAction, SecondaryWindowFrameCtx, SecondaryWindowSurface};
