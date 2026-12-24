// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Gameplay HUD layout resolver, pause menu canvas/state, and deterministic Play HUD digest.

pub mod layout;
pub(crate) mod pause_canvas;
pub mod pause_menu;
pub mod play_digest;

pub use layout::{PauseMenuUiTag, UiDrawCommand, UiLayoutResolver};
pub use pause_menu::InGamePauseState;
pub use play_digest::{compute_play_hud_digest, hud_text_tag};
