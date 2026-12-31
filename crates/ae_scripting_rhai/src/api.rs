// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular Aeon engine API bindings exposed cleanly onto shared `rhai::Engine` instances.

mod animator;
mod feel;
mod gameplay;
mod helpers;
mod input_names;
pub(crate) mod line;
mod physics_2d;
mod physics_2d_ext;
pub(crate) mod scene;
mod sprite;
mod transforms;
mod types_reg;
mod ui;

use rhai::Engine;

/// Registers all Aeon custom value types (`Vec2`, `Vec3`, `EntityHandle`, `BatchTransform`, `ColorRgba`,
/// `EntityGuid`, `AssetPath`, `EnumValue`, `RaycastHit`, `RaycastHit2D`), transform/hierarchy functions, physics,
/// 2D physics, 2D sprite controls, input, audio, UI, timers, signals, animator controls, cross-script calls, and logging on `engine`.
pub fn register_aeon_api(engine: &mut Engine) {
    types_reg::register_types(engine);
    transforms::register_transforms(engine);
    gameplay::register_gameplay(engine);
    feel::register_feel(engine);
    animator::register_animator(engine);
    physics_2d::register_physics_2d(engine);
    physics_2d_ext::register_physics_2d_ext(engine);
    sprite::register_sprite(engine);
    line::register_line(engine);
    scene::register_scene(engine);
    ui::register_ui(engine);
}
