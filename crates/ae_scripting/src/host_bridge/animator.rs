// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Animation parameter, montage, and motion-warping command/query bridges exposed across
//! main-thread and worker-thread [`crate::ScriptHostContext`] calls.

use super::write_context::{
    ScriptHostContext, entity_from_bits, is_finite3, normalize_finite_quat,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};
use ae_ecs::Entity;
use std::collections::HashMap;

/// Windowed animation event execution phase exposed to scripting runtimes.
///
/// Maps directly onto engine event-window boundaries without coupling `ae_scripting` or language
/// backends to `ae_animator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AnimationWindowPhase {
    /// Non-windowed point event trigger.
    Point = 0,
    /// First active frame of an event window.
    Start = 1,
    /// Active intermediate frame while remaining inside an event window.
    Tick = 2,
    /// Guaranteed final exit frame of an active event window (fires even on montage interrupt).
    End = 3,
}

/// Animator state machine transition phase exposed to scripting runtimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AnimatorStatePhase {
    /// Animator entered the referenced state.
    Enter = 0,
    /// Animator exited the referenced state.
    Exit = 1,
}

/// Step-6 animation event, window lifecycle, or state transition queued for script hook dispatch.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimatorScriptEvent {
    /// Point animation event crossed during timeline sweep.
    PointEvent {
        /// Entity owning the animator emitting this event.
        entity_bits: u64,
        /// Optional resolved event string name (`""` if unknown).
        event_name: String,
        /// Dense compiled event ID.
        event_id: u32,
        /// Numeric float payload.
        float_val: f32,
        /// Numeric integer payload.
        int_val: i32,
    },
    /// Windowed animation event interval notification (`Start`, `Tick`, `End`).
    EventWindow {
        /// Entity owning the animator emitting this window phase.
        entity_bits: u64,
        /// Optional resolved event string name (`""` if unknown).
        event_name: String,
        /// Dense compiled event ID.
        event_id: u32,
        /// Window lifecycle phase.
        phase: AnimationWindowPhase,
        /// Numeric float payload.
        float_val: f32,
        /// Numeric integer payload.
        int_val: i32,
    },
    /// State machine enter or exit transition notification.
    StateTransition {
        /// Entity owning the animator transitioning state.
        entity_bits: u64,
        /// Controller layer index.
        layer_id: u32,
        /// Human-readable state name.
        state_name: String,
        /// Dense compiled state ID.
        state_id: u32,
        /// `AnimatorStatePhase::Enter` or `AnimatorStatePhase::Exit`.
        phase: AnimatorStatePhase,
    },
}

impl AnimatorScriptEvent {
    /// Returns owning entity packed bits used to order dispatches deterministically.
    #[must_use]
    pub const fn entity_bits(&self) -> u64 {
        match self {
            Self::PointEvent { entity_bits, .. }
            | Self::EventWindow { entity_bits, .. }
            | Self::StateTransition { entity_bits, .. } => *entity_bits,
        }
    }
}

/// Symbol-interned animator mutation queued inside workers or direct calls prior to global symbol
/// resolution into [`AnimatorScriptCommand`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueuedAnimatorCommand {
    /// Target entity owning the `Animator` component.
    pub entity: Entity,
    /// Deferred symbol-keyed animator mutation.
    pub action: AnimatorSymbolAction,
}

