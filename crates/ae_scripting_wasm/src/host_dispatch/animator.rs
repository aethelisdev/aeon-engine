// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side buffered command helpers for WASM animator parameter writes, montages, and warps.

use super::buffers::HostStateBuffer;
use super::queries::HostQueryResult;
use crate::abi_contract::{read_guest_utf8, write_guest_bytes};
use ae_ecs::Entity;
use ae_scripting::{
    AnimatorReadCache, AnimatorSymbolAction, LayerAnimatorStateSnapshot, QueuedAnimatorCommand,
    ScriptReadView, SymbolId, animator_name_hash, resolve_anim_clip_duration,
    resolve_anim_effective_duration, resolve_anim_is_paused,
};

const MAX_ANIM_NAME_BYTES: usize = 512;

/// Synchronous WASM animator query/command envelopes routed cleanly through `HostStateBuffer`.
#[derive(Debug, Clone, Copy)]
pub enum HostAnimatorQuery {
    /// Zero-alloc clip duration lookup by `state_hash` (`-1.0` absent).
    ClipDurationByHash {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Deterministic state/clip hash (`animator_name_hash`).
        state_hash: u64,
    },
    /// Zero-alloc speed-scaled state duration lookup by `state_hash` (`0.0` paused, `-1.0` absent).
    StateEffectiveDurationByHash {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Deterministic state hash (`animator_name_hash`).
        state_hash: u64,
    },
    /// Named clip duration lookup reading `(name_ptr, name_len)` from guest memory (`-2.0` OOB).
    ClipDuration {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Guest UTF-8 name pointer.
        name_ptr: i32,
        /// Guest UTF-8 name byte length.
        name_len: i32,
    },
    /// Named effective duration lookup honoring `AnimatorWriteShadow` (`-2.0` OOB).
    StateEffectiveDuration {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Guest UTF-8 name pointer.
        name_ptr: i32,
        /// Guest UTF-8 name byte length.
        name_len: i32,
    },
    /// Reads active state hash on `layer_id` (`0` if absent).
    StateHash {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads incoming crossfade state hash on `layer_id` (`0` if not transitioning or absent).
    NextStateHash {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads completed loop wrap count on `layer_id` (`0` if absent).
    LoopCount {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads monotonic `loop_count + normalized_time` on `layer_id` (`0.0` if absent).
    TotalNormalizedTime {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads wrapped normalized playback time in `[0.0, 1.0)` (`0.0` if absent).
    NormalizedTime {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Reads crossfade blend progress in `[0.0, 1.0]` (`0.0` if not transitioning or absent).
    TransitionProgress {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Checks whether `layer_id` is currently crossfading (`1`/`0`/`-1` absent).
    IsTransitioning {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Checks whether `layer_id` effective speed is paused (`1`/`0`/`-1` absent).
    IsPaused {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Checks whether a non-looping clip on `layer_id` finished (`1`/`0`/`-1` absent).
    IsFinished {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
    },
    /// Writes active state name via `snprintf` (`-1` absent, `-2` OOB/invalid cap).
    StateName {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Guest destination byte buffer pointer.
        out_ptr: i32,
        /// Guest destination byte buffer capacity.
        out_cap: i32,
    },
    /// Writes incoming crossfade state name via `snprintf` (`-1` absent/idle, `-2` OOB/invalid cap).
    NextStateName {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Guest destination byte buffer pointer.
        out_ptr: i32,
        /// Guest destination byte buffer capacity.
        out_cap: i32,
    },
    /// Queues an immediate state playback jump (`1` queued, `0` invalid args, `-2` OOB/UTF-8).
    PlayState {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Guest UTF-8 state name pointer.
        name_ptr: i32,
        /// Guest UTF-8 state name byte length.
        name_len: i32,
        /// Starting normalized time (`>= 0.0` wrapped on non-loop or clamped cleanly).
        normalized_time: f32,
    },
    /// Queues a crossfade transition (`1` queued, `0` invalid args, `-2` OOB/UTF-8).
    CrossfadeState {
        /// Target entity bits.
        entity_bits: u64,
        /// Animator controller layer index.
        layer_id: u32,
        /// Guest UTF-8 target state name pointer.
        name_ptr: i32,
        /// Guest UTF-8 target state name byte length.
        name_len: i32,
        /// Blend duration in seconds (`>= 0.0`).
        duration_secs: f32,
    },
}

impl HostStateBuffer {
    /// Buffers an animator boolean parameter write from a WASM guest call.
    pub fn queue_anim_set_bool(&mut self, entity_bits: u64, param_sym: u32, value: bool) {
        if param_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetBool {
                    param_sym: SymbolId(param_sym),
                    value,
                },
            });
        }
    }

    /// Buffers an animator integer parameter write from a WASM guest call.
    pub fn queue_anim_set_int(&mut self, entity_bits: u64, param_sym: u32, value: i32) {
        if param_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetInt {
                    param_sym: SymbolId(param_sym),
                    value,
                },
            });
        }
    }

    /// Buffers an animator float parameter write from a WASM guest call, updating `animator_shadow`.
    pub fn queue_anim_set_float(&mut self, entity_bits: u64, param_sym: u32, value: f32) {
        if value.is_finite()
            && param_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            if let Some(name) = self.resolve_buffered_sym(SymbolId(param_sym)) {
                let hash = animator_name_hash(name);
                self.animator_shadow.record_float(entity_bits, hash, value);
            }
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetFloat {
                    param_sym: SymbolId(param_sym),
                    value,
                },
            });
        }
    }

    /// Buffers an animator global speed multiplier write and updates `animator_shadow`.
    pub fn queue_anim_set_speed(&mut self, entity_bits: u64, speed: f32) {
        if speed.is_finite()
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.animator_shadow.record_speed(entity_bits, speed);
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetSpeed { speed },
            });
        }
    }

    /// Buffers an animator trigger arm from a WASM guest call.
    pub fn queue_anim_set_trigger(&mut self, entity_bits: u64, param_sym: u32) {
        if param_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetTrigger {
                    param_sym: SymbolId(param_sym),
                },
            });
        }
    }

    /// Buffers an animator trigger reset from a WASM guest call.
    pub fn queue_anim_reset_trigger(&mut self, entity_bits: u64, param_sym: u32) {
        if param_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::ResetTrigger {
                    param_sym: SymbolId(param_sym),
                },
            });
        }
    }

    /// Buffers a montage play request from a WASM guest call.
    pub fn queue_montage_play(
        &mut self,
        entity_bits: u64,
        montage_sym: u32,
        section_sym: u32,
        play_rate: f32,
    ) {
        if montage_sym != 0
            && play_rate.is_finite()
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            let sec = if section_sym == 0 {
                SymbolId::INVALID
            } else {
                SymbolId(section_sym)
            };
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontagePlay {
                    montage_sym: SymbolId(montage_sym),
                    section_sym: sec,
                    play_rate: play_rate.max(0.0),
                },
            });
        }
    }

    /// Buffers an immediate montage section jump from a WASM guest call.
    pub fn queue_montage_jump(&mut self, entity_bits: u64, montage_sym: u32, section_sym: u32) {
        if montage_sym != 0
            && section_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontageJumpToSection {
                    montage_sym: SymbolId(montage_sym),
                    section_sym: SymbolId(section_sym),
                },
            });
        }
    }

    /// Buffers a montage next-section combo redirect from a WASM guest call.
    pub fn queue_montage_next(
        &mut self,
        entity_bits: u64,
        montage_sym: u32,
        from_sym: u32,
        next_sym: u32,
    ) {
        if montage_sym != 0
            && from_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            let next = if next_sym == 0 {
                SymbolId::INVALID
            } else {
                SymbolId(next_sym)
            };
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontageSetNextSection {
                    montage_sym: SymbolId(montage_sym),
                    from_sym: SymbolId(from_sym),
                    next_sym: next,
                },
            });
        }
    }

    /// Buffers stopping a montage with optional negative-meaning-default `blend_out`.
    pub fn queue_montage_stop(&mut self, entity_bits: u64, montage_sym: u32, blend_out: f32) {
        if montage_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            let blend = (blend_out.is_finite() && blend_out >= 0.0).then_some(blend_out);
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::MontageStop {
                    montage_sym: SymbolId(montage_sym),
                    blend_out: blend,
                },
            });
        }
    }

    /// Buffers setting a world-space `MotionWarping` target (`qx==qy==qz==qw==0.0` omits rotation).
    pub fn queue_anim_set_warp_target(
        &mut self,
        entity_bits: u64,
        target_sym: u32,
        position: [f32; 3],
        rotation: [f32; 4],
    ) {
        if target_sym == 0
            || !position.iter().all(|v| v.is_finite())
            || !rotation.iter().all(|v| v.is_finite())
        {
            return;
        }
        let Some(entity) = Entity::from_bits(entity_bits) else {
            return;
        };
        let has_rot = rotation.iter().any(|&v| v.abs() > 1e-6);
        self.push_ext_cmd(QueuedAnimatorCommand {
            entity,
            action: AnimatorSymbolAction::SetWarpTarget {
                target_sym: SymbolId(target_sym),
                position,
                rotation: has_rot.then_some(rotation),
            },
        });
    }

    /// Buffers removing a `MotionWarping` target channel from `entity_bits`.
    pub fn queue_anim_clear_warp_target(&mut self, entity_bits: u64, target_sym: u32) {
        if target_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::ClearWarpTarget {
                    target_sym: SymbolId(target_sym),
                },
            });
        }
    }
}

