// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standard ECS component definitions shared across the engine and gameplay scripts.

pub mod animator;
pub mod camera;
pub mod gameplay;
pub mod line_renderer;
pub mod material;
pub mod physics;
pub mod physics_2d;
pub mod physics_2d_effectors;
pub mod physics_2d_kcc;
pub mod physics_2d_settings;
pub mod physics_2d_shapes;
pub mod reflection_probe;
pub mod rendering;
pub mod scene;
pub mod script;
pub mod transform;
pub mod ui;

// Re-export all component types to preserve a flat, unified public API surface
pub use animator::*;
pub use camera::*;
pub use gameplay::*;
pub use line_renderer::*;
pub use material::*;
pub use physics::*;
pub use physics_2d::*;
pub use physics_2d_effectors::*;
pub use physics_2d_kcc::*;
pub use physics_2d_settings::*;
pub use physics_2d_shapes::*;
pub use reflection_probe::*;
pub use rendering::*;
pub use scene::*;
pub use script::*;
pub use transform::*;
pub use ui::*;
