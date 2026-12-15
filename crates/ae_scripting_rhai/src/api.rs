// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular Aeon engine API bindings exposed cleanly onto shared `rhai::Engine` instances.

mod animator;
mod gameplay;
mod helpers;
mod input_names;
mod transforms;
mod types_reg;

use rhai::Engine;

/// Registers all Aeon custom value types (`Vec3`, `EntityHandle`, `BatchTransform`, `ColorRgba`,
/// `EntityGuid`, `AssetPath`, `EnumValue`, `RaycastHit`), transform/hierarchy functions, physics,
/// input, audio, UI, timers, signals, animator controls, cross-script calls, and logging on `engine`.
pub fn register_aeon_api(engine: &mut Engine) {
    types_reg::register_types(engine);
    transforms::register_transforms(engine);
    gameplay::register_gameplay(engine);
    animator::register_animator(engine);
}
