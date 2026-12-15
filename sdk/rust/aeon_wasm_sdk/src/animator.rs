// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` wrappers for animator parameter mutations, state/curve queries,
//! montage playback control, motion-warping targets, and window phase decoding.

use crate::ffi;
use crate::world::{Entity, intern};

/// Phase encoded in the `phase` argument of exported `on_animation_event_window` callbacks.
///
/// Mirrors the host runtime window phase enum without introducing allocations or ABI drift.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnimationWindowPhase {
    /// First tick in which the entity enters the active event window (`0`).
    Start = 0,
    /// Subsequent tick while remaining inside the active event window (`1`).
    Tick = 1,
    /// Exit tick on transition out, clip loop reset, or montage cancellation (`2`).
    End = 2,
}

impl AnimationWindowPhase {
    /// Decodes the raw C-ABI `u32` passed to `on_animation_event_window`.
    #[must_use]
    pub const fn from_abi(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Start),
            1 => Some(Self::Tick),
            2 => Some(Self::End),
            _ => None,
        }
    }
}

/// Queues a boolean animator parameter write executed at the end of Step 1.
pub fn anim_set_bool(entity: impl Into<Entity>, param: &str, value: bool) {
    let sym = intern(param);
    ffi::ae_anim_set_bool(entity.into().to_bits(), sym, i32::from(value));
}

/// Queues an integer animator parameter write executed at the end of Step 1.
pub fn anim_set_int(entity: impl Into<Entity>, param: &str, value: i32) {
    let sym = intern(param);
    ffi::ae_anim_set_int(entity.into().to_bits(), sym, value);
}

/// Queues a floating-point animator parameter write executed at the end of Step 1.
pub fn anim_set_float(entity: impl Into<Entity>, param: &str, value: f32) {
    let sym = intern(param);
    ffi::ae_anim_set_float(entity.into().to_bits(), sym, value);
}

/// Arms an animator trigger parameter consumed on the next matching transition.
pub fn anim_set_trigger(entity: impl Into<Entity>, param: &str) {
    let sym = intern(param);
    ffi::ae_anim_set_trigger(entity.into().to_bits(), sym);
}

/// Clears a pending animator trigger parameter before evaluation.
pub fn anim_reset_trigger(entity: impl Into<Entity>, param: &str) {
    let sym = intern(param);
    ffi::ae_anim_reset_trigger(entity.into().to_bits(), sym);
}

/// Starts or overrides an animation montage on its configured slot (`section` may be empty).
pub fn montage_play(entity: impl Into<Entity>, montage: &str, section: &str, play_rate: f32) {
    let m_sym = intern(montage);
    let s_sym = if section.is_empty() {
        0
    } else {
        intern(section)
    };
    ffi::ae_montage_play(entity.into().to_bits(), m_sym, s_sym, play_rate);
}

/// Immediately jumps an active montage to `section`.
pub fn montage_jump_to_section(entity: impl Into<Entity>, montage: &str, section: &str) {
    let m_sym = intern(montage);
    let s_sym = intern(section);
    ffi::ae_montage_jump_to_section(entity.into().to_bits(), m_sym, s_sym);
}

/// Chains `next_section` after `from_section` on a playing montage without losing combo window state.
pub fn montage_set_next_section(
    entity: impl Into<Entity>,
    montage: &str,
    from_section: &str,
    next_section: &str,
) {
    let m_sym = intern(montage);
    let from_sym = intern(from_section);
    let next_sym = intern(next_section);
    ffi::ae_montage_set_next_section(entity.into().to_bits(), m_sym, from_sym, next_sym);
}

/// Fades out and stops an active montage over `blend_out` seconds.
pub fn montage_stop(entity: impl Into<Entity>, montage: &str, blend_out: f32) {
    let m_sym = intern(montage);
    ffi::ae_montage_stop(entity.into().to_bits(), m_sym, blend_out);
}

