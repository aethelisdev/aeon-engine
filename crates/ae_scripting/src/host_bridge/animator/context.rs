// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`ScriptHostContext`] extension methods for animator mutations, shadowed writes, montages,
//! warp targets, and Step-2/write-through state queries.

use super::super::write_context::{
    ScriptHostContext, entity_from_bits, is_finite3, normalize_finite_quat,
};
use super::cache::{AnimatorReadCache, LayerAnimatorStateSnapshot};
use super::commands::{AnimatorSymbolAction, QueuedAnimatorCommand, animator_name_hash};
use super::shadow::{
    AnimatorWriteShadow, resolve_anim_clip_duration, resolve_anim_effective_duration,
    resolve_anim_float, resolve_anim_is_paused,
};
use crate::symbols::SymbolId;

impl<'a> ScriptHostContext<'a> {
    /// Queues an animator boolean parameter write on `entity_bits`.
    pub fn anim_set_bool(&mut self, entity_bits: u64, param_sym: SymbolId, value: bool) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetBool { param_sym, value },
            });
        }
    }

    /// Queues an animator integer parameter write on `entity_bits`.
    pub fn anim_set_int(&mut self, entity_bits: u64, param_sym: SymbolId, value: i32) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetInt { param_sym, value },
            });
        }
    }

    /// Queues an animator float parameter write on `entity_bits` (rejects non-finite inputs).
    pub fn anim_set_float(&mut self, entity_bits: u64, param_sym: SymbolId, value: f32) {
        self.anim_set_float_with_shadow(entity_bits, param_sym, value, None);
    }

    /// Queues a finite animator float parameter write and immediately updates `shadow` so same-tick
    /// `anim_state_effective_duration` and `anim_get_float_shadowed` calls see the write.
    pub fn anim_set_float_with_shadow(
        &mut self,
        entity_bits: u64,
        param_sym: SymbolId,
        value: f32,
        shadow: Option<&mut AnimatorWriteShadow>,
    ) {
        if value.is_finite()
            && !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            if let Some(sh) = shadow
                && let Some(name) = self.resolve_symbol(param_sym)
            {
                sh.record_float(entity_bits, animator_name_hash(name), value);
            }
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetFloat { param_sym, value },
            });
        }
    }

    /// Queues an animator trigger arm on `entity_bits`.
    pub fn anim_set_trigger(&mut self, entity_bits: u64, param_sym: SymbolId) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetTrigger { param_sym },
            });
        }
    }

    /// Queues an animator trigger disarm on `entity_bits`.
    pub fn anim_reset_trigger(&mut self, entity_bits: u64, param_sym: SymbolId) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::ResetTrigger { param_sym },
            });
        }
    }

    /// Sets the global animator playback speed multiplier (`0.0` pauses, `< 0.0` reverses) and
    /// updates `shadow` for immediate same-tick `anim_state_effective_duration` reads.
    pub fn anim_set_speed(
        &mut self,
        entity_bits: u64,
        speed: f32,
        shadow: Option<&mut AnimatorWriteShadow>,
    ) {
        if speed.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            if let Some(sh) = shadow {
                sh.record_speed(entity_bits, speed);
            }
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetSpeed { speed },
            });
        }
    }

    /// Immediately jumps `layer_id` to `state_sym` / `state_hash` at `normalized_time` when flushed.
    pub fn anim_play(
        &mut self,
        entity_bits: u64,
        layer_id: u32,
        state_sym: SymbolId,
        state_hash: u64,
        normalized_time: f32,
    ) {
        if (state_hash != 0 || !state_sym.is_invalid())
            && normalized_time.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::PlayState {
                    layer_id,
                    state_hash,
                    state_sym,
                    normalized_time,
                },
            });
        }
    }

    /// Smoothly crossfades `layer_id` into `state_sym` / `state_hash` over `duration_secs` on flush.
    pub fn anim_crossfade(
        &mut self,
        entity_bits: u64,
        layer_id: u32,
        state_sym: SymbolId,
        state_hash: u64,
        duration_secs: f32,
    ) {
        if (state_hash != 0 || !state_sym.is_invalid())
            && duration_secs.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::CrossfadeState {
                    layer_id,
                    state_hash,
                    state_sym,
                    duration_secs: duration_secs.max(0.0),
                },
            });
        }
    }

    /// Queues playback of a compiled animation montage on `entity_bits`.
    pub fn montage_play(
        &mut self,
        entity_bits: u64,
        montage_sym: SymbolId,
        section_sym: SymbolId,
        play_rate: f32,
    ) {
        if !montage_sym.is_invalid()
            && play_rate.is_finite()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontagePlay {
                    montage_sym,
                    section_sym,
                    play_rate: play_rate.max(0.0),
                },
            });
        }
    }

    /// Queues an immediate montage section jump (closing open windows cleanly on the cut frame).
    pub fn montage_jump_to_section(
        &mut self,
        entity_bits: u64,
        montage_sym: SymbolId,
        section_sym: SymbolId,
    ) {
        if !montage_sym.is_invalid()
            && !section_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontageJumpToSection {
                    montage_sym,
                    section_sym,
                },
            });
        }
    }

    /// Queues a dynamic next-section redirect on an active montage for combo branching.
    pub fn montage_set_next_section(
        &mut self,
        entity_bits: u64,
        montage_sym: SymbolId,
        from_sym: SymbolId,
        next_sym: SymbolId,
    ) {
        if !montage_sym.is_invalid()
            && !from_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontageSetNextSection {
                    montage_sym,
                    from_sym,
                    next_sym,
                },
            });
        }
    }

    /// Queues stopping an active montage with optional blend-out override duration.
    pub fn montage_stop(
        &mut self,
        entity_bits: u64,
        montage_sym: SymbolId,
        blend_out: Option<f32>,
    ) {
        if !montage_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            let clean_blend = blend_out.filter(|v| v.is_finite()).map(|v| v.max(0.0));
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontageStop {
                    montage_sym,
                    blend_out: clean_blend,
                },
            });
        }
    }

    /// Registers or updates a world-space `MotionWarping` target on `entity_bits`.
    pub fn anim_set_warp_target(
        &mut self,
        entity_bits: u64,
        target_sym: SymbolId,
        position: [f32; 3],
        rotation: Option<[f32; 4]>,
    ) {
        if is_finite3(position)
            && !target_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            let clean_rot = rotation.and_then(normalize_finite_quat);
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetWarpTarget {
                    target_sym,
                    position,
                    rotation: clean_rot,
                },
            });
        }
    }

    /// Removes a `MotionWarping` target from `entity_bits`.
    pub fn anim_clear_warp_target(&mut self, entity_bits: u64, target_sym: SymbolId) {
        if !target_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_extension_command(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::ClearWarpTarget { target_sym },
            });
        }
    }

    /// Reads boolean parameter `param_name` on `entity_bits` from the lock-free animator cache.
    #[must_use]
    pub fn anim_get_bool(&self, entity_bits: u64, param_name: &str) -> Option<bool> {
        self.extension::<AnimatorReadCache>()?
            .get_param_bool(entity_bits, param_name)
    }

    /// Reads integer parameter `param_name` on `entity_bits` from the lock-free animator cache.
    #[must_use]
    pub fn anim_get_int(&self, entity_bits: u64, param_name: &str) -> Option<i32> {
        self.extension::<AnimatorReadCache>()?
            .get_param_int(entity_bits, param_name)
    }

    /// Reads smoothed float parameter `param_name` on `entity_bits` from the animator cache.
    #[must_use]
    pub fn anim_get_float(&self, entity_bits: u64, param_name: &str) -> Option<f32> {
        self.extension::<AnimatorReadCache>()?
            .get_param_float(entity_bits, param_name)
    }

    /// Reads float parameter `param_name` consulting lane `shadow` before `ReadCache`.
    #[must_use]
    pub fn anim_get_float_shadowed(
        &self,
        entity_bits: u64,
        param_name: &str,
        shadow: Option<&AnimatorWriteShadow>,
    ) -> Option<f32> {
        resolve_anim_float(
            entity_bits,
            param_name,
            self.extension::<AnimatorReadCache>(),
            shadow,
        )
    }

    /// Reads latest evaluated custom `FloatCurve` value `curve_name` on `entity_bits`.
    #[must_use]
    pub fn anim_get_curve(&self, entity_bits: u64, curve_name: &str) -> Option<f32> {
        self.extension::<AnimatorReadCache>()?
            .get_curve(entity_bits, curve_name)
    }

    /// Returns `true` when `entity_bits` rests in `state_name` on `layer_id`.
    #[must_use]
    pub fn anim_is_in_state(&self, entity_bits: u64, layer_id: u32, state_name: &str) -> bool {
        self.extension::<AnimatorReadCache>()
            .is_some_and(|c| c.is_in_state(entity_bits, layer_id, state_name))
    }

    /// Returns full evaluated playback telemetry for `(entity_bits, layer_id)`, if present.
    #[must_use]
    pub fn anim_layer_state(
        &self,
        entity_bits: u64,
        layer_id: u32,
    ) -> Option<&LayerAnimatorStateSnapshot> {
        self.extension::<AnimatorReadCache>()?
            .layer_state(entity_bits, layer_id)
    }

    /// Returns unscaled clip (or weighted BlendTree) duration in seconds for `(layer_id, state_hash)`.
    #[must_use]
    pub fn anim_clip_duration(
        &self,
        entity_bits: u64,
        layer_id: u32,
        state_hash: u64,
        shadow: Option<&AnimatorWriteShadow>,
    ) -> Option<f32> {
        resolve_anim_clip_duration(
            entity_bits,
            layer_id,
            state_hash,
            self.extension::<AnimatorReadCache>(),
            shadow,
        )
    }

    /// Returns speed-scaled duration (`clip_duration / |eff_speed|`) honoring `shadow` writes.
    #[must_use]
    pub fn anim_state_effective_duration(
        &self,
        entity_bits: u64,
        layer_id: u32,
        state_hash: u64,
        shadow: Option<&AnimatorWriteShadow>,
    ) -> Option<f32> {
        resolve_anim_effective_duration(
            entity_bits,
            layer_id,
            state_hash,
            self.extension::<AnimatorReadCache>(),
            shadow,
        )
    }

    /// Returns whether `layer_id` on `entity_bits` has effectively zero playback speed,
    /// honoring intra-tick `shadow` writes (`anim_set_speed`, `anim_set_float`).
    #[must_use]
    pub fn anim_is_paused(
        &self,
        entity_bits: u64,
        layer_id: u32,
        shadow: Option<&AnimatorWriteShadow>,
    ) -> Option<bool> {
        resolve_anim_is_paused(
            entity_bits,
            layer_id,
            self.extension::<AnimatorReadCache>(),
            shadow,
        )
    }
}
