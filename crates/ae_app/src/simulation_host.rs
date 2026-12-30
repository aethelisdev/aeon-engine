// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared simulation execution host for physics, audio, gameplay behaviors, HUD, streaming,
//! skeletal animations, plugins, and runtime save slots.
//!
//! Eliminates duplicated Play-mode update loops between standalone runtime players and the editor.

pub mod audio_bridge;
pub mod host;
pub mod line;
pub mod platform;
pub mod play_step;
pub mod sprite;
#[cfg(test)]
mod tests;
pub mod types;
#[cfg(feature = "ui")]
pub mod ui;

pub use audio_bridge::AudioScriptBridge;
pub use host::SimulationHost;
pub use line::{LineScriptBridge, PendingLineBake};
pub use platform::sync_world_transforms_and_physics;
pub use sprite::SpriteScriptBridge;
pub use types::{FixedStepTimings, PauseTransition, PlayFrameParams};
#[cfg(feature = "ui")]
pub use ui::UiRuntimeState;
#[cfg(all(feature = "scripting", feature = "ui"))]
pub use ui::{UiScriptBridge, dispatch_ui_pointer_action};
