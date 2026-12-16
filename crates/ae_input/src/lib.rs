// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Three-state keyboard/mouse input manager and serializable virtual action/axis mapping.

/// Logical action and analog axis binding table with JSON persistence.
pub mod action_map;
/// Priority-layered Input Context routing isolating gameplay vs UI menu/modal/text entry.
pub mod context;
/// Automatic active input-device detection and cursor auto-hide policy.
pub mod device;
/// Per-frame continuous and one-shot keyboard/mouse input state tracker.
pub mod manager;

pub use action_map::{ActionMap, AxisBinding};
pub use context::{InputContextLayer, InputContextPriority, InputContextRouter};
pub use device::{InputDeviceKind, InputDeviceTracker};
pub use manager::{InputManager, TouchContactSnapshot};
pub use winit::event::{ElementState, MouseButton, Touch, TouchPhase};
pub use winit::keyboard::KeyCode;

#[cfg(test)]
mod tests;
