// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native `wasm32` `"aeon"` C-ABI imports for `LineRenderer` controls and contiguous slices.

#[link(wasm_import_module = "aeon")]
unsafe extern "C" {
    pub(crate) safe fn ae_line_set_enabled(entity_bits: u64, enabled: i32);
    pub(crate) safe fn ae_line_set_point(entity_bits: u64, index: i32, x: f32, y: f32, z: f32);
    pub(crate) safe fn ae_line_set_width_multiplier(entity_bits: u64, width: f32);
    pub(crate) safe fn ae_line_set_uv_scroll(entity_bits: u64, u: f32, v: f32);
    pub(crate) safe fn ae_line_set_emissive_intensity(entity_bits: u64, intensity: f32);
    pub(crate) safe fn ae_line_set_closed_loop(entity_bits: u64, closed: i32);
    pub(crate) safe fn ae_line_set_sorting(entity_bits: u64, layer: i32, order: i32);
    pub(crate) safe fn ae_line_bake_to_model(entity_bits: u64, target_entity_bits: u64);
    pub(crate) safe fn ae_line_bake_to_collider_2d(entity_bits: u64, tolerance: f32);

    unsafe fn ae_line_set_points(entity_bits: u64, ptr: i32, len: i32) -> i32;
    unsafe fn ae_line_set_points_2d(entity_bits: u64, ptr: i32, len: i32, z: f32) -> i32;
}

pub(crate) fn line_set_points_raw(entity_bits: u64, points: &[[f32; 3]]) -> i32 {
    let Ok(len) = i32::try_from(points.len()) else {
        return 0;
    };
    unsafe { ae_line_set_points(entity_bits, points.as_ptr() as usize as i32, len) }
}

pub(crate) fn line_set_points_2d_raw(entity_bits: u64, points: &[[f32; 2]], z: f32) -> i32 {
    let Ok(len) = i32::try_from(points.len()) else {
        return 0;
    };
    unsafe { ae_line_set_points_2d(entity_bits, points.as_ptr() as usize as i32, len, z) }
}
