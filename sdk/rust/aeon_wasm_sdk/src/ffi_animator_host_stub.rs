// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native non-`wasm32` host stubs for Animator playback, telemetry, and duration queries during unit tests.

pub(crate) fn ae_anim_set_speed(_entity_bits: u64, _speed: f32) {}

pub(crate) fn ae_anim_clip_duration_by_hash(
    _entity_bits: u64,
    _layer_id: u32,
    _state_hash: u64,
) -> f32 {
    -1.0
}

pub(crate) fn ae_anim_state_effective_duration_by_hash(
    _entity_bits: u64,
    _layer_id: u32,
    _state_hash: u64,
) -> f32 {
    -1.0
}

pub(crate) fn ae_anim_state_hash(_entity_bits: u64, _layer_id: u32) -> u64 {
    0
}

pub(crate) fn ae_anim_next_state_hash(_entity_bits: u64, _layer_id: u32) -> u64 {
    0
}

pub(crate) fn ae_anim_loop_count(_entity_bits: u64, _layer_id: u32) -> u32 {
    0
}

pub(crate) fn ae_anim_total_normalized_time(_entity_bits: u64, _layer_id: u32) -> f64 {
    0.0
}

pub(crate) fn ae_anim_normalized_time(_entity_bits: u64, _layer_id: u32) -> f32 {
    0.0
}

pub(crate) fn ae_anim_transition_progress(_entity_bits: u64, _layer_id: u32) -> f32 {
    0.0
}

pub(crate) fn ae_anim_is_transitioning(_entity_bits: u64, _layer_id: u32) -> i32 {
    -1
}

pub(crate) fn ae_anim_is_paused(_entity_bits: u64, _layer_id: u32) -> i32 {
    -1
}

pub(crate) fn ae_anim_is_finished(_entity_bits: u64, _layer_id: u32) -> i32 {
    -1
}

pub(crate) fn anim_clip_duration_raw(_entity_bits: u64, _layer_id: u32, _name: &str) -> f32 {
    -1.0
}

pub(crate) fn anim_state_effective_duration_raw(
    _entity_bits: u64,
    _layer_id: u32,
    _name: &str,
) -> f32 {
    -1.0
}

pub(crate) fn anim_state_name_raw(_entity_bits: u64, _layer_id: u32, _out: &mut [u8]) -> i32 {
    -1
}

pub(crate) fn anim_next_state_name_raw(_entity_bits: u64, _layer_id: u32, _out: &mut [u8]) -> i32 {
    -1
}

pub(crate) fn anim_play_raw(
    _entity_bits: u64,
    _layer_id: u32,
    _name: &str,
    _normalized_time: f32,
) -> i32 {
    0
}

pub(crate) fn anim_crossfade_raw(
    _entity_bits: u64,
    _layer_id: u32,
    _name: &str,
    _duration_secs: f32,
) -> i32 {
    0
}