/// Symbol-keyed deferred animator action translated into [`AnimatorScriptAction`] once global symbols resolve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnimatorSymbolAction {
    /// Sets boolean animator parameter `param_sym` to `value`.
    SetBool {
        /// Interned parameter symbol.
        param_sym: SymbolId,
        /// Target boolean value.
        value: bool,
    },
    /// Sets integer animator parameter `param_sym` to `value`.
    SetInt {
        /// Interned parameter symbol.
        param_sym: SymbolId,
        /// Target integer value.
        value: i32,
    },
    /// Sets damped float animator parameter `param_sym` to `value`.
    SetFloat {
        /// Interned parameter symbol.
        param_sym: SymbolId,
        /// Target float value.
        value: f32,
    },
    /// Arms trigger parameter `param_sym`.
    SetTrigger {
        /// Interned trigger parameter symbol.
        param_sym: SymbolId,
    },
    /// Disarms trigger parameter `param_sym`.
    ResetTrigger {
        /// Interned trigger parameter symbol.
        param_sym: SymbolId,
    },
    /// Starts or queues montage playback.
    MontagePlay {
        /// Interned montage identifier symbol.
        montage_sym: SymbolId,
        /// Optional starting section symbol (`SymbolId::INVALID` for start).
        section_sym: SymbolId,
        /// Playback speed multiplier.
        play_rate: f32,
    },
    /// Jumps an active montage directly to `section_sym`.
    MontageJumpToSection {
        /// Interned montage identifier symbol.
        montage_sym: SymbolId,
        /// Destination section symbol.
        section_sym: SymbolId,
    },
    /// Redirects the next section following `from_sym`.
    MontageSetNextSection {
        /// Interned montage identifier symbol.
        montage_sym: SymbolId,
        /// Current section symbol.
        from_sym: SymbolId,
        /// Redirected section symbol (`SymbolId::INVALID` clears override).
        next_sym: SymbolId,
    },
    /// Stops an active montage cleanly.
    MontageStop {
        /// Interned montage identifier symbol.
        montage_sym: SymbolId,
        /// Optional blend-out duration override.
        blend_out: Option<f32>,
    },
    /// Sets or updates a world-space `MotionWarping` target channel.
    SetWarpTarget {
        /// Interned warp target symbol.
        target_sym: SymbolId,
        /// World-space translation `[x, y, z]`.
        position: [f32; 3],
        /// Optional normalized world-space rotation `[x, y, z, w]`.
        rotation: Option<[f32; 4]>,
    },
    /// Clears a named `MotionWarping` target channel.
    ClearWarpTarget {
        /// Interned warp target symbol.
        target_sym: SymbolId,
    },
}

