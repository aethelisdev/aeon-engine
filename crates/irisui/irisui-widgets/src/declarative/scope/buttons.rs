// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Buttons & Interactive Clickable Controls
//!
//! Provides interactive push buttons, icon buttons, styled variants, and toggle pill
//! widgets returning immediate [`irisui_core::WidgetResponse`] interaction states.

pub mod action_bar;
pub mod icon;
pub mod pills;
pub mod push;
pub mod toolbar;

pub use action_bar::{ActionBarButton, DualActionBarResponse};
