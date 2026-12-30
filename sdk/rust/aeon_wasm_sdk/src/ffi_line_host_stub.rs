// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native non-`wasm32` host stubs for `LineRenderer` FFI calls during unit testing.

pub(crate) fn ae_line_set_enabled(_entity_bits: u64, _enabled: i32) {}
pub(crate) fn ae_line_set_point(_entity_bits: u64, _index: i32, _x: f32, _y: f32, _z: f32) {}
pub(crate) fn ae_line_set_width_multiplier(_entity_bits: u64, _width: f32) {}
pub(crate) fn ae_line_set_uv_scroll(_entity_bits: u64, _u: f32, _v: f32) {}
pub(crate) fn ae_line_set_emissive_intensity(_entity_bits: u64, _intensity: f32) {}
pub(crate) fn ae_line_set_closed_loop(_entity_bits: u64, _closed: i32) {}
pub(crate) fn ae_line_set_sorting(_entity_bits: u64, _layer: i32, _order: i32) {}
pub(crate) fn ae_line_bake_to_model(_entity_bits: u64, _target_entity_bits: u64) {}
pub(crate) fn ae_line_bake_to_collider_2d(_entity_bits: u64, _tolerance: f32) {}
pub(crate) fn line_set_points_raw(_entity_bits: u64, _points: &[[f32; 3]]) -> i32 {
    0
}
pub(crate) fn line_set_points_2d_raw(_entity_bits: u64, _points: &[[f32; 2]], _z: f32) -> i32 {
    0
}