fn layer_state(
    cache: Option<&AnimatorReadCache>,
    entity_bits: u64,
    layer_id: u32,
) -> Option<&LayerAnimatorStateSnapshot> {
    Entity::from_bits(entity_bits)?;
    cache.and_then(|c| c.layer_state(entity_bits, layer_id))
}

fn write_snprintf_str(
    mem: &mut [u8],
    out_ptr: i32,
    out_cap: i32,
    text: Option<&str>,
) -> HostQueryResult {
    let Ok(cap) = usize::try_from(out_cap) else {
        return HostQueryResult::I32(-2);
    };
    let Ok(start) = usize::try_from(out_ptr) else {
        return HostQueryResult::I32(-2);
    };
    let Some(end) = start.checked_add(cap) else {
        return HostQueryResult::I32(-2);
    };
    if end > mem.len() {
        return HostQueryResult::I32(-2);
    }
    let Some(s) = text else {
        return HostQueryResult::I32(-1);
    };
    let bytes = s.as_bytes();
    let copy_len = bytes.len().min(cap);
    if copy_len > 0 && write_guest_bytes(mem, out_ptr, &bytes[..copy_len]).is_err() {
        return HostQueryResult::I32(-2);
    }
    HostQueryResult::I32(i32::try_from(bytes.len()).unwrap_or(i32::MAX))
}

