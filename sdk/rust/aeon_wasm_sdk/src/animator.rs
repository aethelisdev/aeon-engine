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
    ffi::ae_anim_set_warp_target(
        entity.into().to_bits(),
        sym,
        position[0],
        position[1],
        position[2],
        rotation_xyzw[0],
        rotation_xyzw[1],
        rotation_xyzw[2],
        rotation_xyzw[3],
    );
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

#[cfg(test)]
mod tests {
    use super::AnimationWindowPhase;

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
}
