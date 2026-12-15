// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side buffered command helpers for WASM animator parameter writes, montages, and warps.

use super::buffers::HostStateBuffer;
use ae_ecs::Entity;
use ae_scripting::{AnimatorSymbolAction, QueuedAnimatorCommand, SymbolId};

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

    /// Buffers an animator float parameter write from a WASM guest call, ignoring non-finite inputs.
    pub fn queue_anim_set_float(&mut self, entity_bits: u64, param_sym: u32, value: f32) {
        if value.is_finite()
            && param_sym != 0
            && let Some(entity) = Entity::from_bits(entity_bits)
        {
            self.push_ext_cmd(QueuedAnimatorCommand {
                entity,
                action: AnimatorSymbolAction::SetFloat {
                    param_sym: SymbolId(param_sym),
                    value,
                },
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
