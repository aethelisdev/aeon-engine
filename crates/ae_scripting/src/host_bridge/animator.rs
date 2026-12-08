// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Animation parameter, montage, and motion-warping command/query bridges exposed across
//! main-thread and worker-thread [`crate::ScriptHostContext`] calls.

use super::commands::ScriptCommand;
use super::write_context::{
    ScriptHostContext, entity_from_bits, is_finite3, normalize_finite_quat,
};
use crate::symbols::SymbolId;
use ae_ecs::Entity;
use std::collections::HashMap;

/// Resolved, string-backed animator control mutation drained after script execution phases.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimatorScriptCommand {
    /// Target entity owning the `Animator` component.
    pub entity: Entity,
    /// Specific parameter, montage, or warp target operation to apply prior to `Animator::evaluate`.
    pub action: AnimatorScriptAction,
}

/// Concrete animator mutation queued by gameplay scripts in FIFO execution order.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimatorScriptAction {
    /// Sets boolean animator parameter `param` to `value`.
    SetBool {
        /// Parameter name.
        param: String,
        /// Target boolean state.
        value: bool,
    },
    /// Sets integer animator parameter `param` to `value`.
    SetInt {
        /// Parameter name.
        param: String,
        /// Target integer value.
        value: i32,
    },
    /// Sets damped float animator parameter target `param` to `value`.
    SetFloat {
        /// Parameter name.
        param: String,
        /// Target scalar value.
        value: f32,
    },
    /// Arms a one-shot trigger animator parameter `param`.
    SetTrigger {
        /// Parameter name.
        param: String,
    },
    /// Disarms a trigger animator parameter `param`.
    ResetTrigger {
        /// Parameter name.
        param: String,
    },
    /// Starts or queues montage asset `montage` with optional section and playback rate.
    MontagePlay {
        /// Compiled montage identifier/name or GUID token.
        montage: String,
        /// Optional starting section name (`None` starts at beginning / section 0).
        section: Option<String>,
        /// Playback speed multiplier.
        play_rate: f32,
    },
    /// Jumps an active montage directly to `section`.
    MontageJumpToSection {
        /// Compiled montage identifier/name or GUID token.
        montage: String,
        /// Destination section name.
        section: String,
    },
    /// Dynamically redirects the next section following `from_section`.
    MontageSetNextSection {
        /// Compiled montage identifier/name or GUID token.
        montage: String,
        /// Preceding section name.
        from_section: String,
        /// Redirected section name (`None` clears link).
        next_section: Option<String>,
    },
    /// Stops an active montage (or initiates custom blend-out override).
    MontageStop {
        /// Compiled montage identifier/name or GUID token.
        montage: String,
        /// Optional blend-out override duration (`>= 0.0`).
        blend_out: Option<f32>,
    },
    /// Registers or updates a world-space `MotionWarping` target associated with `target`.
    SetWarpTarget {
        /// Warp target channel name.
        target: String,
        /// World-space target translation `[x, y, z]`.
        position: [f32; 3],
        /// Optional normalized world-space target orientation `[x, y, z, w]`.
        rotation: Option<[f32; 4]>,
    },
    /// Clears an active `MotionWarping` target channel.
    ClearWarpTarget {
        /// Warp target channel name.
        target: String,
    },
}

/// Thread-safe read interface exposing live animator parameters, curves, and active states to
/// `Update` / `FixedUpdate` / `LateUpdate` scripts without locking.
pub trait AnimatorReadLookup: Sync {
    /// Reads boolean parameter `param_name` on `entity_bits`, if bound.
    fn get_param_bool(&self, entity_bits: u64, param_name: &str) -> Option<bool>;
    /// Reads integer parameter `param_name` on `entity_bits`, if bound.
    fn get_param_int(&self, entity_bits: u64, param_name: &str) -> Option<i32>;
    /// Reads float parameter `param_name` on `entity_bits`, if bound.
    fn get_param_float(&self, entity_bits: u64, param_name: &str) -> Option<f32>;
    /// Reads latest evaluated scalar curve `curve_name` on `entity_bits`, if present.
    fn get_curve(&self, entity_bits: u64, curve_name: &str) -> Option<f32>;
    /// Returns `true` when `entity_bits`'s `layer_id` currently rests in `state_name`.
    fn is_in_state(&self, entity_bits: u64, layer_id: u32, state_name: &str) -> bool;
}

/// Per-entity cached animator parameter/curve/state snapshot populated by the animation pipeline.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntityAnimatorSnapshot {
    /// Active boolean `(param_name, value)` pairs.
    pub bool_params: Vec<(String, bool)>,
    /// Active integer `(param_name, value)` pairs.
    pub int_params: Vec<(String, i32)>,
    /// Active damped float `(param_name, current_value)` pairs.
    pub float_params: Vec<(String, f32)>,
    /// Last evaluated scalar `(curve_name, value)` channels.
    pub curves: Vec<(String, f32)>,
    /// Active `(layer_id, state_name)` stack entries.
    pub active_states: Vec<(u32, String)>,
}

impl EntityAnimatorSnapshot {
    /// Clears all slices while retaining heap vector capacities for zero-alloc frame refreshes.
    pub fn clear(&mut self) {
        self.bool_params.clear();
        self.int_params.clear();
        self.float_params.clear();
        self.curves.clear();
        self.active_states.clear();
    }
}

/// Lock-free `Sync` cache of entity animator snapshots owned by [`crate::ScriptManager`].
#[derive(Debug, Clone, Default)]
pub struct AnimatorReadCache {
    by_entity: HashMap<u64, EntityAnimatorSnapshot>,
}

