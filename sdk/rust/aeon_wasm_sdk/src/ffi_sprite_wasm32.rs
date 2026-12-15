// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native `wasm32` `"aeon"` C-ABI imports and 32-bit pointer adapters for `SpriteRenderer`.

#[link(wasm_import_module = "aeon")]
unsafe extern "C" {
    pub(crate) safe fn ae_sprite_set_enabled(entity_bits: u64, enabled: i32);
    pub(crate) safe fn ae_sprite_set_size(entity_bits: u64, w: f32, h: f32);
    pub(crate) safe fn ae_sprite_set_draw_mode(
        entity_bits: u64,
        mode: i32,
        left: f32,
        bottom: f32,
        right: f32,
        top: f32,
    );
    pub(crate) safe fn ae_sprite_set_tint(entity_bits: u64, r: f32, g: f32, b: f32, a: f32);
    pub(crate) safe fn ae_sprite_set_flip_x(entity_bits: u64, flip_x: i32);
    pub(crate) safe fn ae_sprite_set_flip_y(entity_bits: u64, flip_y: i32);
    pub(crate) safe fn ae_sprite_set_flip(entity_bits: u64, flip_x: i32, flip_y: i32);
    pub(crate) safe fn ae_sprite_set_sorting_layer(entity_bits: u64, layer: i32);
    pub(crate) safe fn ae_sprite_set_order_in_layer(entity_bits: u64, order: i32);
    pub(crate) safe fn ae_sprite_set_sorting(entity_bits: u64, layer: i32, order: i32);
    pub(crate) safe fn ae_sprite_set_uv_rect(entity_bits: u64, u0: f32, v0: f32, u1: f32, v1: f32);

    pub(crate) safe fn ae_sprite_get_enabled(entity_bits: u64) -> i32;
    pub(crate) safe fn ae_sprite_get_texture_id(entity_bits: u64) -> i64;
    pub(crate) safe fn ae_sprite_get_draw_mode(entity_bits: u64) -> i32;
    pub(crate) safe fn ae_sprite_get_flip_x(entity_bits: u64) -> i32;
    pub(crate) safe fn ae_sprite_get_flip_y(entity_bits: u64) -> i32;

    unsafe fn ae_sprite_get_size(entity_bits: u64, out_ptr: i32) -> i32;
    unsafe fn ae_sprite_get_sliced_borders(entity_bits: u64, out_ptr: i32) -> i32;
    unsafe fn ae_sprite_get_tint(entity_bits: u64, out_ptr: i32) -> i32;
    unsafe fn ae_sprite_get_sorting_layer(entity_bits: u64, out_ptr: i32) -> i32;
    unsafe fn ae_sprite_get_order_in_layer(entity_bits: u64, out_ptr: i32) -> i32;
    unsafe fn ae_sprite_get_uv_rect(entity_bits: u64, out_ptr: i32) -> i32;
    unsafe fn ae_sprite_set_texture(entity_bits: u64, ptr: i32, len: i32) -> i32;
}

pub(crate) fn sprite_get_size_raw(entity_bits: u64, out: &mut [f32; 2]) -> i32 {
    unsafe { ae_sprite_get_size(entity_bits, out.as_mut_ptr() as usize as i32) }
}

pub(crate) fn sprite_get_sliced_borders_raw(entity_bits: u64, out: &mut [f32; 4]) -> i32 {
    unsafe { ae_sprite_get_sliced_borders(entity_bits, out.as_mut_ptr() as usize as i32) }
}

pub(crate) fn sprite_get_tint_raw(entity_bits: u64, out: &mut [f32; 4]) -> i32 {
    unsafe { ae_sprite_get_tint(entity_bits, out.as_mut_ptr() as usize as i32) }
}

pub(crate) fn sprite_get_sorting_layer_raw(entity_bits: u64, out: &mut i32) -> i32 {
    unsafe { ae_sprite_get_sorting_layer(entity_bits, (&raw mut *out) as usize as i32) }
}

pub(crate) fn sprite_get_order_in_layer_raw(entity_bits: u64, out: &mut i32) -> i32 {
    unsafe { ae_sprite_get_order_in_layer(entity_bits, (&raw mut *out) as usize as i32) }
}

pub(crate) fn sprite_get_uv_rect_raw(entity_bits: u64, out: &mut [f32; 4]) -> i32 {
    unsafe { ae_sprite_get_uv_rect(entity_bits, out.as_mut_ptr() as usize as i32) }
}

pub(crate) fn sprite_set_texture_raw(entity_bits: u64, path: &str) -> i32 {
    let Ok(len) = i32::try_from(path.len()) else {
        return -2;
    };
    unsafe { ae_sprite_set_texture(entity_bits, path.as_ptr() as usize as i32, len) }
}
