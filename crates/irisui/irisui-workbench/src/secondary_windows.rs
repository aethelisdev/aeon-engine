// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-window OS surface manager allowing detached dialogs and tear-off dock panes to run as
//! independent native OS windows sharing the host application's single `wgpu::Device` and `Queue`.

pub mod manager;
pub mod surface;

pub use manager::{SecondaryWindowDispatch, SecondaryWindowGpuHandles, SecondaryWindowManager};
pub use surface::SecondaryWindowSurface;