impl AnimatorReadCache {
    /// Creates an empty [`AnimatorReadCache`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes all entity entries while retaining outer hash capacity across resets.
    pub fn clear_entries(&mut self) {
        for entry in self.by_entity.values_mut() {
            entry.clear();
        }
    }

    /// Returns a cleared or newly inserted mutable snapshot buffer for `entity_bits`.
    pub fn entry_mut(&mut self, entity_bits: u64) -> &mut EntityAnimatorSnapshot {
        let entry = self.by_entity.entry(entity_bits).or_default();
        entry.clear();
        entry
    }
}

impl AnimatorReadLookup for AnimatorReadCache {
    fn get_param_bool(&self, entity_bits: u64, param_name: &str) -> Option<bool> {
        self.by_entity
            .get(&entity_bits)?
            .bool_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    fn get_param_int(&self, entity_bits: u64, param_name: &str) -> Option<i32> {
        self.by_entity
            .get(&entity_bits)?
            .int_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    fn get_param_float(&self, entity_bits: u64, param_name: &str) -> Option<f32> {
        self.by_entity
            .get(&entity_bits)?
            .float_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    fn get_curve(&self, entity_bits: u64, curve_name: &str) -> Option<f32> {
        self.by_entity
            .get(&entity_bits)?
            .curves
            .iter()
            .find(|(n, _)| n == curve_name)
            .map(|(_, v)| *v)
    }

    fn is_in_state(&self, entity_bits: u64, layer_id: u32, state_name: &str) -> bool {
        self.by_entity.get(&entity_bits).is_some_and(|e| {
            e.active_states
                .iter()
                .any(|(lid, name)| *lid == layer_id && name == state_name)
        })
    }
}

impl<'a> ScriptHostContext<'a> {
    /// Queues an animator boolean parameter write on `entity_bits`.
    pub fn anim_set_bool(&mut self, entity_bits: u64, param_sym: SymbolId, value: bool) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_command(ScriptCommand::AnimSetBool {
                entity,
                param_sym,
                value,
            });
        }
    }

    /// Queues an animator integer parameter write on `entity_bits`.
    pub fn anim_set_int(&mut self, entity_bits: u64, param_sym: SymbolId, value: i32) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_command(ScriptCommand::AnimSetInt {
                entity,
                param_sym,
                value,
            });
        }
    }

    /// Queues an animator float parameter write on `entity_bits` (rejects non-finite inputs).
    pub fn anim_set_float(&mut self, entity_bits: u64, param_sym: SymbolId, value: f32) {
        if value.is_finite()
            && !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_command(ScriptCommand::AnimSetFloat {
                entity,
                param_sym,
                value,
            });
        }
    }

    /// Queues an animator trigger arm on `entity_bits`.
    pub fn anim_set_trigger(&mut self, entity_bits: u64, param_sym: SymbolId) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_command(ScriptCommand::AnimSetTrigger { entity, param_sym });
        }
    }

    /// Queues an animator trigger disarm on `entity_bits`.
    pub fn anim_reset_trigger(&mut self, entity_bits: u64, param_sym: SymbolId) {
        if !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_command(ScriptCommand::AnimResetTrigger { entity, param_sym });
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
            self.push_command(ScriptCommand::MontagePlay {
                entity,
                montage_sym,
                section_sym,
                play_rate: play_rate.max(0.0),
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
            self.push_command(ScriptCommand::MontageJumpToSection {
                entity,
                montage_sym,
                section_sym,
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
            self.push_command(ScriptCommand::MontageSetNextSection {
                entity,
                montage_sym,
                from_sym,
                next_sym,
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
            self.push_command(ScriptCommand::MontageStop {
                entity,
                montage_sym,
                blend_out: clean_blend,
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
            self.push_command(ScriptCommand::AnimSetWarpTarget {
                entity,
                target_sym,
                position,
                rotation: clean_rot,
            });
        }
    }

    /// Removes a `MotionWarping` target from `entity_bits`.
    pub fn anim_clear_warp_target(&mut self, entity_bits: u64, target_sym: SymbolId) {
        if !target_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
            self.push_command(ScriptCommand::AnimClearWarpTarget { entity, target_sym });
        }
    }

    /// Reads boolean parameter `param_name` on `entity_bits` from the lock-free animator cache.
    #[must_use]
    pub fn anim_get_bool(&self, entity_bits: u64, param_name: &str) -> Option<bool> {
        self.read
            .animator_lookup?
            .get_param_bool(entity_bits, param_name)
    }

    /// Reads integer parameter `param_name` on `entity_bits` from the lock-free animator cache.
    #[must_use]
    pub fn anim_get_int(&self, entity_bits: u64, param_name: &str) -> Option<i32> {
        self.read
            .animator_lookup?
            .get_param_int(entity_bits, param_name)
    }

    /// Reads smoothed float parameter `param_name` on `entity_bits` from the animator cache.
    #[must_use]
    pub fn anim_get_float(&self, entity_bits: u64, param_name: &str) -> Option<f32> {
        self.read
            .animator_lookup?
            .get_param_float(entity_bits, param_name)
    }

    /// Reads latest evaluated custom `FloatCurve` value `curve_name` on `entity_bits`.
    #[must_use]
    pub fn anim_get_curve(&self, entity_bits: u64, curve_name: &str) -> Option<f32> {
        self.read
            .animator_lookup?
            .get_curve(entity_bits, curve_name)
    }

    /// Returns `true` when `entity_bits` rests in `state_name` on `layer_id`.
    #[must_use]
    pub fn anim_is_in_state(&self, entity_bits: u64, layer_id: u32, state_name: &str) -> bool {
        self.read
            .animator_lookup
            .is_some_and(|l| l.is_in_state(entity_bits, layer_id, state_name))
    }
}