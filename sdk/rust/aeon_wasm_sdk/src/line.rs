// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Guest-facing `LineRenderer` ribbon controls, contiguous point slice setters, and deferred
//! fire-and-forget bake commands for `#![no_std]` WebAssembly scripts.

use crate::world::Entity;

#[cfg(target_arch = "wasm32")]
#[path = "ffi_line_wasm32.rs"]
mod sys;

#[cfg(not(target_arch = "wasm32"))]
#[path = "ffi_line_host_stub.rs"]
mod sys;

/// Toggles `LineRenderer::enabled` visibility.
#[inline]
pub fn line_set_enabled(entity: Entity, enabled: bool) {
    sys::ae_line_set_enabled(entity.0, i32::from(enabled));
}

/// Replaces all 3D control points in one contiguous linear-memory copy.
#[inline]
pub fn line_set_points(entity: Entity, points: &[[f32; 3]]) -> bool {
    sys::line_set_points_raw(entity.0, points) != 0
}

/// Replaces all control points from contiguous 2D `[x, y]` coordinates expanded onto plane `z`.
#[inline]
pub fn line_set_points_2d(entity: Entity, points: &[[f32; 2]], z: f32) -> bool {
    sys::line_set_points_2d_raw(entity.0, points, z) != 0
}

/// Updates one existing control point by index.
#[inline]
pub fn line_set_point(entity: Entity, index: i32, point: [f32; 3]) {
    sys::ae_line_set_point(entity.0, index, point[0], point[1], point[2]);
}

/// Updates `LineRenderer::width_multiplier` (`>= 0.0`).
#[inline]
pub fn line_set_width_multiplier(entity: Entity, width: f32) {
    sys::ae_line_set_width_multiplier(entity.0, width);
}

/// Updates GPU `LineRenderer::uv_scroll` velocity.
#[inline]
pub fn line_set_uv_scroll(entity: Entity, u: f32, v: f32) {
    sys::ae_line_set_uv_scroll(entity.0, u, v);
}

/// Updates `LineRenderer::emissive_intensity` (`>= 0.0`).
#[inline]
pub fn line_set_emissive_intensity(entity: Entity, intensity: f32) {
    sys::ae_line_set_emissive_intensity(entity.0, intensity);
}

/// Updates `LineRenderer::closed_loop`.
#[inline]
pub fn line_set_closed_loop(entity: Entity, closed: bool) {
    sys::ae_line_set_closed_loop(entity.0, i32::from(closed));
}

/// Updates 2D `sorting_layer` and `order_in_layer`.
#[inline]
pub fn line_set_sorting(entity: Entity, sorting_layer: i32, order_in_layer: i32) {
    sys::ae_line_set_sorting(entity.0, sorting_layer, order_in_layer);
}

/// Schedules a fire-and-forget end-of-frame bake into `target`'s `ModelId` component.
#[inline]
pub fn line_bake_to_model(source: Entity, target: Entity) {
    sys::ae_line_bake_to_model(source.0, target.0);
}

/// Schedules a fire-and-forget end-of-frame bake into `entity`'s `Collider2D` (`Polyline`).
#[inline]
pub fn line_bake_to_collider_2d(entity: Entity, tolerance: f32) {
    sys::ae_line_bake_to_collider_2d(entity.0, tolerance);
}