fn resolve_named_duration(
    mem: &[u8],
    name_ptr: i32,
    name_len: i32,
    lookup: impl FnOnce(u64) -> f32,
) -> HostQueryResult {
    let Ok(name) = read_guest_utf8(mem, name_ptr, name_len, MAX_ANIM_NAME_BYTES) else {
        return HostQueryResult::F32(-2.0);
    };
    if name.is_empty() {
        return HostQueryResult::F32(-1.0);
    }
    HostQueryResult::F32(lookup(animator_name_hash(name)))
}

/// Executes a synchronous WASM animator query or named playback command against `read` & `host_buf`.
pub(super) fn resolve_wasm_animator_query(
    query: HostAnimatorQuery,
    mem: &mut [u8],
    read: &ScriptReadView<'_>,
    host_buf: &mut HostStateBuffer,
) -> HostQueryResult {
    let cache = read.extensions.and_then(|e| e.get::<AnimatorReadCache>());
    let sh = Some(&host_buf.animator_shadow);
    let snap = |bits: u64, lid: u32| layer_state(cache, bits, lid);

    match query {
        HostAnimatorQuery::ClipDurationByHash {
            entity_bits,
            layer_id,
            state_hash,
        } => HostQueryResult::F32(
            resolve_anim_clip_duration(entity_bits, layer_id, state_hash, cache, sh)
                .unwrap_or(-1.0),
        ),
        HostAnimatorQuery::StateEffectiveDurationByHash {
            entity_bits,
            layer_id,
            state_hash,
        } => HostQueryResult::F32(
            resolve_anim_effective_duration(entity_bits, layer_id, state_hash, cache, sh)
                .unwrap_or(-1.0),
        ),
        HostAnimatorQuery::ClipDuration {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
        } => resolve_named_duration(mem, name_ptr, name_len, |hash| {
            resolve_anim_clip_duration(entity_bits, layer_id, hash, cache, sh).unwrap_or(-1.0)
        }),
        HostAnimatorQuery::StateEffectiveDuration {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
        } => resolve_named_duration(mem, name_ptr, name_len, |hash| {
            resolve_anim_effective_duration(entity_bits, layer_id, hash, cache, sh).unwrap_or(-1.0)
        }),
        HostAnimatorQuery::StateHash {
            entity_bits,
            layer_id,
        } => HostQueryResult::U64(snap(entity_bits, layer_id).map_or(0, |s| s.state_hash)),
        HostAnimatorQuery::NextStateHash {
            entity_bits,
            layer_id,
        } => HostQueryResult::U64(
            snap(entity_bits, layer_id)
                .filter(|s| s.is_transitioning)
                .map_or(0, |s| s.next_state_hash),
        ),
        HostAnimatorQuery::LoopCount {
            entity_bits,
            layer_id,
        } => HostQueryResult::U32(snap(entity_bits, layer_id).map_or(0, |s| s.loop_count)),
        HostAnimatorQuery::TotalNormalizedTime {
            entity_bits,
            layer_id,
        } => HostQueryResult::F64(
            snap(entity_bits, layer_id).map_or(0.0, |s| s.total_normalized_time),
        ),
        HostAnimatorQuery::NormalizedTime {
            entity_bits,
            layer_id,
        } => HostQueryResult::F32(snap(entity_bits, layer_id).map_or(0.0, |s| s.normalized_time)),
        HostAnimatorQuery::TransitionProgress {
            entity_bits,
            layer_id,
        } => {
            HostQueryResult::F32(snap(entity_bits, layer_id).map_or(0.0, |s| s.transition_progress))
        }
        HostAnimatorQuery::IsTransitioning {
            entity_bits,
            layer_id,
        } => HostQueryResult::I32(
            snap(entity_bits, layer_id).map_or(-1, |s| i32::from(s.is_transitioning)),
        ),
        HostAnimatorQuery::IsPaused {
            entity_bits,
            layer_id,
        } => HostQueryResult::I32(
            resolve_anim_is_paused(entity_bits, layer_id, cache, sh).map_or(-1, i32::from),
        ),
        HostAnimatorQuery::IsFinished {
            entity_bits,
            layer_id,
        } => HostQueryResult::I32(
            snap(entity_bits, layer_id).map_or(-1, |s| i32::from(s.is_finished)),
        ),
        HostAnimatorQuery::StateName {
            entity_bits,
            layer_id,
            out_ptr,
            out_cap,
        } => {
            let text = snap(entity_bits, layer_id).map(|s| s.state_name.as_str());
            write_snprintf_str(mem, out_ptr, out_cap, text)
        }
        HostAnimatorQuery::NextStateName {
            entity_bits,
            layer_id,
            out_ptr,
            out_cap,
        } => {
            let text = snap(entity_bits, layer_id)
                .filter(|s| s.is_transitioning)
                .map(|s| s.next_state_name.as_str());
            write_snprintf_str(mem, out_ptr, out_cap, text)
        }
        HostAnimatorQuery::PlayState {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
            normalized_time,
        } => {
            let Ok(name) = read_guest_utf8(mem, name_ptr, name_len, MAX_ANIM_NAME_BYTES) else {
                return HostQueryResult::I32(-2);
            };
            let Some(entity) = Entity::from_bits(entity_bits) else {
                return HostQueryResult::I32(0);
            };
            if name.is_empty() || !normalized_time.is_finite() {
                return HostQueryResult::I32(0);
            }
            let sym = host_buf.intern_str(name);
            let hash = animator_name_hash(name);
            host_buf.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::PlayState {
                    layer_id,
                    state_hash: hash,
                    state_sym: sym,
                    normalized_time: normalized_time.clamp(0.0, 1.0),
                },
            });
            HostQueryResult::I32(1)
        }
        HostAnimatorQuery::CrossfadeState {
            entity_bits,
            layer_id,
            name_ptr,
            name_len,
            duration_secs,
        } => {
            let Ok(name) = read_guest_utf8(mem, name_ptr, name_len, MAX_ANIM_NAME_BYTES) else {
                return HostQueryResult::I32(-2);
            };
            let Some(entity) = Entity::from_bits(entity_bits) else {
                return HostQueryResult::I32(0);
            };
            if name.is_empty() || !duration_secs.is_finite() || duration_secs < 0.0 {
                return HostQueryResult::I32(0);
            }
            let sym = host_buf.intern_str(name);
            let hash = animator_name_hash(name);
            host_buf.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::CrossfadeState {
                    layer_id,
                    state_hash: hash,
                    state_sym: sym,
                    duration_secs,
                },
            });
            HostQueryResult::I32(1)
        }
    }
}