/// Registers or updates a named world-space motion-warping target transform (`pos` + `quat`).
pub fn anim_set_warp_target(
    entity: impl Into<Entity>,
    target: &str,
    position: [f32; 3],
    rotation_xyzw: [f32; 4],
) {
    let sym = intern(target);
    ffi::anim_set_warp_target_raw(entity.into().to_bits(), sym, position, rotation_xyzw);
}

/// Removes a named motion-warping target from `entity`.
pub fn anim_clear_warp_target(entity: impl Into<Entity>, target: &str) {
    let sym = intern(target);
    ffi::ae_anim_clear_warp_target(entity.into().to_bits(), sym);
}

/// Reads the cached boolean animator parameter from the previous Step 3 lock-free snapshot.
#[must_use]
pub fn anim_get_bool(entity: impl Into<Entity>, param: &str) -> bool {
    let sym = intern(param);
    ffi::ae_anim_get_bool(entity.into().to_bits(), sym) != 0
}

/// Reads the cached integer animator parameter from the previous Step 3 lock-free snapshot.
#[must_use]
pub fn anim_get_int(entity: impl Into<Entity>, param: &str) -> i32 {
    let sym = intern(param);
    ffi::ae_anim_get_int(entity.into().to_bits(), sym)
}

/// Reads the cached float animator parameter from the previous Step 3 lock-free snapshot.
#[must_use]
pub fn anim_get_float(entity: impl Into<Entity>, param: &str) -> f32 {
    let sym = intern(param);
    ffi::ae_anim_get_float(entity.into().to_bits(), sym)
}

/// Reads an evaluated animation curve value (`0.0` when unset) from the Step 3 read cache.
#[must_use]
pub fn anim_get_curve(entity: impl Into<Entity>, curve: &str) -> f32 {
    let sym = intern(curve);
    ffi::ae_anim_get_curve(entity.into().to_bits(), sym)
}

/// Returns `true` when `layer_id` on `entity` currently executes `state_name` or transitions out of it.
#[must_use]
pub fn anim_is_in_state(entity: impl Into<Entity>, layer_id: u32, state_name: &str) -> bool {
    let sym = intern(state_name);
    ffi::ae_anim_is_in_state(entity.into().to_bits(), layer_id, sym) != 0
}

/// Computes the deterministic 64-bit FNV-1a state/clip/parameter hash matching the host runtime.
#[must_use]
pub const fn anim_name_hash(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    if hash == 0 { 1 } else { hash }
}

/// Queues a global animator speed multiplier write and updates the intra-tick write shadow.
pub fn anim_set_speed(entity: impl Into<Entity>, speed: f32) {
    ffi::ae_anim_set_speed(entity.into().to_bits(), speed);
}

/// Jumps `layer_id` on `entity` immediately to `state_name` starting at `normalized_time`.
pub fn anim_play(
    entity: impl Into<Entity>,
    layer_id: u32,
    state_name: &str,
    normalized_time: f32,
) -> bool {
    ffi::anim_play_raw(
        entity.into().to_bits(),
        layer_id,
        state_name,
        normalized_time,
    ) == 1
}

/// Smoothly blends `layer_id` on `entity` to `state_name` over `duration_secs` seconds.
pub fn anim_crossfade(
    entity: impl Into<Entity>,
    layer_id: u32,
    state_name: &str,
    duration_secs: f32,
) -> bool {
    ffi::anim_crossfade_raw(entity.into().to_bits(), layer_id, state_name, duration_secs) == 1
}

/// Reads the unscaled clip duration for `state_or_clip_name` (`None` if absent or OOB).
#[must_use]
pub fn anim_clip_duration(
    entity: impl Into<Entity>,
    layer_id: u32,
    state_or_clip_name: &str,
) -> Option<f32> {
    let secs = ffi::anim_clip_duration_raw(entity.into().to_bits(), layer_id, state_or_clip_name);
    (secs >= 0.0).then_some(secs)
}