fn remap_opt(sym: &mut SymbolId, resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {
    if !sym.is_invalid() {
        *sym = resolve(*sym);
    }
}

fn resolve_sym_string(symbols: &SymbolInterner, sym: SymbolId) -> Option<String> {
    (!sym.is_invalid())
        .then(|| symbols.resolve(sym).map(str::to_owned))
        .flatten()
}

impl ExtensionCommand for QueuedAnimatorCommand {
    fn remap_symbols(&mut self, resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {
        match &mut self.action {
            AnimatorSymbolAction::SetBool { param_sym, .. }
            | AnimatorSymbolAction::SetInt { param_sym, .. }
            | AnimatorSymbolAction::SetFloat { param_sym, .. }
            | AnimatorSymbolAction::SetTrigger { param_sym }
            | AnimatorSymbolAction::ResetTrigger { param_sym }
            | AnimatorSymbolAction::MontageStop {
                montage_sym: param_sym,
                ..
            }
            | AnimatorSymbolAction::SetWarpTarget {
                target_sym: param_sym,
                ..
            }
            | AnimatorSymbolAction::ClearWarpTarget {
                target_sym: param_sym,
            } => remap_opt(param_sym, resolve),
            AnimatorSymbolAction::MontagePlay {
                montage_sym,
                section_sym,
                ..
            }
            | AnimatorSymbolAction::MontageJumpToSection {
                montage_sym,
                section_sym,
            } => {
                remap_opt(montage_sym, resolve);
                remap_opt(section_sym, resolve);
            }
            AnimatorSymbolAction::MontageSetNextSection {
                montage_sym,
                from_sym,
                next_sym,
            } => {
                remap_opt(montage_sym, resolve);
                remap_opt(from_sym, resolve);
                remap_opt(next_sym, resolve);
            }
        }
    }

    fn push_resolved(self: Box<Self>, symbols: &SymbolInterner, queue: &mut ExtensionCommandQueue) {
        let entity = self.entity;
        let action = match self.action {
            AnimatorSymbolAction::SetBool { param_sym, value } => {
                resolve_sym_string(symbols, param_sym)
                    .map(|param| AnimatorScriptAction::SetBool { param, value })
            }
            AnimatorSymbolAction::SetInt { param_sym, value } => {
                resolve_sym_string(symbols, param_sym)
                    .map(|param| AnimatorScriptAction::SetInt { param, value })
            }
            AnimatorSymbolAction::SetFloat { param_sym, value } => {
                resolve_sym_string(symbols, param_sym)
                    .map(|param| AnimatorScriptAction::SetFloat { param, value })
            }
            AnimatorSymbolAction::SetTrigger { param_sym } => {
                resolve_sym_string(symbols, param_sym)
                    .map(|param| AnimatorScriptAction::SetTrigger { param })
            }
            AnimatorSymbolAction::ResetTrigger { param_sym } => {
                resolve_sym_string(symbols, param_sym)
                    .map(|param| AnimatorScriptAction::ResetTrigger { param })
            }
            AnimatorSymbolAction::MontagePlay {
                montage_sym,
                section_sym,
                play_rate,
            } => resolve_sym_string(symbols, montage_sym).map(|montage| {
                AnimatorScriptAction::MontagePlay {
                    montage,
                    section: resolve_sym_string(symbols, section_sym),
                    play_rate,
                }
            }),
            AnimatorSymbolAction::MontageJumpToSection {
                montage_sym,
                section_sym,
            } => resolve_sym_string(symbols, montage_sym)
                .zip(resolve_sym_string(symbols, section_sym))
                .map(
                    |(montage, section)| AnimatorScriptAction::MontageJumpToSection {
                        montage,
                        section,
                    },
                ),
            AnimatorSymbolAction::MontageSetNextSection {
                montage_sym,
                from_sym,
                next_sym,
            } => resolve_sym_string(symbols, montage_sym)
                .zip(resolve_sym_string(symbols, from_sym))
                .map(
                    |(montage, from_section)| AnimatorScriptAction::MontageSetNextSection {
                        montage,
                        from_section,
                        next_section: resolve_sym_string(symbols, next_sym),
                    },
                ),
            AnimatorSymbolAction::MontageStop {
                montage_sym,
                blend_out,
            } => resolve_sym_string(symbols, montage_sym)
                .map(|montage| AnimatorScriptAction::MontageStop { montage, blend_out }),
            AnimatorSymbolAction::SetWarpTarget {
                target_sym,
                position,
                rotation,
            } => resolve_sym_string(symbols, target_sym).map(|target| {
                AnimatorScriptAction::SetWarpTarget {
                    target,
                    position,
                    rotation,
                }
            }),
            AnimatorSymbolAction::ClearWarpTarget { target_sym } => {
                resolve_sym_string(symbols, target_sym)
                    .map(|target| AnimatorScriptAction::ClearWarpTarget { target })
            }
        };
        if let Some(action) = action {
            queue.push(AnimatorScriptCommand { entity, action });
        }
    }
}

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

/// Lock-free `Sync` cache of entity animator snapshots stored in [`crate::ExtensionReadRegistry`].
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

    /// Removes cached entries whose keys are absent from `sorted_active_bits` while preserving
    /// active entity `String` and `Vec` heap allocations across steady frames.
    pub fn retain_sorted_entities(&mut self, sorted_active_bits: &[u64]) {
        self.by_entity
            .retain(|bits, _| sorted_active_bits.binary_search(bits).is_ok());
    }

    /// Returns a cleared or newly inserted mutable snapshot buffer for `entity_bits`.
    pub fn entry_mut(&mut self, entity_bits: u64) -> &mut EntityAnimatorSnapshot {
        let entry = self.by_entity.entry(entity_bits).or_default();
        entry.clear();
        entry
    }

    /// Returns an existing mutable snapshot buffer for `entity_bits` without clearing `String`
    /// heap allocations so steady-frame updates overwrite parameter slots in-place.
    pub fn entry_reused_mut(&mut self, entity_bits: u64) -> &mut EntityAnimatorSnapshot {
        self.by_entity.entry(entity_bits).or_default()
    }

    /// Reads boolean parameter `param_name` on `entity_bits`, if bound.
    #[must_use]
    pub fn get_param_bool(&self, entity_bits: u64, param_name: &str) -> Option<bool> {
        self.by_entity
            .get(&entity_bits)?
            .bool_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    /// Reads integer parameter `param_name` on `entity_bits`, if bound.
    #[must_use]
    pub fn get_param_int(&self, entity_bits: u64, param_name: &str) -> Option<i32> {
        self.by_entity
            .get(&entity_bits)?
            .int_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    /// Reads float parameter `param_name` on `entity_bits`, if bound.
    #[must_use]
    pub fn get_param_float(&self, entity_bits: u64, param_name: &str) -> Option<f32> {
        self.by_entity
            .get(&entity_bits)?
            .float_params
            .iter()
            .find(|(n, _)| n == param_name)
            .map(|(_, v)| *v)
    }

    /// Reads latest evaluated scalar curve `curve_name` on `entity_bits`, if present.
    #[must_use]
    pub fn get_curve(&self, entity_bits: u64, curve_name: &str) -> Option<f32> {
        self.by_entity
            .get(&entity_bits)?
            .curves
            .iter()
            .find(|(n, _)| n == curve_name)
            .map(|(_, v)| *v)
    }

    /// Returns `true` when `entity_bits`'s `layer_id` currently rests in `state_name`.
    #[must_use]
    pub fn is_in_state(&self, entity_bits: u64, layer_id: u32, state_name: &str) -> bool {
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
        if value.is_finite()
            && !param_sym.is_invalid()
            && let Some(entity) = entity_from_bits(entity_bits)
        {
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
}
