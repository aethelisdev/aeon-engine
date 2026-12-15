// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests verifying sorted-`Vec` [`super::AnimatorReadCache`], [`super::AnimatorWriteShadow`]
//! same-tick effective duration & pause clamping, layer-collision isolation, and symbol remapping.

use super::cache::{
    AnimatorBlend1DSample, AnimatorReadCache, AnimatorStateDurationSource,
    AnimatorStateTimingSnapshot, LayerAnimatorStateSnapshot,
};
use super::commands::{
    AnimatorScriptAction, AnimatorScriptCommand, AnimatorSymbolAction, QueuedAnimatorCommand,
    animator_name_hash,
};
use super::shadow::{
    AnimatorWriteShadow, resolve_anim_clip_duration, resolve_anim_effective_duration,
    resolve_anim_is_paused,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};
use ae_ecs::Entity;

fn test_entity_bits() -> u64 {
    Entity::from_bits((1_u64 << 32) | 42)
        .expect("valid test entity")
        .to_bits()
        .get()
}

#[test]
fn test_write_shadow_effective_duration_layers_pause_and_clear() {
    let bits = test_entity_bits();
    let mut cache = AnimatorReadCache::new();
    let atk_hash = animator_name_hash("Attack");
    let mul_hash = animator_name_hash("SpeedMul");
    let blend_hash = animator_name_hash("Locomotion");
    let blend_param_hash = animator_name_hash("MoveSpeed");

    let mut timings = vec![
        // Layer 0 Attack: 2.0s clip, base_speed=1.0, modulated by "SpeedMul" (baseline 1.0).
        AnimatorStateTimingSnapshot {
            layer_id: 0,
            state_hash: atk_hash,
            base_speed: 1.0,
            speed_param: "SpeedMul".into(),
            speed_param_hash: mul_hash,
            duration_source: AnimatorStateDurationSource::Fixed(2.0),
        },
        // Layer 1 Attack (same name, distinct layer!): 6.0s clip without speed param.
        AnimatorStateTimingSnapshot {
            layer_id: 1,
            state_hash: atk_hash,
            base_speed: 1.5,
            speed_param: String::new(),
            speed_param_hash: 0,
            duration_source: AnimatorStateDurationSource::Fixed(6.0),
        },
        // BlendTree1D between 1.0s (at 0.0) and 3.0s (at 1.0).
        AnimatorStateTimingSnapshot {
            layer_id: 0,
            state_hash: blend_hash,
            base_speed: 1.0,
            speed_param: String::new(),
            speed_param_hash: 0,
            duration_source: AnimatorStateDurationSource::Blend1D {
                param_name: "MoveSpeed".into(),
                param_hash: blend_param_hash,
                points: vec![
                    AnimatorBlend1DSample {
                        threshold: 0.0,
                        duration_secs: 1.0,
                    },
                    AnimatorBlend1DSample {
                        threshold: 1.0,
                        duration_secs: 3.0,
                    },
                ],
            },
        },
    ];
    timings.sort_by_key(|t| (t.layer_id, t.state_hash));

    {
        let entry = cache.entry_mut(bits);
        entry.float_params = vec![("SpeedMul".into(), 1.0), ("MoveSpeed".into(), 0.0)];
        entry.layers.push(LayerAnimatorStateSnapshot {
            layer_id: 0,
            state_name: "Attack".into(),
            state_hash: atk_hash,
            ..LayerAnimatorStateSnapshot::default()
        });
        entry.state_timings = timings;
    }

    let mut shadow = AnimatorWriteShadow::new();
    // Baseline effective durations and pause state without shadow.
    assert_eq!(
        resolve_anim_is_paused(bits, 0, Some(&cache), Some(&shadow)),
        Some(false)
    );
    assert_eq!(
        resolve_anim_effective_duration(bits, 0, atk_hash, Some(&cache), Some(&shadow)),
        Some(2.0)
    );
    assert_eq!(
        resolve_anim_effective_duration(bits, 1, atk_hash, Some(&cache), Some(&shadow)),
        Some(4.0)
    );

    // Same-tick SpeedMul = 2.0 halves Layer 0 Attack effective duration while keeping raw clip 2.0s.
    shadow.record_float(bits, mul_hash, 2.0);
    assert_eq!(
        resolve_anim_clip_duration(bits, 0, atk_hash, Some(&cache), Some(&shadow)),
        Some(2.0)
    );
    assert_eq!(
        resolve_anim_effective_duration(bits, 0, atk_hash, Some(&cache), Some(&shadow)),
        Some(1.0)
    );
    // Layer 1 Attack stays isolated at 4.0s!
    assert_eq!(
        resolve_anim_effective_duration(bits, 1, atk_hash, Some(&cache), Some(&shadow)),
        Some(4.0)
    );

    // Same-tick BlendTree parameter override adjusts weighted clip duration live (0.5 -> 2.0s).
    shadow.record_float(bits, blend_param_hash, 0.5);
    assert_eq!(
        resolve_anim_clip_duration(bits, 0, blend_hash, Some(&cache), Some(&shadow)),
        Some(2.0)
    );

    // Negative speed flips sign safely via |speed|; near-zero speed returns 0.0 instead of Inf.
    shadow.record_speed(bits, -0.5);
    assert_eq!(
        resolve_anim_effective_duration(bits, 0, atk_hash, Some(&cache), Some(&shadow)),
        Some(2.0)
    );
    shadow.record_speed(bits, 0.0);
    assert_eq!(
        resolve_anim_effective_duration(bits, 0, atk_hash, Some(&cache), Some(&shadow)),
        Some(0.0)
    );
    assert_eq!(
        resolve_anim_is_paused(bits, 0, Some(&cache), Some(&shadow)),
        Some(true)
    );
    shadow.record_speed(bits, 1.0);
    shadow.record_float(bits, mul_hash, 0.0);
    assert_eq!(
        resolve_anim_is_paused(bits, 0, Some(&cache), Some(&shadow)),
        Some(true)
    );
    assert_eq!(
        resolve_anim_is_paused(bits + 1, 0, Some(&cache), Some(&shadow)),
        None
    );

    // Non-finite shadow writes are ignored safely; clearing resets to ReadCache baseline.
    shadow.record_float(bits, mul_hash, f32::NAN);
    shadow.record_speed(bits, f32::INFINITY);
    shadow.clear();
    assert!(shadow.is_empty());
    assert_eq!(
        resolve_anim_effective_duration(bits, 0, atk_hash, Some(&cache), Some(&shadow)),
        Some(2.0)
    );
    assert_eq!(
        resolve_anim_effective_duration(bits, 0, atk_hash + 999, Some(&cache), Some(&shadow)),
        None
    );
}

