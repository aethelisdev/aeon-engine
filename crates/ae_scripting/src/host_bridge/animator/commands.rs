// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Symbol-interned and resolved command descriptors, Step-6 hook events, and deterministic state
//! name hashing shared between scripting backends and the animation pipeline.

use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};
use ae_ecs::Entity;

/// Canonical 64-bit FNV-1a state/parameter name hash matching `ae_animator::stable_guid_from_bytes`.
///
/// Guarantees identical non-zero `u64` digests between authoring controllers, Rhai strings, and
/// WebAssembly `_by_hash` hot-loop entry points.
#[must_use]
pub const fn animator_name_hash(name: &str) -> u64 {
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
    /// Sets the global animator playback speed multiplier (`0.0` pauses, `< 0.0` reverses).
    SetSpeed {
        /// Global speed multiplier.
        speed: f32,
    },
    /// Immediately switches `layer_id` to the named or hashed state at `normalized_time`.
    PlayState {
        /// Target layer slot ID.
        layer_id: u32,
        /// Optional precomputed 64-bit state hash (`0` when `state_sym` supplies name).
        state_hash: u64,
        /// Optional interned state name symbol (`SymbolId::INVALID` for by-hash calls).
        state_sym: SymbolId,
        /// Starting normalized playback position (`[0.0, 1.0]`).
        normalized_time: f32,
    },
    /// Smoothly crossfades `layer_id` into the named or hashed state over `duration_secs`.
    CrossfadeState {
        /// Target layer slot ID.
        layer_id: u32,
        /// Optional precomputed 64-bit state hash (`0` when `state_sym` supplies name).
        state_hash: u64,
        /// Optional interned state name symbol (`SymbolId::INVALID` for by-hash calls).
        state_sym: SymbolId,
        /// Crossfade blend duration in seconds (`>= 0.0`).
        duration_secs: f32,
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

fn resolve_state_target(
    symbols: &SymbolInterner,
    state_hash: u64,
    state_sym: SymbolId,
) -> Option<(Option<String>, u64)> {
    let state_name = resolve_sym_string(symbols, state_sym);
    let resolved_hash = if state_hash != 0 {
        state_hash
    } else if let Some(ref name) = state_name {
        animator_name_hash(name)
    } else {
        return None;
    };
    Some((state_name, resolved_hash))
}

impl ExtensionCommand for QueuedAnimatorCommand {
    fn remap_symbols(&mut self, resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {
        match &mut self.action {
            AnimatorSymbolAction::SetBool { param_sym, .. }
            | AnimatorSymbolAction::SetInt { param_sym, .. }
            | AnimatorSymbolAction::SetFloat { param_sym, .. }
            | AnimatorSymbolAction::SetTrigger { param_sym }
            | AnimatorSymbolAction::ResetTrigger { param_sym }
            | AnimatorSymbolAction::PlayState {
                state_sym: param_sym,
                ..
            }
            | AnimatorSymbolAction::CrossfadeState {
                state_sym: param_sym,
                ..
            }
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
            AnimatorSymbolAction::SetSpeed { .. } => {}
            AnimatorSymbolAction::MontagePlay {
                montage_sym,
                section_sym,
                ..
            } => {
                remap_opt(montage_sym, resolve);
                remap_opt(section_sym, resolve);
            }
            AnimatorSymbolAction::MontageJumpToSection {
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
            AnimatorSymbolAction::SetSpeed { speed } => {
                Some(AnimatorScriptAction::SetSpeed { speed })
            }
            AnimatorSymbolAction::PlayState {
                layer_id,
                state_hash,
                state_sym,
                normalized_time,
            } => resolve_state_target(symbols, state_hash, state_sym).map(
                |(state_name, resolved_hash)| AnimatorScriptAction::PlayState {
                    layer_id,
                    state_name,
                    state_hash: resolved_hash,
                    normalized_time,
                },
            ),
            AnimatorSymbolAction::CrossfadeState {
                layer_id,
                state_hash,
                state_sym,
                duration_secs,
            } => resolve_state_target(symbols, state_hash, state_sym).map(
                |(state_name, resolved_hash)| AnimatorScriptAction::CrossfadeState {
                    layer_id,
                    state_name,
                    state_hash: resolved_hash,
                    duration_secs,
                },
            ),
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
    /// Specific parameter, montage, state playback, or warp target operation to apply prior to evaluation.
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
    /// Sets the global animator playback speed multiplier.
    SetSpeed {
        /// Global speed multiplier (`0.0` pauses, `< 0.0` reverses).
        speed: f32,
    },
    /// Immediately plays a named or hashed state on `layer_id` from `normalized_time`.
    PlayState {
        /// Target controller layer index.
        layer_id: u32,
        /// Optional diagnostic state name for missing-state warnings.
        state_name: Option<String>,
        /// Canonical FNV-1a state name hash.
        state_hash: u64,
        /// Target normalized start timestamp (`[0.0, 1.0]`).
        normalized_time: f32,
    },
    /// Crossfades `layer_id` into a named or hashed state over `duration_secs`.
    CrossfadeState {
        /// Target controller layer index.
        layer_id: u32,
        /// Optional diagnostic state name for missing-state warnings.
        state_name: Option<String>,
        /// Canonical FNV-1a state name hash.
        state_hash: u64,
        /// Transition blend duration in seconds (`>= 0.0`).
        duration_secs: f32,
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
