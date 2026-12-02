// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests verifying `structural_revision()` instance-sync caching, `ScriptAttachment::parallel`
//! tracking, bit-for-bit deterministic `WorkerOutputShard` merging across shuffled worker
//! execution orders, and safe handling of malformed/boundary inputs.

use super::{
    InstanceSpanOutcome, ShardSignalOp, ShardTimerOp, WorkerOutputShard, merge_worker_shards,
};
use crate::backend::{BackendInstanceHandle, ScriptBackend};
use crate::host_bridge::{ScriptCommand, ScriptHostContext};
use crate::manager::{ScriptHostRuntime, ScriptManager};
use crate::scheduler::{HostSignal, ScriptScheduleKey};
use crate::symbols::{SHARD_LOCAL_SYMBOL_BIT, SymbolId, SymbolInterner};
use crate::types::{
    MAX_CUSTOM_CALL_PAYLOAD_BYTES, ScriptCustomCall, ScriptDebugShape, ScriptLifecyclePhase,
    ScriptLogEntry, ScriptLogLevel, ScriptPropertyDescriptor, ScriptRuntimeStatus,
    ScriptStateSnapshot,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptPropertyValue, ScriptStack};
use std::collections::{BTreeMap, HashMap};

struct NoopWasmBackend {
    next_id: u64,
}

impl NoopWasmBackend {
    fn new() -> Self {
        Self { next_id: 1 }
    }
}

