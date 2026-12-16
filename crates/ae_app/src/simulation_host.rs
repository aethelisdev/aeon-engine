// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared simulation execution host for physics, audio, gameplay behaviors, HUD, streaming,
//! skeletal animations, plugins, and runtime save slots.
//!
//! Eliminates duplicated Play-mode update loops between standalone runtime players and the editor.

pub mod audio_bridge;
pub mod host;
pub mod platform;
pub mod play_step;
pub mod sprite;
#[cfg(test)]
mod tests;
pub mod types;

pub use audio_bridge::AudioScriptBridge;
pub use host::SimulationHost;
pub use platform::sync_world_transforms_and_physics;
pub use sprite::SpriteScriptBridge;
pub use types::{FixedStepTimings, PauseTransition, PlayFrameParams};