/// Zero-allocation clip duration lookup by precomputed [`anim_name_hash`] (`None` if absent).
#[must_use]
pub fn anim_clip_duration_by_hash(
    entity: impl Into<Entity>,
    layer_id: u32,
    state_hash: u64,
) -> Option<f32> {
    let secs = ffi::ae_anim_clip_duration_by_hash(entity.into().to_bits(), layer_id, state_hash);
    (secs >= 0.0).then_some(secs)
}

/// Reads speed-scaled effective duration honoring `AnimatorWriteShadow` (`Some(0.0)` when paused, `None` when absent).
#[must_use]
pub fn anim_state_effective_duration(
    entity: impl Into<Entity>,
    layer_id: u32,
    state_name: &str,
) -> Option<f32> {
    let secs =
        ffi::anim_state_effective_duration_raw(entity.into().to_bits(), layer_id, state_name);
    (secs >= 0.0).then_some(secs)
}

/// Zero-allocation effective duration lookup by precomputed [`anim_name_hash`] honoring `AnimatorWriteShadow`.
#[must_use]
pub fn anim_state_effective_duration_by_hash(
    entity: impl Into<Entity>,
    layer_id: u32,
    state_hash: u64,
) -> Option<f32> {
    let secs = ffi::ae_anim_state_effective_duration_by_hash(
        entity.into().to_bits(),
        layer_id,
        state_hash,
    );
    (secs >= 0.0).then_some(secs)
}

/// Reads the active state hash on `layer_id` (`0` when absent).
#[must_use]
pub fn anim_state_hash(entity: impl Into<Entity>, layer_id: u32) -> u64 {
    ffi::ae_anim_state_hash(entity.into().to_bits(), layer_id)
}

/// Reads the incoming crossfade state hash on `layer_id` (`0` when idle or absent).
#[must_use]
pub fn anim_next_state_hash(entity: impl Into<Entity>, layer_id: u32) -> u64 {
    ffi::ae_anim_next_state_hash(entity.into().to_bits(), layer_id)
}

/// Reads completed loop wrap cycles of the active state on `layer_id` (`0` when absent).
#[must_use]
pub fn anim_loop_count(entity: impl Into<Entity>, layer_id: u32) -> u32 {
    ffi::ae_anim_loop_count(entity.into().to_bits(), layer_id)
}

/// Reads monotonic `loop_count + normalized_time` progression on `layer_id` (`0.0` when absent).
#[must_use]
pub fn anim_total_normalized_time(entity: impl Into<Entity>, layer_id: u32) -> f64 {
    ffi::ae_anim_total_normalized_time(entity.into().to_bits(), layer_id)
}

/// Reads wrapped normalized playback time in `[0.0, 1.0)` on `layer_id` (`0.0` when absent).
#[must_use]
pub fn anim_normalized_time(entity: impl Into<Entity>, layer_id: u32) -> f32 {
    ffi::ae_anim_normalized_time(entity.into().to_bits(), layer_id)
}

/// Reads active crossfade blend progress in `[0.0, 1.0]` on `layer_id` (`0.0` when idle).
#[must_use]
pub fn anim_transition_progress(entity: impl Into<Entity>, layer_id: u32) -> f32 {
    ffi::ae_anim_transition_progress(entity.into().to_bits(), layer_id)
}

/// Returns whether `layer_id` is actively transitioning (`None` when entity/layer is absent).
#[must_use]
pub fn anim_is_transitioning(entity: impl Into<Entity>, layer_id: u32) -> Option<bool> {
    decode_tri_bool(ffi::ae_anim_is_transitioning(
        entity.into().to_bits(),
        layer_id,
    ))
}

