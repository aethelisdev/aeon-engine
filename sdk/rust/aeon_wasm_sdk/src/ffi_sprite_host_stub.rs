// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native non-`wasm32` host stubs for `SpriteRenderer` FFI calls during unit testing.

pub(crate) fn ae_sprite_set_enabled(_entity_bits: u64, _enabled: i32) {}
pub(crate) fn ae_sprite_set_size(_entity_bits: u64, _w: f32, _h: f32) {}
pub(crate) fn ae_sprite_set_draw_mode(
    _entity_bits: u64,
    _mode: i32,
    _left: f32,
    _bottom: f32,
    _right: f32,
    _top: f32,
) {
}
pub(crate) fn ae_sprite_set_tint(_entity_bits: u64, _r: f32, _g: f32, _b: f32, _a: f32) {}
pub(crate) fn ae_sprite_set_flip_x(_entity_bits: u64, _flip_x: i32) {}
pub(crate) fn ae_sprite_set_flip_y(_entity_bits: u64, _flip_y: i32) {}
pub(crate) fn ae_sprite_set_flip(_entity_bits: u64, _flip_x: i32, _flip_y: i32) {}
pub(crate) fn ae_sprite_set_sorting_layer(_entity_bits: u64, _layer: i32) {}
pub(crate) fn ae_sprite_set_order_in_layer(_entity_bits: u64, _order: i32) {}
pub(crate) fn ae_sprite_set_sorting(_entity_bits: u64, _layer: i32, _order: i32) {}
pub(crate) fn ae_sprite_set_uv_rect(_entity_bits: u64, _u0: f32, _v0: f32, _u1: f32, _v1: f32) {}

pub(crate) fn ae_sprite_get_enabled(_entity_bits: u64) -> i32 {
    -1
}
pub(crate) fn ae_sprite_get_texture_id(_entity_bits: u64) -> i64 {
    0
}
pub(crate) fn ae_sprite_get_draw_mode(_entity_bits: u64) -> i32 {
    -1
}
pub(crate) fn ae_sprite_get_flip_x(_entity_bits: u64) -> i32 {
    -1
}
pub(crate) fn ae_sprite_get_flip_y(_entity_bits: u64) -> i32 {
    -1
}

pub(crate) fn sprite_get_size_raw(_entity_bits: u64, _out: &mut [f32; 2]) -> i32 {
    0
}
pub(crate) fn sprite_get_sliced_borders_raw(_entity_bits: u64, _out: &mut [f32; 4]) -> i32 {
    0
}
pub(crate) fn sprite_get_tint_raw(_entity_bits: u64, _out: &mut [f32; 4]) -> i32 {
    0
}
pub(crate) fn sprite_get_sorting_layer_raw(_entity_bits: u64, _out: &mut i32) -> i32 {
    0
}
pub(crate) fn sprite_get_order_in_layer_raw(_entity_bits: u64, _out: &mut i32) -> i32 {
    0
}
pub(crate) fn sprite_get_uv_rect_raw(_entity_bits: u64, _out: &mut [f32; 4]) -> i32 {
    0
}
pub(crate) fn sprite_set_texture_raw(_entity_bits: u64, _path: &str) -> i32 {
    0
}
