// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native `wasm32` `"aeon"` C-ABI imports and 32-bit pointer adapters for Animator playback,
//! layer telemetry, and duration queries.

#[link(wasm_import_module = "aeon")]
unsafe extern "C" {
    pub(crate) safe fn ae_anim_set_speed(entity_bits: u64, speed: f32);

    pub(crate) safe fn ae_anim_clip_duration_by_hash(
        entity_bits: u64,
        layer_id: u32,
        state_hash: u64,
    ) -> f32;
    pub(crate) safe fn ae_anim_state_effective_duration_by_hash(
        entity_bits: u64,
        layer_id: u32,
        state_hash: u64,
    ) -> f32;

    pub(crate) safe fn ae_anim_state_hash(entity_bits: u64, layer_id: u32) -> u64;
    pub(crate) safe fn ae_anim_next_state_hash(entity_bits: u64, layer_id: u32) -> u64;
    pub(crate) safe fn ae_anim_loop_count(entity_bits: u64, layer_id: u32) -> u32;
    pub(crate) safe fn ae_anim_total_normalized_time(entity_bits: u64, layer_id: u32) -> f64;
    pub(crate) safe fn ae_anim_normalized_time(entity_bits: u64, layer_id: u32) -> f32;
    pub(crate) safe fn ae_anim_transition_progress(entity_bits: u64, layer_id: u32) -> f32;
    pub(crate) safe fn ae_anim_is_transitioning(entity_bits: u64, layer_id: u32) -> i32;
    pub(crate) safe fn ae_anim_is_paused(entity_bits: u64, layer_id: u32) -> i32;
    pub(crate) safe fn ae_anim_is_finished(entity_bits: u64, layer_id: u32) -> i32;

    unsafe fn ae_anim_clip_duration(
        entity_bits: u64,
        layer_id: u32,
        name_ptr: i32,
        name_len: i32,
    ) -> f32;
    unsafe fn ae_anim_state_effective_duration(
        entity_bits: u64,
        layer_id: u32,
        name_ptr: i32,
        name_len: i32,
    ) -> f32;
    unsafe fn ae_anim_state_name(
        entity_bits: u64,
        layer_id: u32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
    unsafe fn ae_anim_next_state_name(
        entity_bits: u64,
        layer_id: u32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
    unsafe fn ae_anim_play(
        entity_bits: u64,
        layer_id: u32,
        name_ptr: i32,
        name_len: i32,
        normalized_time: f32,
    ) -> i32;
    unsafe fn ae_anim_crossfade(
        entity_bits: u64,
        layer_id: u32,
        name_ptr: i32,
        name_len: i32,
        duration_secs: f32,
    ) -> i32;
}

pub(crate) fn anim_clip_duration_raw(entity_bits: u64, layer_id: u32, name: &str) -> f32 {
    unsafe {
        ae_anim_clip_duration(
            entity_bits,
            layer_id,
            name.as_ptr() as usize as i32,
            i32::try_from(name.len()).unwrap_or(i32::MAX),
        )
    }
}

pub(crate) fn anim_state_effective_duration_raw(
    entity_bits: u64,
    layer_id: u32,
    name: &str,
) -> f32 {
    unsafe {
        ae_anim_state_effective_duration(
            entity_bits,
            layer_id,
            name.as_ptr() as usize as i32,
            i32::try_from(name.len()).unwrap_or(i32::MAX),
        )
    }
}

pub(crate) fn anim_state_name_raw(entity_bits: u64, layer_id: u32, out: &mut [u8]) -> i32 {
    unsafe {
        ae_anim_state_name(
            entity_bits,
            layer_id,
            out.as_mut_ptr() as usize as i32,
            i32::try_from(out.len()).unwrap_or(i32::MAX),
        )
    }
}

pub(crate) fn anim_next_state_name_raw(entity_bits: u64, layer_id: u32, out: &mut [u8]) -> i32 {
    unsafe {
        ae_anim_next_state_name(
            entity_bits,
            layer_id,
            out.as_mut_ptr() as usize as i32,
            i32::try_from(out.len()).unwrap_or(i32::MAX),
        )
    }
}

pub(crate) fn anim_play_raw(
    entity_bits: u64,
    layer_id: u32,
    name: &str,
    normalized_time: f32,
) -> i32 {
    unsafe {
        ae_anim_play(
            entity_bits,
            layer_id,
            name.as_ptr() as usize as i32,
            i32::try_from(name.len()).unwrap_or(i32::MAX),
            normalized_time,
        )
    }
}

pub(crate) fn anim_crossfade_raw(
    entity_bits: u64,
    layer_id: u32,
    name: &str,
    duration_secs: f32,
) -> i32 {
    unsafe {
        ae_anim_crossfade(
            entity_bits,
            layer_id,
            name.as_ptr() as usize as i32,
            i32::try_from(name.len()).unwrap_or(i32::MAX),
            duration_secs,
        )
    }
}