/// Returns whether `layer_id` is currently paused (`None` when entity/layer is absent).
#[must_use]
pub fn anim_is_paused(entity: impl Into<Entity>, layer_id: u32) -> Option<bool> {
    decode_tri_bool(ffi::ae_anim_is_paused(entity.into().to_bits(), layer_id))
}

/// Returns whether the active non-looping clip on `layer_id` reached completion (`None` when absent).
#[must_use]
pub fn anim_is_finished(entity: impl Into<Entity>, layer_id: u32) -> Option<bool> {
    decode_tri_bool(ffi::ae_anim_is_finished(entity.into().to_bits(), layer_id))
}

/// Copies the active state name on `layer_id` into caller-owned `out` without allocation, returning
/// the full untruncated byte length (`None` when absent).
#[must_use]
pub fn anim_state_name_into(
    entity: impl Into<Entity>,
    layer_id: u32,
    out: &mut [u8],
) -> Option<usize> {
    let raw = ffi::anim_state_name_raw(entity.into().to_bits(), layer_id, out);
    usize::try_from(raw).ok()
}

/// Copies the incoming crossfade state name on `layer_id` into caller-owned `out` without allocation,
/// returning the full untruncated byte length (`None` when idle or absent).
#[must_use]
pub fn anim_next_state_name_into(
    entity: impl Into<Entity>,
    layer_id: u32,
    out: &mut [u8],
) -> Option<usize> {
    let raw = ffi::anim_next_state_name_raw(entity.into().to_bits(), layer_id, out);
    usize::try_from(raw).ok()
}

#[inline]
const fn decode_tri_bool(raw: i32) -> Option<bool> {
    match raw {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_window_phase_decodes_abi_tags_and_rejects_out_of_range() {
        assert_eq!(
            AnimationWindowPhase::from_abi(0),
            Some(AnimationWindowPhase::Start)
        );
        assert_eq!(
            AnimationWindowPhase::from_abi(1),
            Some(AnimationWindowPhase::Tick)
        );
        assert_eq!(
            AnimationWindowPhase::from_abi(2),
            Some(AnimationWindowPhase::End)
        );
        assert_eq!(AnimationWindowPhase::from_abi(3), None);
        assert_eq!(AnimationWindowPhase::from_abi(u32::MAX), None);
    }

    #[test]
    fn host_stub_animator_queries_fail_closed_and_hash_is_deterministic() {
        assert_ne!(anim_name_hash("Attack"), 0);
        assert_eq!(anim_name_hash("Attack"), anim_name_hash("Attack"));
        assert_ne!(anim_name_hash("Attack"), anim_name_hash("Idle"));

        let missing = Entity::from_bits(0);
        let mut buf = [0u8; 32];
        assert!(!anim_play(missing, 0, "Attack", 0.0));
        assert!(!anim_crossfade(missing, 0, "Attack", 0.15));
        assert_eq!(anim_clip_duration(missing, 0, "Attack"), None);
        assert_eq!(anim_clip_duration_by_hash(missing, 0, 42), None);
        assert_eq!(anim_state_effective_duration(missing, 0, "Attack"), None);
        assert_eq!(anim_state_effective_duration_by_hash(missing, 0, 42), None);
        assert_eq!(anim_state_hash(missing, 0), 0);
        assert_eq!(anim_next_state_hash(missing, 0), 0);
        assert_eq!(anim_loop_count(missing, 0), 0);
        assert_eq!(anim_total_normalized_time(missing, 0), 0.0);
        assert_eq!(anim_normalized_time(missing, 0), 0.0);
        assert_eq!(anim_transition_progress(missing, 0), 0.0);
        assert_eq!(anim_is_transitioning(missing, 0), None);
        assert_eq!(anim_is_paused(missing, 0), None);
        assert_eq!(anim_is_finished(missing, 0), None);
        assert_eq!(anim_state_name_into(missing, 0, &mut buf), None);
        assert_eq!(anim_next_state_name_into(missing, 0, &mut buf), None);
    }
}
