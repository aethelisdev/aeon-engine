// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standard ECS component definitions shared across the engine and gameplay scripts.

pub mod animator;
pub mod camera;
pub mod gameplay;
pub mod material;
pub mod physics;
pub mod reflection_probe;
pub mod rendering;
pub mod script;
pub mod transform;
pub mod ui;

// Re-export all component types to preserve a flat, unified public API surface
pub use animator::*;
pub use camera::*;
pub use gameplay::*;
pub use material::*;
pub use physics::*;
pub use reflection_probe::*;
pub use rendering::*;
pub use script::*;
pub use transform::*;
pub use ui::*;