#[test]
fn test_read_cache_retain_and_queued_play_crossfade_symbol_resolution() {
    let e1 = Entity::from_bits((1_u64 << 32) | 10).expect("e1");
    let e2 = Entity::from_bits((1_u64 << 32) | 20).expect("e2");
    let mut cache = AnimatorReadCache::new();
    cache.entry_mut(e2.to_bits().get()).instance_speed = 2.0;
    cache.entry_mut(e1.to_bits().get()).instance_speed = 3.0;
    cache.retain_sorted_entities(&[e1.to_bits().get()]);
    assert!(cache.snapshot(e1.to_bits().get()).is_some());
    assert!(cache.snapshot(e2.to_bits().get()).is_none());

    let mut worker_syms = SymbolInterner::new();
    let local_jump = worker_syms.intern("Jump");
    let mut host_syms = SymbolInterner::new();
    let global_jump = host_syms.intern("Jump");

    let mut q_play = Box::new(QueuedAnimatorCommand {
        entity: e1,
        action: AnimatorSymbolAction::PlayState {
            layer_id: 0,
            state_hash: 0,
            state_sym: local_jump,
            normalized_time: 0.25,
        },
    });
    q_play.remap_symbols(&mut |sym| {
        if sym == local_jump {
            global_jump
        } else {
            SymbolId::INVALID
        }
    });
    let q_cf_by_hash = Box::new(QueuedAnimatorCommand {
        entity: e1,
        action: AnimatorSymbolAction::CrossfadeState {
            layer_id: 1,
            state_hash: animator_name_hash("Dash"),
            state_sym: SymbolId::INVALID,
            duration_secs: 0.15,
        },
    });
    let q_speed = Box::new(QueuedAnimatorCommand {
        entity: e1,
        action: AnimatorSymbolAction::SetSpeed { speed: -1.5 },
    });

    let mut ext_q = ExtensionCommandQueue::new();
    q_play.push_resolved(&host_syms, &mut ext_q);
    q_cf_by_hash.push_resolved(&host_syms, &mut ext_q);
    q_speed.push_resolved(&host_syms, &mut ext_q);

    let drained = ext_q.drain::<AnimatorScriptCommand>();
    assert_eq!(
        drained,
        vec![
            AnimatorScriptCommand {
                entity: e1,
                action: AnimatorScriptAction::PlayState {
                    layer_id: 0,
                    state_name: Some("Jump".into()),
                    state_hash: animator_name_hash("Jump"),
                    normalized_time: 0.25,
                },
            },
            AnimatorScriptCommand {
                entity: e1,
                action: AnimatorScriptAction::CrossfadeState {
                    layer_id: 1,
                    state_name: None,
                    state_hash: animator_name_hash("Dash"),
                    duration_secs: 0.15,
                },
            },
            AnimatorScriptCommand {
                entity: e1,
                action: AnimatorScriptAction::SetSpeed { speed: -1.5 },
            },
        ]
    );
}
