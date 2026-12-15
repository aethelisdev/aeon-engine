// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-threaded WASM determinism and negative fault-isolation verification for Faz 2D-2.
//!
//! Compares `1` worker thread vs `4` worker threads bit-for-bit across live WebAssembly
//! runtimes (`WasmiBackend` and `WasmtimeBackend`) under mixed Wavefront `execution_order`
//! tiers, intra-entity multi-script stacks, `parallel = false` main-thread scripts,
//! timers, broadcast signals, cross-script custom calls, spawns, debug shapes, and logs.

#[cfg(any(feature = "backend-wasmi", feature = "backend-wasmtime"))]
mod suite {
    use ae_core::events::DynamicEventBus;
    use ae_ecs::{Entity, World};
    use ae_plugin_api::{Position, ScriptAttachment, ScriptLanguageKind, ScriptStack, ScriptTag};
    use ae_scripting::{
        ScriptBackend, ScriptLogLevel, ScriptManager, ScriptRuntimeStatus, ScriptTickInputs,
    };

    #[cfg(feature = "backend-wasmi")]
    use ae_scripting_wasm::WasmiBackend;
    #[cfg(feature = "backend-wasmtime")]
    use ae_scripting_wasm::WasmtimeBackend;

    const WORKER_COUNT_ENTITY_CAP: usize = 16;

    #[derive(Debug, Clone, PartialEq)]
    struct SimulationTrace {
        initial_positions: Vec<[u32; 3]>,
        serial_positions: Vec<[u32; 3]>,
        custom_receiver_pos: [u32; 3],
        spawned_positions_sorted: Vec<[u32; 3]>,
        debug_line_bits: Vec<[u32; 3]>,
        log_entries: Vec<(u8, u64, String)>,
    }

    struct ModuleSet {
        worker_mover: Vec<u8>,
        worker_stack2: Vec<u8>,
        tier10_observer: Vec<u8>,
        serial_actor: Vec<u8>,
        custom_receiver: Vec<u8>,
    }

    fn parse_wat(src: &str) -> Vec<u8> {
        wat::parse_str(src).expect("valid WAT module")
    }