impl ScriptBackend for NoopWasmBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Wasm
    }

    fn load_module(&mut self, _path: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn describe_properties(&mut self, _path: &str) -> Vec<ScriptPropertyDescriptor> {
        Vec::new()
    }

    fn instantiate(
        &mut self,
        _path: &str,
        _entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<BackendInstanceHandle, String> {
        let id = self.next_id;
        self.next_id += 1;
        Ok(BackendInstanceHandle(id))
    }

    fn apply_overrides(
        &mut self,
        _handle: BackendInstanceHandle,
        _overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn invoke_lifecycle(
        &mut self,
        _handle: BackendInstanceHandle,
        _phase: ScriptLifecyclePhase,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn invoke_timer(
        &mut self,
        _handle: BackendInstanceHandle,
        _timer_sym: SymbolId,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn invoke_signal(
        &mut self,
        _handle: BackendInstanceHandle,
        _signal: &HostSignal,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn invoke_collision(
        &mut self,
        _handle: BackendInstanceHandle,
        _other_entity_bits: u64,
        _normal: [f32; 3],
        _impulse: f32,
        _is_enter: bool,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn invoke_trigger(
        &mut self,
        _handle: BackendInstanceHandle,
        _other_entity_bits: u64,
        _is_enter: bool,
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Ok(())
    }

    fn invoke_custom_fn(
        &mut self,
        _handle: BackendInstanceHandle,
        _fn_name: &str,
        _payload: &[u8],
        _ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    fn export_fields(
        &mut self,
        _handle: BackendInstanceHandle,
        _symbols: &mut SymbolInterner,
    ) -> ScriptStateSnapshot {
        ScriptStateSnapshot::default()
    }

    fn import_fields(
        &mut self,
        _handle: BackendInstanceHandle,
        _snapshot: &ScriptStateSnapshot,
        _symbols: &SymbolInterner,
    ) {
    }

    fn destroy_instance(&mut self, _handle: BackendInstanceHandle) {}
}

#[test]
fn test_worker_output_shard_is_send_sync_and_preserves_capacity_on_clear() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<WorkerOutputShard>();
    assert_send_sync::<ShardTimerOp>();
    assert_send_sync::<ShardSignalOp>();

    let mut shard = WorkerOutputShard::new();
    let global = SymbolInterner::new();
    let sym = shard.intern_symbol(&global, "step_tick");
    assert!(sym.is_shard_local());

    let cursor = shard.begin_instance(
        ScriptScheduleKey {
            execution_order: 0,
            entity_bits: 77,
            stack_index: 0,
        },
        10,
    );
    shard.push_debug_shape(ScriptDebugShape::Line {
        start: [0.0, 0.0, 0.0],
        end: [1.0, 0.0, 0.0],
        color: [1.0, 1.0, 0.0],
    });
    shard.finish_instance(
        cursor,
        InstanceSpanOutcome {
            exec_us: 25,
            mark_started: true,
            fault_message: None,
            fault_script_path: None,
        },
    );
    assert_eq!(shard.span_count(), 1);
    let cap_before = shard.debug_shapes.capacity();
    assert!(cap_before >= 1);

    shard.clear();
    assert_eq!(shard.span_count(), 0);
    assert_eq!(shard.debug_shapes.capacity(), cap_before);
}

#[test]
fn test_structural_revision_cache_skips_unchanged_frames_and_tracks_parallel() {
    let mut world = World::new();
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(NoopWasmBackend::new()));

    let mut stack_a = ScriptStack::new();
    stack_a.push(ScriptAttachment::new(
        1,
        "Scripts/a.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let ent_a = world.spawn((stack_a,));

    let mut stack_b = ScriptStack::new();
    stack_b.push(
        ScriptAttachment::new(2, "Scripts/b.wasm", ScriptLanguageKind::Wasm).with_parallel(false),
    );
    let ent_b = world.spawn((stack_b,));

    let mut loader = |_path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> { Some(vec![1]) };

    assert_eq!(manager.sync_scan_count(), 0);
    manager.sync_instances(&world, &mut loader);
    assert_eq!(manager.sync_scan_count(), 1);

    // Repeated sync calls on unchanged World::structural_revision() perform ZERO ECS queries.
    for _ in 0..8 {
        manager.sync_instances(&world, &mut loader);
    }
    assert_eq!(manager.sync_scan_count(), 1);
    assert_eq!(
        manager.is_instance_parallel(ent_a.to_bits().get(), 1),
        Some(true)
    );
    assert_eq!(
        manager.is_instance_parallel(ent_b.to_bits().get(), 2),
        Some(false)
    );

    // Structural despawn bumps revision and prunes removed entity's instance automatically.
    world.despawn(ent_b).expect("despawn b");
    manager.sync_instances(&world, &mut loader);
    assert_eq!(manager.sync_scan_count(), 2);
    assert_eq!(manager.is_instance_parallel(ent_b.to_bits().get(), 2), None);

    // Explicit revision bump triggers clean rescan while keeping steady frames cached.
    world.bump_structural_revision();
    manager.sync_instances(&world, &mut loader);
    manager.sync_instances(&world, &mut loader);
    assert_eq!(manager.sync_scan_count(), 3);

    // Explicit manager invalidation (e.g. after in-place ScriptStack edit) triggers rescan once.
    manager.invalidate_instance_sync();
    manager.sync_instances(&world, &mut loader);
    manager.sync_instances(&world, &mut loader);
    assert_eq!(manager.sync_scan_count(), 4);
}

#[derive(Clone, Copy)]
enum TestInstanceKind {
    EarlyPlayer,
    FaultingUi,
    LateEnemy,
}

fn record_synthetic_instance(
    shard: &mut WorkerOutputShard,
    global_syms: &SymbolInterner,
    ent: Entity,
    att_id: u64,
    key: ScriptScheduleKey,
    kind: TestInstanceKind,
) {
    let cursor = shard.begin_instance(key, att_id);
    let e_bits = ent.to_bits().get();

    match kind {
        TestInstanceKind::EarlyPlayer => {
            let shared_clip = shard.intern_symbol(global_syms, "shared_audio");
            let novel_prefab = shard.intern_symbol(global_syms, "Prefabs/spark.aeprefab");
            let novel_timer = shard.intern_symbol(global_syms, "cooldown");
            let novel_prop = shard.intern_symbol(global_syms, "health");

            shard.push_command(ScriptCommand::Translate {
                entity: ent,
                delta: [1.0, 0.0, 0.0],
            });
            shard.push_command(ScriptCommand::SpawnPrefab {
                entity: ent,
                path_sym: novel_prefab,
                position: [2.0, 3.0, 4.0],
                rotation: None,
            });
            shard.push_command(ScriptCommand::PlayAudio {
                clip_sym: shared_clip,
                volume: 0.75,
                pitch: 1.0,
            });
            shard.push_timer_op(ShardTimerOp::Schedule {
                entity_bits: e_bits,
                attachment_id: att_id,
                timer_sym: novel_timer,
                delay_sec: 0.5,
                repeat: false,
            });
            shard.push_debug_shape(ScriptDebugShape::Line {
                start: [0.0, 0.0, 0.0],
                end: [0.0, 2.0, 0.0],
                color: [0.0, 1.0, 0.0],
            });
            shard.push_log(ScriptLogEntry {
                level: ScriptLogLevel::Info,
                entity_bits: e_bits,
                attachment_id: att_id,
                message: "early tick".to_owned(),
                source_file: Some("Scripts/player.rs".to_owned()),
                source_line: Some(42),
            });
            shard.push_live_export(novel_prop, ScriptPropertyValue::Float(98.5));
            shard.finish_instance(
                cursor,
                InstanceSpanOutcome {
                    exec_us: 120,
                    mark_started: true,
                    fault_message: None,
                    fault_script_path: None,
                },
            );
        }
        TestInstanceKind::FaultingUi => {
            let novel_fn = shard.intern_symbol(global_syms, "on_damage");
            assert!(shard.push_custom_call(ScriptCustomCall {
                target_entity_bits: e_bits,
                script_sym: SymbolId::INVALID,
                fn_sym: novel_fn,
                payload: vec![7, 8, 9],
            }));
            shard.finish_instance(
                cursor,
                InstanceSpanOutcome {
                    exec_us: 40,
                    mark_started: false,
                    fault_message: Some("oob guest access".to_owned()),
                    fault_script_path: Some("Scripts/hud.wasm".to_owned()),
                },
            );
        }
        TestInstanceKind::LateEnemy => {
            let novel_sig = shard.intern_symbol(global_syms, "enemy_alert");
            let novel_evt = shard.intern_symbol(global_syms, "alert_wave");
            shard.push_signal_op(ShardSignalOp::Subscribe {
                attachment_id: att_id,
                signal_sym: novel_sig,
            });
            shard.push_signal_op(ShardSignalOp::Push(HostSignal {
                sender_bits: e_bits,
                target_bits: None,
                signal_sym: novel_sig,
                payload: [1.0, 2.0, 3.0, 4.0],
            }));
            shard.push_command(ScriptCommand::EmitNamedEvent {
                event_sym: novel_evt,
                payload_f32: 5.0,
            });
            shard.push_debug_shape(ScriptDebugShape::Sphere {
                center: [5.0, 0.0, 5.0],
                radius: 2.5,
                color: [1.0, 0.2, 0.2],
            });
            shard.finish_instance(
                cursor,
                InstanceSpanOutcome {
                    exec_us: 85,
                    mark_started: true,
                    fault_message: None,
                    fault_script_path: None,
                },
            );
        }
    }
}

fn setup_three_instance_manager(
    world: &World,
) -> (ScriptManager, [Entity; 2], [ScriptScheduleKey; 3]) {
    let mut ents = world.query::<Entity>();
    let mut iter = ents.iter();
    let e1 = iter.next().expect("e1");
    let e2 = iter.next().expect("e2");
    drop(ents);

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(NoopWasmBackend::new()));
    let _shared = manager.symbols_mut().intern("shared_audio");
    let mut loader = |_p: &str, _l: ScriptLanguageKind| -> Option<Vec<u8>> { Some(vec![1]) };
    manager.sync_instances(world, &mut loader);

    let k1 = ScriptScheduleKey {
        execution_order: -10,
        entity_bits: e1.to_bits().get(),
        stack_index: 0,
    };
    let k2 = ScriptScheduleKey {
        execution_order: 0,
        entity_bits: e1.to_bits().get(),
        stack_index: 1,
    };
    let k3 = ScriptScheduleKey {
        execution_order: 0,
        entity_bits: e2.to_bits().get(),
        stack_index: 0,
    };
    assert!(k1 < k2 && k2 < k3);
    (manager, [e1, e2], [k1, k2, k3])
}

#[test]
fn test_worker_shard_merge_is_bit_exact_regardless_of_worker_completion_order() {
    let mut world = World::new();
    let mut s1 = ScriptStack::new();
    s1.push(ScriptAttachment {
        execution_order: -10,
        ..ScriptAttachment::new(101, "Scripts/player.wasm", ScriptLanguageKind::Wasm)
    });
    s1.push(ScriptAttachment {
        execution_order: 0,
        ..ScriptAttachment::new(102, "Scripts/hud.wasm", ScriptLanguageKind::Wasm)
    });
    let mut s2 = ScriptStack::new();
    s2.push(ScriptAttachment::new(
        201,
        "Scripts/enemy.wasm",
        ScriptLanguageKind::Wasm,
    ));
    world.spawn((s1,));
    world.spawn((s2,));

    let (mut seq_mgr, [e1, e2], [k1, k2, k3]) = setup_three_instance_manager(&world);
    let (mut par_mgr, _, _) = setup_three_instance_manager(&world);

    // Sequential reference shard in exact canonical order: [K1, K2, K3].
    let mut seq_shard = WorkerOutputShard::new();
    record_synthetic_instance(
        &mut seq_shard,
        seq_mgr.symbols(),
        e1,
        101,
        k1,
        TestInstanceKind::EarlyPlayer,
    );
    record_synthetic_instance(
        &mut seq_shard,
        seq_mgr.symbols(),
        e1,
        102,
        k2,
        TestInstanceKind::FaultingUi,
    );
    record_synthetic_instance(
        &mut seq_shard,
        seq_mgr.symbols(),
        e2,
        201,
        k3,
        TestInstanceKind::LateEnemy,
    );
    seq_mgr.merge_output_shards(core::slice::from_mut(&mut seq_shard));
    assert_eq!(seq_shard.span_count(), 0);

    // Shuffled parallel shards: Worker 0 runs [K3, K1] backwards, Worker 1 runs [K2].
    let mut shard_a = WorkerOutputShard::new();
    let mut shard_b = WorkerOutputShard::new();
    record_synthetic_instance(
        &mut shard_a,
        par_mgr.symbols(),
        e2,
        201,
        k3,
        TestInstanceKind::LateEnemy,
    );
    record_synthetic_instance(
        &mut shard_b,
        par_mgr.symbols(),
        e1,
        102,
        k2,
        TestInstanceKind::FaultingUi,
    );
    record_synthetic_instance(
        &mut shard_a,
        par_mgr.symbols(),
        e1,
        101,
        k1,
        TestInstanceKind::EarlyPlayer,
    );
    let mut par_shards = [shard_a, shard_b];
    par_mgr.merge_output_shards(&mut par_shards);

    // Bit-for-bit parity assertions across every host queue, interned symbol ID, timer, signal, log & fault.
    assert_eq!(
        seq_mgr.host_runtime().commands,
        par_mgr.host_runtime().commands
    );
    assert_eq!(
        seq_mgr.host_runtime().debug_shapes,
        par_mgr.host_runtime().debug_shapes
    );
    assert_eq!(seq_mgr.host_runtime().logs, par_mgr.host_runtime().logs);
    assert_eq!(
        seq_mgr.host_runtime().pending_calls,
        par_mgr.host_runtime().pending_calls
    );
    assert_eq!(
        seq_mgr.scheduler_mut().advance_timers(1.0),
        par_mgr.scheduler_mut().advance_timers(1.0)
    );
    assert_eq!(
        seq_mgr.scheduler_mut().drain_signals(),
        par_mgr.scheduler_mut().drain_signals()
    );
    assert_eq!(
        seq_mgr.get_cached_property(e1.to_bits().get(), "health"),
        Some(ScriptPropertyValue::Float(98.5))
    );
    assert_eq!(
        seq_mgr.get_cached_property(e1.to_bits().get(), "health"),
        par_mgr.get_cached_property(e1.to_bits().get(), "health")
    );
    assert_eq!(
        seq_mgr.status_of(e1.to_bits().get(), 101),
        Some(&ScriptRuntimeStatus::Running)
    );
    assert_eq!(
        par_mgr.status_of(e1.to_bits().get(), 102),
        Some(&ScriptRuntimeStatus::Faulted {
            message: "oob guest access".to_owned(),
            file: Some("Scripts/hud.wasm".to_owned()),
            line: None,
        })
    );
    assert_eq!(seq_mgr.symbols().len(), par_mgr.symbols().len());
    for raw in 1..=u32::try_from(seq_mgr.symbols().len()).expect("len") {
        let id = SymbolId(raw);
        assert_eq!(seq_mgr.symbols().resolve(id), par_mgr.symbols().resolve(id));
    }
}

#[test]
fn test_shard_negative_and_boundary_inputs_rejected_safely() {
    let mut shard = WorkerOutputShard::new();
    let global = SymbolInterner::new();

    // Empty / out-of-range shard symbol safeguards.
    assert_eq!(shard.intern_symbol(&global, ""), SymbolId::INVALID);
    assert_eq!(
        SymbolId::from_shard_local(SHARD_LOCAL_SYMBOL_BIT as usize),
        None
    );
    let rogue_local = SymbolId(SHARD_LOCAL_SYMBOL_BIT | 999);
    assert!(rogue_local.is_shard_local());
    assert_eq!(global.resolve(rogue_local), None);

    // Custom call validation rejects entity 0, INVALID fn, and > 64 KiB payload cleanly.
    let valid_fn = shard.intern_symbol(&global, "valid_fn");
    assert!(!shard.push_custom_call(ScriptCustomCall {
        target_entity_bits: 0,
        script_sym: SymbolId::INVALID,
        fn_sym: valid_fn,
        payload: vec![1],
    }));
    assert!(!shard.push_custom_call(ScriptCustomCall {
        target_entity_bits: 5,
        script_sym: SymbolId::INVALID,
        fn_sym: SymbolId::INVALID,
        payload: vec![1],
    }));
    assert!(!shard.push_custom_call(ScriptCustomCall {
        target_entity_bits: 5,
        script_sym: SymbolId::INVALID,
        fn_sym: valid_fn,
        payload: vec![0u8; MAX_CUSTOM_CALL_PAYLOAD_BYTES + 1],
    }));

    // Merging empty slice and corrupt rogue_local symbol never panics.
    let mut host = ScriptHostRuntime::default();
    let mut props = super::super::manager::state::LivePropertyStore::default();
    let mut instances = HashMap::new();
    let mut target = super::ShardMergeTarget {
        host: &mut host,
        property_cache: &mut props,
        instances: &mut instances,
    };
    merge_worker_shards(&mut [], &mut target);

    let cursor = shard.begin_instance(
        ScriptScheduleKey {
            execution_order: 0,
            entity_bits: 44,
            stack_index: 0,
        },
        1,
    );
    shard.push_command(ScriptCommand::PlayAudio {
        clip_sym: rogue_local,
        volume: 1.0,
        pitch: 1.0,
    });
    shard.finish_instance(
        cursor,
        InstanceSpanOutcome {
            exec_us: 1,
            mark_started: false,
            fault_message: None,
            fault_script_path: None,
        },
    );
    merge_worker_shards(core::slice::from_mut(&mut shard), &mut target);
    assert_eq!(
        target.host.commands,
        vec![ScriptCommand::PlayAudio {
            clip_sym: SymbolId::INVALID,
            volume: 1.0,
            pitch: 1.0,
        }]
    );
}