    fn build_module_set() -> ModuleSet {
        let worker_mover = parse_wat(
            r#"
            (module
                (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
                (import "aeon" "ae_subscribe_signal" (func $sub_sig (param i32)))
                (import "aeon" "ae_schedule_timer" (func $sched_timer (param i32 f32 i32)))
                (import "aeon" "ae_send_signal" (func $send_sig (param i64 i32 f32 f32 f32 f32)))
                (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
                (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
                (import "aeon" "ae_spawn_empty" (func $spawn_empty (result i64)))
                (import "aeon" "ae_get_position" (func $get_pos (param i64 i32) (result i32)))
                (import "aeon" "ae_debug_draw_line" (func $draw_line (param f32 f32 f32 f32 f32 f32 f32 f32 f32)))
                (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
                (memory (export "memory") 1)
                (data (i32.const 64) "pulse")
                (data (i32.const 80) "tick_timer")
                (data (i32.const 96) "upd")
                (data (i32.const 112) "w.rs")
                (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
                (func (export "ae_on_start") (param $ent i64)
                    (local $sig i32)
                    (local $tmr i32)
                    (local.set $sig (call $intern (i32.const 64) (i32.const 5)))
                    (call $sub_sig (local.get $sig))
                    (local.set $tmr (call $intern (i32.const 80) (i32.const 10)))
                    (call $sched_timer (local.get $tmr) (f32.const 0.015) (i32.const 0))
                )
                (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                    (local $spawned i64)
                    (local $px f32)
                    (drop (call $get_pos (local.get $ent) (i32.const 512)))
                    (local.set $px (f32.load (i32.const 512)))
                    (call $translate (local.get $ent) (f32.const 1.0) (f32.const 0.5) (f32.const 0.0))
                    (local.set $spawned (call $spawn_empty))
                    (call $set_pos
                        (local.get $spawned)
                        (f32.add (f32.const 100.0) (local.get $px))
                        (f32.const 2.0)
                        (local.get $dt))
                    (call $draw_line
                        (local.get $px) (f32.const 0.0) (f32.const 0.0)
                        (local.get $px) (f32.const 1.0) (f32.const 0.0)
                        (f32.const 0.25) (f32.const 0.75) (f32.const 1.0))
                    (call $log_at (i32.const 0) (i32.const 96) (i32.const 3) (i32.const 112) (i32.const 4) (i32.const 10))
                )
                (func (export "ae_on_timer") (param $ent i64) (param $timer_sym i32)
                    (local $sig i32)
                    (call $translate (local.get $ent) (f32.const 0.0) (f32.const 10.0) (f32.const 0.0))
                    (local.set $sig (call $intern (i32.const 64) (i32.const 5)))
                    (call $send_sig (i64.const 0) (local.get $sig) (f32.const 0.5) (f32.const 0.0) (f32.const 0.0) (f32.const 0.0))
                )
                (func (export "ae_on_signal")
                    (param $ent i64) (param $sender i64) (param $sig i32)
                    (param $p0 f32) (param $p1 f32) (param $p2 f32) (param $p3 f32)
                    (call $translate (local.get $ent) (f32.const 0.0) (f32.const 0.0) (local.get $p0))
                )
            )
            "#,
        );

        let worker_stack2 = parse_wat(
            r#"
            (module
                (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
                (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
                (memory (export "memory") 1)
                (data (i32.const 64) "stk2")
                (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                    (call $translate (local.get $ent) (f32.const 0.25) (f32.const 0.0) (f32.const 0.0))
                    (call $log_at (i32.const 0) (i32.const 64) (i32.const 4) (i32.const 0) (i32.const 0) (i32.const 0))
                )
            )
            "#,
        );

        let tier10_observer = parse_wat(
            r#"
            (module
                (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
                (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
                (import "aeon" "ae_debug_draw_line" (func $draw_line (param f32 f32 f32 f32 f32 f32 f32 f32 f32)))
                (memory (export "memory") 1)
                (data (i32.const 64) "tier10")
                (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                    (call $translate (local.get $ent) (f32.const 2.0) (f32.const 0.0) (f32.const 0.0))
                    (call $draw_line
                        (f32.const 9.0) (f32.const 9.0) (f32.const 9.0)
                        (f32.const 9.0) (f32.const 10.0) (f32.const 9.0)
                        (f32.const 1.0) (f32.const 1.0) (f32.const 0.0))
                    (call $log_at (i32.const 0) (i32.const 64) (i32.const 6) (i32.const 0) (i32.const 0) (i32.const 0))
                )
            )
            "#,
        );

        let serial_actor = parse_wat(
            r#"
            (module
                (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
                (import "aeon" "ae_find_by_tag" (func $find_tag (param i32 i32 i32) (result i32)))
                (import "aeon" "ae_call_script" (func $call_script (param i64 i32 i32 i32 i32) (result i32)))
                (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
                (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
                (memory (export "memory") 1)
                (data (i32.const 64) "CustomRx")
                (data (i32.const 80) "ping")
                (data (i32.const 96) "hello")
                (data (i32.const 112) "serial")
                (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                    (local $tag_sym i32)
                    (local $fn_sym i32)
                    (local $found i32)
                    (local $target i64)
                    (call $translate (local.get $ent) (f32.const 3.0) (f32.const 3.0) (f32.const 3.0))
                    (call $log_at (i32.const 0) (i32.const 112) (i32.const 6) (i32.const 0) (i32.const 0) (i32.const 0))
                    (local.set $tag_sym (call $intern (i32.const 64) (i32.const 8)))
                    (local.set $found (call $find_tag (local.get $tag_sym) (i32.const 256) (i32.const 4)))
                    (if (i32.gt_s (local.get $found) (i32.const 0))
                        (then
                            (local.set $target (i64.load (i32.const 256)))
                            (local.set $fn_sym (call $intern (i32.const 80) (i32.const 4)))
                            (drop (call $call_script (local.get $target) (i32.const 0) (local.get $fn_sym) (i32.const 96) (i32.const 5)))
                        )
                    )
                )
            )
            "#,
        );

        let custom_receiver = parse_wat(
            r#"
            (module
                (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
                (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
                (memory (export "memory") 1)
                (data (i32.const 64) "custom_ok")
                (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
                (func (export "ae_on_custom_call")
                    (param $ent i64) (param $fn_ptr i32) (param $fn_len i32) (param $pay_ptr i32) (param $pay_len i32)
                    (result i32)
                    (if (i32.eq (local.get $pay_len) (i32.const 5))
                        (then
                            (call $translate (local.get $ent) (f32.const 0.0) (f32.const 50.0) (f32.const 0.0))
                            (call $log_at (i32.const 0) (i32.const 64) (i32.const 9) (i32.const 0) (i32.const 0) (i32.const 0))
                        )
                    )
                    (i32.const 0)
                )
            )
            "#,
        );

        ModuleSet {
            worker_mover,
            worker_stack2,
            tier10_observer,
            serial_actor,
            custom_receiver,
        }
    }

    fn pos_bits(pos: Position) -> [u32; 3] {
        [pos.x.to_bits(), pos.y.to_bits(), pos.z.to_bits()]
    }

    fn make_attachment(
        id: u64,
        script_path: &str,
        execution_order: i32,
        parallel: bool,
    ) -> ScriptAttachment {
        let mut att = ScriptAttachment::new(id, script_path, ScriptLanguageKind::Wasm)
            .with_parallel(parallel);
        att.execution_order = execution_order;
        att
    }

    fn run_simulation(backend: Box<dyn ScriptBackend>, worker_count: usize) -> SimulationTrace {
        let modules = build_module_set();
        let mut manager = ScriptManager::new();
        manager.set_parallel_worker_count(Some(worker_count));
        manager.register_backend(backend);

        let mut world = World::new();
        let mut parallel_entities = Vec::with_capacity(WORKER_COUNT_ENTITY_CAP);
        for idx in 0..WORKER_COUNT_ENTITY_CAP {
            let mut stack = ScriptStack::new();
            stack.push(make_attachment(
                (idx as u64) + 1,
                "worker_mover.wasm",
                0,
                true,
            ));
            if idx % 4 == 0 {
                stack.push(make_attachment(
                    100 + (idx as u64),
                    "worker_stack2.wasm",
                    0,
                    true,
                ));
            }
            parallel_entities.push(world.spawn((stack, Position::new(idx as f32, 0.0, 0.0))));
        }

        let mut observer_entities = Vec::new();
        for idx in 0..2u64 {
            let mut stack = ScriptStack::new();
            stack.push(make_attachment(200 + idx, "tier10_observer.wasm", 10, true));
            observer_entities.push(world.spawn((stack, Position::zero())));
        }

        let mut serial_entities = Vec::new();
        for idx in 0..2u64 {
            let mut stack = ScriptStack::new();
            stack.push(make_attachment(300 + idx, "serial_actor.wasm", 5, false));
            serial_entities.push(world.spawn((stack, Position::zero())));
        }

        let mut receiver_stack = ScriptStack::new();
        receiver_stack.push(make_attachment(400, "custom_receiver.wasm", 20, false));
        let receiver_ent = world.spawn((
            receiver_stack,
            ScriptTag {
                tag: "CustomRx".to_owned(),
            },
            Position::zero(),
        ));

        let mut event_bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            match path {
                "worker_mover.wasm" => Some(modules.worker_mover.clone()),
                "worker_stack2.wasm" => Some(modules.worker_stack2.clone()),
                "tier10_observer.wasm" => Some(modules.tier10_observer.clone()),
                "serial_actor.wasm" => Some(modules.serial_actor.clone()),
                "custom_receiver.wasm" => Some(modules.custom_receiver.clone()),
                _ => None,
            }
        };

        let mut all_logs = Vec::new();
        let mut last_lines = Vec::new();
        for frame in 0..3 {
            manager.step_variable_frame(
                &mut ScriptTickInputs {
                    world: &mut world,
                    physics: None,
                    input: None,
                    event_bus: &mut event_bus,
                    platform: None,
                },
                &mut loader,
                0.01,
            );
            for entry in manager.drain_logs() {
                let level = match entry.level {
                    ScriptLogLevel::Info => 0,
                    ScriptLogLevel::Warn => 1,
                    ScriptLogLevel::Error => 2,
                };
                all_logs.push((level, entry.attachment_id, entry.message));
            }
            if frame == 2 {
                last_lines = manager
                    .take_debug_line_vertices()
                    .into_iter()
                    .map(|v| {
                        [
                            v.position[0].to_bits(),
                            v.position[1].to_bits(),
                            v.position[2].to_bits(),
                        ]
                    })
                    .collect();
            } else {
                let _ = manager.take_debug_line_vertices();
            }
        }

        for (idx, &ent) in parallel_entities.iter().enumerate() {
            assert_eq!(
                manager.status_of(ent.to_bits().get(), (idx as u64) + 1),
                Some(&ScriptRuntimeStatus::Running)
            );
        }

        let initial_positions: Vec<[u32; 3]> = parallel_entities
            .iter()
            .chain(observer_entities.iter())
            .map(|&e| pos_bits(world.get_copied::<Position>(e).expect("entity pos")))
            .collect();

        let serial_positions: Vec<[u32; 3]> = serial_entities
            .iter()
            .map(|&e| pos_bits(world.get_copied::<Position>(e).expect("serial pos")))
            .collect();

        let custom_receiver_pos =
            pos_bits(world.get_copied::<Position>(receiver_ent).expect("rx pos"));

        let mut known_entities: Vec<Entity> = Vec::new();
        known_entities.extend(parallel_entities);
        known_entities.extend(observer_entities);
        known_entities.extend(serial_entities);
        known_entities.push(receiver_ent);

        let mut spawned_positions_sorted = Vec::new();
        for (entity, pos) in world.query::<(Entity, &Position)>().iter() {
            if !known_entities.contains(&entity) {
                spawned_positions_sorted.push(pos_bits(*pos));
            }
        }
        spawned_positions_sorted.sort_unstable();

        SimulationTrace {
            initial_positions,
            serial_positions,
            custom_receiver_pos,
            spawned_positions_sorted,
            debug_line_bits: last_lines,
            log_entries: all_logs,
        }
    }

    fn run_fault_isolation(backend: Box<dyn ScriptBackend>, worker_count: usize) -> Vec<bool> {
        let healthy_wasm = parse_wat(
            r#"
            (module
                (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
                (memory (export "memory") 1)
                (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                    (call $translate (local.get $ent) (f32.const 1.5) (f32.const 0.0) (f32.const 0.0))
                )
            )
            "#,
        );
        let loop_trap_wasm = parse_wat(
            r#"
            (module
                (memory (export "memory") 1)
                (func (export "ae_on_update") (param i64 f32)
                    (loop $l (br $l))
                )
            )
            "#,
        );
        let oob_trap_wasm = parse_wat(
            r#"
            (module
                (memory (export "memory") 1)
                (func (export "ae_on_update") (param i64 f32)
                    (i32.store (i32.const 2097152) (i32.const 1))
                )
            )
            "#,
        );

        let mut manager = ScriptManager::new();
        manager.set_parallel_worker_count(Some(worker_count));
        assert_eq!(manager.resolved_worker_count(8), worker_count.clamp(1, 8));
        manager.register_backend(backend);

        let mut world = World::new();
        let mut entries = Vec::new();
        for idx in 0..8u64 {
            let path = match idx {
                2 => "loop_trap.wasm",
                5 => "oob_trap.wasm",
                _ => "healthy.wasm",
            };
            let mut stack = ScriptStack::new();
            stack.push(
                ScriptAttachment::new(idx + 1, path, ScriptLanguageKind::Wasm).with_parallel(true),
            );
            entries.push((idx + 1, world.spawn((stack, Position::zero()))));
        }

        let mut event_bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            match path {
                "healthy.wasm" => Some(healthy_wasm.clone()),
                "loop_trap.wasm" => Some(loop_trap_wasm.clone()),
                "oob_trap.wasm" => Some(oob_trap_wasm.clone()),
                _ => None,
            }
        };

        manager.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut event_bus,
                platform: None,
            },
            &mut loader,
            0.016,
        );

        for &(att_id, entity) in &entries {
            let status = manager.status_of(entity.to_bits().get(), att_id);
            let pos = world.get_copied::<Position>(entity).expect("pos");
            if att_id == 3 || att_id == 6 {
                assert!(
                    matches!(status, Some(ScriptRuntimeStatus::Faulted { .. })),
                    "trapped attachment {att_id} must transition cleanly to Faulted"
                );
                assert_eq!(pos, Position::zero());
            } else {
                assert_eq!(status, Some(&ScriptRuntimeStatus::Running));
                assert_eq!(pos, Position::new(1.5, 0.0, 0.0));
            }
        }

        entries
            .iter()
            .map(|&(att_id, entity)| {
                matches!(
                    manager.status_of(entity.to_bits().get(), att_id),
                    Some(ScriptRuntimeStatus::Faulted { .. })
                )
            })
            .collect()
    }

    #[cfg(feature = "backend-wasmi")]
    #[test]
    fn test_wasmi_4thread_vs_1thread_wavefront_bit_exact_determinism() {
        let trace_1 = run_simulation(Box::<WasmiBackend>::default(), 1);
        let trace_4 = run_simulation(Box::<WasmiBackend>::default(), 4);
        assert_eq!(trace_1, trace_4);

        // Verify all multi-phase side effects actually occurred cleanly:
        // - 3 update frames * (1.0 x, 0.5 y)
        // - 1 timer firing at frame 1 (10.0 y)
        // - 16 broadcast signals delivered at frame 2 (16 * 0.5 z = 8.0 z)
        // - idx 0 also has worker_stack2 adding 3 * 0.25 x = 0.75 x
        assert_eq!(
            trace_4.initial_positions[0],
            pos_bits(Position::new(3.75, 11.5, 8.0))
        );
        assert_eq!(
            trace_4.initial_positions[1],
            pos_bits(Position::new(4.0, 11.5, 8.0))
        );
        // 3 frames * 16 parallel entities spawned empty entities.
        assert_eq!(trace_4.spawned_positions_sorted.len(), 48);
        // 2 serial actors + custom receiver call ran 3 frames cleanly.
        assert_eq!(
            trace_4.serial_positions[0],
            pos_bits(Position::new(9.0, 9.0, 9.0))
        );
        assert_eq!(
            trace_4.custom_receiver_pos,
            pos_bits(Position::new(0.0, 300.0, 0.0))
        );
        // Tier 10 observer logs must follow tier 0 worker logs cleanly per frame.
        let frame0_tier10_idx = trace_4
            .log_entries
            .iter()
            .position(|(_, _, msg)| msg == "tier10")
            .expect("tier10 log");
        assert!(frame0_tier10_idx >= 20);
    }

    #[cfg(feature = "backend-wasmi")]
    #[test]
    fn test_wasmi_worker_fault_isolation_and_zero_worker_clamp() {
        let mut manager = ScriptManager::new();
        manager.set_parallel_worker_count(Some(0));
        assert_eq!(manager.resolved_worker_count(16), 1);

        let faults_1 = run_fault_isolation(Box::<WasmiBackend>::default(), 1);
        let faults_4 = run_fault_isolation(Box::<WasmiBackend>::default(), 4);
        assert_eq!(faults_1, faults_4);
        assert_eq!(
            faults_4,
            vec![false, false, true, false, false, true, false, false]
        );
    }

    #[cfg(feature = "backend-wasmtime")]
    #[test]
    fn test_wasmtime_4thread_vs_1thread_wavefront_bit_exact_determinism() {
        let trace_1 = run_simulation(Box::<WasmtimeBackend>::default(), 1);
        let trace_4 = run_simulation(Box::<WasmtimeBackend>::default(), 4);
        assert_eq!(trace_1, trace_4);

        let faults_1 = run_fault_isolation(Box::<WasmtimeBackend>::default(), 1);
        let faults_4 = run_fault_isolation(Box::<WasmtimeBackend>::default(), 4);
        assert_eq!(faults_1, faults_4);
    }

    #[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
    #[test]
    fn test_wasmi_4thread_equals_wasmtime_4thread_bit_exact() {
        let wasmi_4 = run_simulation(Box::<WasmiBackend>::default(), 4);
        let wasmtime_4 = run_simulation(Box::<WasmtimeBackend>::default(), 4);
        assert_eq!(wasmi_4, wasmtime_4);
    }
}
