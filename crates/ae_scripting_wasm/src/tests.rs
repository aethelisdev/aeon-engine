// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive WebAssembly bytecode/WAT runtime integration tests for `ae_scripting_wasm`.
//!
//! Verifies zero-ABI `FrameContextSlab` injection, `ae_batch_get_transforms`/`ae_batch_set_transforms`,
//! synchronous world queries via resumable host traps, same-frame deferred spawns, cross-script
//! calls, wire property/snapshot codecs, `"name"` custom section parsing, fuel/memory traps,
//! and hot-reload module preservation on compile failures.

use crate::abi_contract::{
    decode_property_descriptors, decode_state_snapshot, encode_state_snapshot,
};
use crate::types::{BatchTransformEntry, BatchVelocityEntry, FrameContextSlab, WasmRaycastHit};
use crate::wasm_sections::WasmDebugNames;
use ae_plugin_api::{EntityGuid, ScriptPropertyValue};
use ae_scripting::{ScriptStateSnapshot, SymbolInterner};

#[test]
fn test_c_abi_struct_layouts_and_wire_codecs() {
    assert_eq!(core::mem::size_of::<FrameContextSlab>(), 48);
    assert_eq!(core::mem::align_of::<FrameContextSlab>(), 8);
    assert_eq!(core::mem::size_of::<BatchTransformEntry>(), 48);
    assert_eq!(core::mem::align_of::<BatchTransformEntry>(), 8);
    assert_eq!(core::mem::size_of::<BatchVelocityEntry>(), 24);
    assert_eq!(core::mem::align_of::<BatchVelocityEntry>(), 8);
    assert_eq!(core::mem::size_of::<WasmRaycastHit>(), 40);
    assert_eq!(core::mem::align_of::<WasmRaycastHit>(), 8);

    // State snapshot roundtrip with all supported ScriptPropertyValue variants including 128-bit GUID + Enum.
    let mut interner = SymbolInterner::new();
    let mut snap = ScriptStateSnapshot::new();
    let s_hp = interner.intern("hp");
    let s_guid = interner.intern("target_guid");
    let s_mode = interner.intern("ai_mode");
    snap.insert(s_hp, ScriptPropertyValue::Int(42));
    snap.insert(
        s_guid,
        ScriptPropertyValue::EntityGuid(EntityGuid::from_raw(
            0x11223344_55667788_99AABBCC_DDEEFF00,
        )),
    );
    snap.insert(s_mode, ScriptPropertyValue::Enum { selected: 2 });

    let encoded = encode_state_snapshot(&snap, &interner);
    let mut out_interner = SymbolInterner::new();
    let decoded = decode_state_snapshot(&encoded, &mut out_interner).expect("valid wire snapshot");
    assert_eq!(
        decoded.get_matching(out_interner.intern("hp"), &ScriptPropertyValue::Int(0)),
        Some(&ScriptPropertyValue::Int(42))
    );
    assert_eq!(
        decoded.get_matching(
            out_interner.intern("target_guid"),
            &ScriptPropertyValue::EntityGuid(EntityGuid::NIL)
        ),
        Some(&ScriptPropertyValue::EntityGuid(EntityGuid::from_raw(
            0x11223344_55667788_99AABBCC_DDEEFF00
        )))
    );
    assert_eq!(
        decoded.get_matching(
            out_interner.intern("ai_mode"),
            &ScriptPropertyValue::Enum { selected: 0 }
        ),
        Some(&ScriptPropertyValue::Enum { selected: 2 })
    );

    // Negative boundary: truncated wire input returns None cleanly without panicking.
    assert!(decode_state_snapshot(&encoded[..3], &mut out_interner).is_none());
    assert!(decode_property_descriptors(&[5, 0, 0, 0, 1]).is_empty());
}

#[test]
fn test_wasm_custom_name_section_parser_and_malformed_inputs() {
    // Hand-constructed valid Wasm header + custom section "name" (module="enemy_ai", func 0="chase").
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    let mut custom_payload = Vec::new();
    custom_payload.push(4); // name len = 4
    custom_payload.extend_from_slice(b"name");
    // Subsection 0: module name "enemy_ai"
    custom_payload.push(0);
    custom_payload.push(9); // 1 len + 8 bytes
    custom_payload.push(8);
    custom_payload.extend_from_slice(b"enemy_ai");
    // Subsection 1: function names (1 entry: idx 0 -> "chase")
    custom_payload.push(1);
    custom_payload.push(8); // count(1) + idx(0) + len(5) + "chase"(5)
    custom_payload.push(1);
    custom_payload.push(0);
    custom_payload.push(5);
    custom_payload.extend_from_slice(b"chase");

    wasm.push(0); // custom section id
    wasm.push(custom_payload.len() as u8);
    wasm.extend_from_slice(&custom_payload);

    let parsed = WasmDebugNames::parse(&wasm);
    assert_eq!(parsed.module_name.as_deref(), Some("enemy_ai"));
    assert_eq!(parsed.function_name(0), Some("chase"));
    let frames = parsed.resolve_trace_or_fallback("ae_on_update", "trap at func0");
    assert_eq!(frames, vec!["chase (#0)"]);

    // Negative boundary: truncated and non-Wasm bytes yield empty metadata cleanly.
    assert_eq!(
        WasmDebugNames::parse(b"NOT_WASM"),
        WasmDebugNames::default()
    );
    assert_eq!(WasmDebugNames::parse(&wasm[..12]).function_name(0), None);
}

#[cfg(feature = "backend-wasmi")]
mod wasmi_tests {
    use crate::types::WasmSandboxLimits;
    use crate::wasmi_backend::WasmiBackend;
    use ae_core::events::{CollisionEnter, DynamicEventBus, TriggerEnter};
    use ae_ecs::{Entity, World};
    use ae_input::{ElementState, InputManager, KeyCode};
    use ae_light::Light;
    use ae_plugin_api::{
        CameraRig, Position, Rotation, Scale, ScriptAttachment, ScriptLanguageKind,
        ScriptPropertyValue, ScriptStack, ScriptTag, Velocity,
    };
    use ae_scripting::{
        ScriptBackend, ScriptManager, ScriptPropertyKind, ScriptRuntimeStatus, ScriptTickInputs,
    };

    fn parse_wat(src: &str) -> Vec<u8> {
        wat::parse_str(src).expect("valid WAT test module")
    }

    #[test]
    fn test_frame_context_slab_zero_abi_read_and_batch_transforms() {
        let wat_src = r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_frame_context_ptr") (result i32) (i32.const 256))
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (local $move_x f32)
                (local $slab_dt f32)
                (local $mouse_x f32)
                (local.set $slab_dt (f32.load (i32.const 256)))
                (local.set $move_x (f32.load (i32.const 280)))
                (local.set $mouse_x (f32.load (i32.const 296)))
                (call $set_pos
                    (local.get $ent)
                    (f32.mul (local.get $move_x) (f32.const 10.0))
                    (f32.mul (local.get $slab_dt) (f32.const 60.0))
                    (local.get $mouse_x))
            )
        )
    "#;
        let wasm = parse_wat(wat_src);
        let mut manager = ScriptManager::new();
        manager.register_backend(Box::new(WasmiBackend::new()));

        let mut world = World::new();
        let mut stack = ScriptStack::new();
        stack.push(ScriptAttachment::new(
            1,
            "Scripts/mover.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let actor = world.spawn((stack, Position::zero()));

        let mut input = InputManager::new();
        input.process_key_event(KeyCode::KeyD, ElementState::Pressed);
        input.add_mouse_delta(3.5, 0.0);

        let mut event_bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            (path == "Scripts/mover.wasm").then(|| wasm.clone())
        };

        manager.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: Some(&input),
                event_bus: &mut event_bus,
                platform: None,
            },
            &mut loader,
            1.0 / 60.0,
        );

        let pos = world.get_copied::<Position>(actor).expect("actor position");
        assert!(
            (pos.x - 10.0).abs() < 1e-4,
            "expected MoveRight=1.0 * 10, got {}",
            pos.x
        );
        assert!(
            (pos.y - 1.0).abs() < 1e-4,
            "expected dt*60=1.0, got {}",
            pos.y
        );
        assert!(
            (pos.z - 3.5).abs() < 1e-4,
            "expected mouse_delta=3.5, got {}",
            pos.z
        );
    }

    #[test]
    fn test_batch_transform_tag_query_spawn_custom_call_and_logs() {
        // Caller finds entities with tag "Target", reads batch transforms into 600, updates pos.x += 5.0,
        // spawns an empty entity + moves it same frame, calls custom fn on target with "hi",
        // reads light + camera FOV, and emits caller-tracked ae_log_at!
        let caller_wat = r#"
        (module
            (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
            (import "aeon" "ae_find_by_tag" (func $find_tag (param i32 i32 i32) (result i32)))
            (import "aeon" "ae_batch_get_transforms" (func $batch_get (param i32 i32 i32) (result i32)))
            (import "aeon" "ae_batch_set_transforms" (func $batch_set (param i32 i32) (result i32)))
            (import "aeon" "ae_spawn_empty" (func $spawn_empty (result i64)))
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (import "aeon" "ae_get_light_params" (func $get_light (param i64 i32) (result i32)))
            (import "aeon" "ae_get_camera_fov" (func $get_fov (param i64) (result f32)))
            (import "aeon" "ae_call_script" (func $call_script (param i64 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "Target")
            (data (i32.const 80) "ping")
            (data (i32.const 96) "hello")
            (data (i32.const 112) "caller.rs")
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (local $tag_sym i32)
                (local $fn_sym i32)
                (local $target i64)
                (local $spawned i64)
                (local.set $tag_sym (call $intern (i32.const 64) (i32.const 6)))
                ;; Find tagged entity into 512..520
                (if (i32.eq (call $find_tag (local.get $tag_sym) (i32.const 512) (i32.const 4)) (i32.const 1))
                    (then
                        (local.set $target (i64.load (i32.const 512)))
                        ;; Put invalid entity bits in second slot (520) -> batch_get must still write both & return 1 live
                        (i64.store (i32.const 520) (i64.const 999999))
                        (if (i32.eq (call $batch_get (i32.const 512) (i32.const 600) (i32.const 2)) (i32.const 1))
                            (then
                                ;; entry[0].pos.x += 5.0
                                (f32.store (i32.const 608)
                                    (f32.add (f32.load (i32.const 608)) (f32.const 5.0)))
                                (drop (call $batch_set (i32.const 600) (i32.const 2)))
                            )
                        )
                        ;; Query light params into 700..716 & FOV -> spawn empty at (fov, intensity, 0)
                        (drop (call $get_light (local.get $target) (i32.const 700)))
                        (local.set $spawned (call $spawn_empty))
                        (call $set_pos
                            (local.get $spawned)
                            (call $get_fov (local.get $target))
                            (f32.load (i32.const 712))
                            (f32.const 0.0))
                        ;; Cross-script custom call
                        (local.set $fn_sym (call $intern (i32.const 80) (i32.const 4)))
                        (drop (call $call_script (local.get $target) (i32.const 0) (local.get $fn_sym) (i32.const 96) (i32.const 5)))
                        ;; Negative batch checks return -1
                        (drop (call $batch_get (i32.const 512) (i32.const 600) (i32.const -1)))
                        (drop (call $batch_set (i32.const 600) (i32.const 10000)))
                    )
                )
                (call $log_at (i32.const 0) (i32.const 96) (i32.const 5) (i32.const 112) (i32.const 9) (i32.const 42))
            )
        )
    "#;

        let target_wat = r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (import "aeon" "ae_debug_draw_line" (func $draw_line (param f32 f32 f32 f32 f32 f32 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_custom_call")
                (param $ent i64) (param $fn_ptr i32) (param $fn_len i32) (param $pay_ptr i32) (param $pay_len i32)
                (result i32)
                ;; Check fn=="ping" ('p'=112) and payload_len==5 ('h'=104)
                (if (i32.and
                        (i32.eq (i32.load8_u (local.get $fn_ptr)) (i32.const 112))
                        (i32.eq (local.get $pay_len) (i32.const 5)))
                    (then
                        (call $set_pos (local.get $ent) (f32.const 99.0) (f32.const 1.0) (f32.const 2.0))
                        (call $draw_line
                            (f32.const 0.0) (f32.const 0.0) (f32.const 0.0)
                            (f32.const 1.0) (f32.const 2.0) (f32.const 3.0)
                            (f32.const 1.0) (f32.const 0.5) (f32.const 0.0))
                    )
                )
                (i32.const 0)
            )
            (func (export "ae_on_collision_enter")
                (param $ent i64) (param $other i64) (param $nx f32) (param $ny f32) (param $nz f32) (param $imp f32)
                (call $set_pos (local.get $ent) (f32.const 50.0) (local.get $imp) (f32.const 0.0))
            )
            (func (export "ae_on_trigger_enter") (param $ent i64) (param $other i64)
                (call $draw_line
                    (f32.const 0.0) (f32.const 1.0) (f32.const 0.0)
                    (f32.const 0.0) (f32.const 2.0) (f32.const 0.0)
                    (f32.const 0.0) (f32.const 1.0) (f32.const 0.0))
            )
        )
    "#;

        let caller_wasm = parse_wat(caller_wat);
        let target_wasm = parse_wat(target_wat);

        let mut manager = ScriptManager::new();
        manager.register_backend(Box::new(WasmiBackend::new()));

        let mut world = World::new();
        let light = Light {
            intensity: 7.5,
            ..Light::default()
        };
        let mut target_stack = ScriptStack::new();
        target_stack.push(ScriptAttachment::new(
            10,
            "Scripts/target.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let target_ent = world.spawn((
            target_stack,
            ScriptTag {
                tag: "Target".to_string(),
            },
            Position::new(3.0, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            light,
            CameraRig {
                fov_y: 80.0,
                ..CameraRig::default()
            },
        ));

        let mut caller_stack = ScriptStack::new();
        caller_stack.push(ScriptAttachment::new(
            20,
            "Scripts/caller.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let _caller_ent = world.spawn((caller_stack,));

        let mut event_bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            match path {
                "Scripts/caller.wasm" => Some(caller_wasm.clone()),
                "Scripts/target.wasm" => Some(target_wasm.clone()),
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
            1.0 / 60.0,
        );

        // Custom call ran synchronously at Update end -> target moved to (99, 1, 2) overriding batch +5.
        assert_eq!(
            world.get_copied::<Position>(target_ent),
            Ok(Position::new(99.0, 1.0, 2.0))
        );

        // Reserved entity spawned with (fov=80.0, light.intensity=7.5, 0.0).
        let mut found_spawn = false;
        for (ent, pos) in world.query::<(Entity, &Position)>().iter() {
            if ent != target_ent && (pos.x - 80.0).abs() < 1e-4 && (pos.y - 7.5).abs() < 1e-4 {
                found_spawn = true;
            }
        }
        assert!(
            found_spawn,
            "same-frame reserved spawn must hold queried FOV/Light params"
        );

        let logs = manager.drain_logs();
        assert!(logs.iter().any(|l| {
            l.message == "hello"
                && l.source_file.as_deref() == Some("caller.rs")
                && l.source_line == Some(42)
        }));
        assert!(!manager.take_debug_line_vertices().is_empty());

        // Now test physics collision + trigger callbacks routed into target.wasm.
        event_bus.send(CollisionEnter {
            entity_a: target_ent,
            entity_b: target_ent,
            contact_point: Some([0.0, 0.0, 0.0]),
            normal: Some([0.0, 1.0, 0.0]),
            impulse: 12.25,
        });
        event_bus.send(TriggerEnter {
            entity_a: target_ent,
            entity_b: target_ent,
        });
        manager.queue_physics_events_from_bus(&event_bus);
        manager.step_fixed_update(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut event_bus,
                platform: None,
            },
            0.02,
        );
        assert_eq!(
            world.get_copied::<Position>(target_ent),
            Ok(Position::new(50.0, 12.25, 0.0))
        );
    }

    #[test]
    fn test_wasm_traps_fuel_exhaustion_oob_memory_and_reload_fault_isolation() {
        let infinite_loop_wasm = parse_wat(
            r#"
        (module
            (memory (export "memory") 1)
            (func (export "ae_on_update") (param i64 f32)
                (loop $forever
                    (br $forever)
                )
            )
        )
        "#,
        );
        let oob_memory_wasm = parse_wat(
            r#"
        (module
            (memory (export "memory") 1)
            (func (export "ae_on_update") (param i64 f32)
                (i32.store (i32.const 9999999) (i32.const 1))
            )
        )
        "#,
        );
        let healthy_wasm = parse_wat(
            r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                (call $set_pos (local.get $e) (f32.const 7.0) (f32.const 8.0) (f32.const 9.0))
            )
        )
        "#,
        );

        let limits = WasmSandboxLimits {
            max_fuel_per_call: 500,
            ..WasmSandboxLimits::default()
        };
        let mut backend = WasmiBackend::with_limits(limits);
        assert!(
            backend
                .load_module("broken.wasm", b"NOT_VALID_WASM")
                .is_err()
        );

        let mut manager = ScriptManager::new();
        manager.register_backend(Box::new(backend));

        let mut world = World::new();
        let mut loop_stack = ScriptStack::new();
        loop_stack.push(ScriptAttachment::new(
            1,
            "loop.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let loop_ent = world.spawn((loop_stack,));

        let mut oob_stack = ScriptStack::new();
        oob_stack.push(ScriptAttachment::new(
            2,
            "oob.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let oob_ent = world.spawn((oob_stack,));

        let mut ok_stack = ScriptStack::new();
        ok_stack.push(ScriptAttachment::new(
            3,
            "healthy.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let ok_ent = world.spawn((ok_stack, Position::zero()));

        let mut event_bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            match path {
                "loop.wasm" => Some(infinite_loop_wasm.clone()),
                "oob.wasm" => Some(oob_memory_wasm.clone()),
                "healthy.wasm" => Some(healthy_wasm.clone()),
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
            1.0 / 60.0,
        );

        assert!(matches!(
            manager.status_of(loop_ent.to_bits().get(), 1),
            Some(ScriptRuntimeStatus::Faulted { message, .. }) if message.contains("fuel budget")
        ));
        assert!(matches!(
            manager.status_of(oob_ent.to_bits().get(), 2),
            Some(ScriptRuntimeStatus::Faulted { message, .. }) if message.contains("memory")
        ));
        assert_eq!(
            manager.status_of(ok_ent.to_bits().get(), 3),
            Some(&ScriptRuntimeStatus::Running)
        );
        assert_eq!(
            world.get_copied::<Position>(ok_ent),
            Ok(Position::new(7.0, 8.0, 9.0))
        );

        // Hot-reload failure preserves healthy.wasm running cleanly!
        assert!(
            manager
                .swap_reloaded_module(ScriptLanguageKind::Wasm, "healthy.wasm", b"BAD", &world)
                .is_err()
        );
        assert_eq!(
            manager.status_of(ok_ent.to_bits().get(), 3),
            Some(&ScriptRuntimeStatus::Running)
        );
    }

    #[test]
    fn test_live_wasm_property_descriptors_snapshot_hot_reload_and_overrides() {
        // Exposes one grouped Enum descriptor ("Combat" / "ai_mode") and tracks mutable "hp" i64
        // stored at linear memory byte offset 2048 across hot-reload & overrides.
        let wat_src = r#"
            (module
                (memory (export "memory") 1)
                ;; Initial hp = 100 at 2048
                (data (i32.const 2048) "\64\00\00\00\00\00\00\00")
                ;; Property descriptor binary blob at 1536 (1 descriptor: name="mode", group="Combat", kind=Enum(2: ["Idle","Chase"]), default=Enum(0), no range, no step, no tooltip)
                (data (i32.const 1536)
                    "\01\00\00\00"
                    "\04\00" "mode"
                    "\06\00" "Combat"
                    "\07"
                    "\02\00"
                    "\04\00" "Idle"
                    "\05\00" "Chase"
                    "\07\00\00\00\00"
                    "\00"
                    "\00"
                    "\00\00"
                )
                (func (export "ae_host_scratch_ptr") (result i32) (i32.const 3072))
                (func (export "ae_describe_properties") (param $out i32) (param $cap i32) (result i32)
                    (memory.copy (local.get $out) (i32.const 1536) (i32.const 44))
                    (i32.const 44)
                )
                (func (export "ae_serialize_fields") (param $out i32) (param $cap i32) (result i32)
                    ;; count=1, name="hp" (2 bytes), tag=Int(1), 8-byte i64 from 2048
                    (i32.store (local.get $out) (i32.const 1))
                    (i32.store16 (i32.add (local.get $out) (i32.const 4)) (i32.const 2))
                    (i32.store8 (i32.add (local.get $out) (i32.const 6)) (i32.const 104))
                    (i32.store8 (i32.add (local.get $out) (i32.const 7)) (i32.const 112))
                    (i32.store8 (i32.add (local.get $out) (i32.const 8)) (i32.const 1))
                    (i64.store (i32.add (local.get $out) (i32.const 9)) (i64.load (i32.const 2048)))
                    (i32.const 17)
                )
                (func (export "ae_deserialize_fields") (param $in i32) (param $len i32)
                    ;; Restores first i64 if snapshot >= 17 bytes
                    (if (i32.ge_s (local.get $len) (i32.const 17))
                        (then
                            (i64.store (i32.const 2048) (i64.load (i32.add (local.get $in) (i32.const 9))))
                        )
                    )
                )
                (func (export "ae_apply_property") (param $in i32) (param $len i32) (result i32)
                    ;; wire = u16 len(2) + "hp" + tag(1) + i64 value => value at +5
                    (if (i32.ge_s (local.get $len) (i32.const 13))
                        (then
                            (i64.store (i32.const 2048) (i64.load (i32.add (local.get $in) (i32.const 5))))
                        )
                    )
                    (i32.const 1)
                )
                (func (export "ae_read_property") (param $nptr i32) (param $nlen i32) (param $out i32) (param $cap i32) (result i32)
                    (i32.store8 (local.get $out) (i32.const 1))
                    (i64.store (i32.add (local.get $out) (i32.const 1)) (i64.load (i32.const 2048)))
                    (i32.const 9)
                )
            )
        "#;
        let wasm = parse_wat(wat_src);
        let mut backend = WasmiBackend::new();
        backend.load_module("actor.wasm", &wasm).expect("load");
        let descs = backend.describe_properties("actor.wasm");
        assert_eq!(descs.len(), 1);
        assert_eq!(descs[0].name, "mode");
        assert_eq!(descs[0].group.as_deref(), Some("Combat"));
        assert_eq!(
            descs[0].kind,
            ScriptPropertyKind::Enum {
                variants: vec!["Idle".to_string(), "Chase".to_string()]
            }
        );

        let mut instance = backend
            .instantiate("actor.wasm", 77, 1)
            .expect("instantiate");
        assert_eq!(
            instance.read_property("hp"),
            Some(ScriptPropertyValue::Int(100))
        );

        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("hp".to_string(), ScriptPropertyValue::Int(250));
        instance
            .apply_overrides(&overrides)
            .expect("apply overrides");
        assert_eq!(
            instance.read_property("hp"),
            Some(ScriptPropertyValue::Int(250))
        );

        let mut syms = ae_scripting::SymbolInterner::new();
        let snapshot = instance.export_fields(&mut syms);
        let mut new_instance = backend.instantiate("actor.wasm", 77, 1).expect("reload");
        new_instance.import_fields(&snapshot, &syms);
        assert_eq!(
            new_instance.read_property("hp"),
            Some(ScriptPropertyValue::Int(250))
        );
    }

    #[test]
    fn test_batch_get_and_set_velocities_abi_and_negative_bounds() {
        let wat = r#"
        (module
            (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
            (import "aeon" "ae_find_by_tag" (func $find_tag (param i32 i32 i32) (result i32)))
            (import "aeon" "ae_batch_get_velocities" (func $batch_get_v (param i32 i32 i32) (result i32)))
            (import "aeon" "ae_batch_set_velocities" (func $batch_set_v (param i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "Mover")
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (local $sym i32)
                (local.set $sym (call $intern (i32.const 64) (i32.const 5)))
                (if (i32.eq (call $find_tag (local.get $sym) (i32.const 256) (i32.const 4)) (i32.const 1))
                    (then
                        ;; Inject an invalid entity handle in slot[1] to verify host skips dead IDs.
                        (i64.store (i32.const 264) (i64.const 999999))
                        (if (i32.eq (call $batch_get_v (i32.const 256) (i32.const 512) (i32.const 2)) (i32.const 1))
                            (then
                                ;; BatchVelocityEntry: entity_bits(0..8), linear(8..20), _pad0(20..24)
                                (f32.store (i32.const 520)
                                    (f32.add (f32.load (i32.const 520)) (f32.const 7.5)))
                                (drop (call $batch_set_v (i32.const 512) (i32.const 2)))
                            )
                        )
                        ;; Negative bounds must reject cleanly without corrupting host state.
                        (drop (call $batch_get_v (i32.const 256) (i32.const 512) (i32.const -1)))
                        (drop (call $batch_set_v (i32.const 512) (i32.const 10000)))
                    )
                )
            )
        )
        "#;
        let wasm = parse_wat(wat);
        let mut world = World::new();
        let mover = world.spawn((
            Velocity {
                x: 2.5,
                y: 0.0,
                z: 0.0,
            },
            ScriptTag::new("Mover"),
        ));
        let mut host_stack = ScriptStack::new();
        host_stack.push(ScriptAttachment::new(
            1,
            "Scripts/host.wasm",
            ScriptLanguageKind::Wasm,
        ));
        world.spawn((host_stack,));

        let mut manager = ScriptManager::new();
        manager.register_backend(Box::new(WasmiBackend::new()));
        let mut loader =
            |p: &str, _k: ScriptLanguageKind| (p == "Scripts/host.wasm").then(|| wasm.clone());
        let mut bus = DynamicEventBus::new();
        manager.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut bus,
                platform: None,
            },
            &mut loader,
            0.016,
        );
        let vel = world.get_copied::<Velocity>(mover).expect("vel");
        assert!((vel.x - 10.0).abs() < 1e-4);
    }

    #[test]
    fn test_set_tick_hooks_silences_update_and_fixed_update_while_keeping_collisions() {
        let wat = r#"
        (module
            (import "aeon" "ae_set_tick_hooks" (func $set_hooks (param i32)))
            (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_on_start") (param $ent i64)
                ;; Silence Update(1), FixedUpdate(2), LateUpdate(4) dynamically.
                (call $set_hooks (i32.const 0))
            )
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (call $translate (local.get $ent) (f32.const 10.0) (f32.const 0.0) (f32.const 0.0))
            )
            (func (export "ae_on_fixed_update") (param $ent i64) (param $fdt f32)
                (call $translate (local.get $ent) (f32.const 0.0) (f32.const 5.0) (f32.const 0.0))
            )
            (func (export "ae_on_collision_enter") (param $ent i64) (param $other i64) (param $nx f32) (param $ny f32) (param $nz f32) (param $imp f32)
                ;; Re-enable Update only via bit 1; FixedUpdate remains silenced.
                (call $set_hooks (i32.const 1))
            )
        )
        "#;
        let wasm = parse_wat(wat);
        let mut world = World::new();
        let mut stack = ScriptStack::new();
        stack.push(ScriptAttachment::new(
            1,
            "Scripts/silent.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let actor = world.spawn((stack, Position::zero()));

        let mut manager = ScriptManager::new();
        manager.register_backend(Box::new(WasmiBackend::new()));
        let mut loader =
            |p: &str, _k: ScriptLanguageKind| (p == "Scripts/silent.wasm").then(|| wasm.clone());
        let mut bus = DynamicEventBus::new();

        // Step variable + fixed: Start sets mask=0, so Update and FixedUpdate must NOT translate!
        manager.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut bus,
                platform: None,
            },
            &mut loader,
            0.016,
        );
        manager.step_fixed_update(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut bus,
                platform: None,
            },
            0.016,
        );
        assert_eq!(world.get_copied::<Position>(actor), Ok(Position::zero()));

        // Re-enable Update via CollisionEnter (silenced instance still receives collision events),
        // then run another frame: Update runs (+10 X), FixedUpdate still suppressed (0 Y).
        bus.send(CollisionEnter {
            entity_a: actor,
            entity_b: actor,
            contact_point: Some([0.0, 0.0, 0.0]),
            normal: Some([0.0, 1.0, 0.0]),
            impulse: 1.0,
        });
        manager.queue_physics_events_from_bus(&bus);
        manager.step_fixed_update(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut bus,
                platform: None,
            },
            0.016,
        );
        manager.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut bus,
                platform: None,
            },
            &mut loader,
            0.016,
        );
        assert_eq!(
            world.get_copied::<Position>(actor),
            Ok(Position::new(10.0, 0.0, 0.0))
        );
    }
}

#[cfg(feature = "backend-wasmtime")]
mod wasmtime_engine_tests {
    use crate::wasm_sections::WasmDebugNames;
    use crate::wasmtime_backend::{
        WASMTIME_MEMORY_GUARD_SIZE_BYTES, WASMTIME_MEMORY_RESERVATION_BYTES, WasmtimeBackend,
        format_wasmtime_trap,
    };
    use wasmtime::{Instance, Store};

    #[test]
    fn test_wasmtime_vm_tuning_hot_reload_preservation_and_backtrace() {
        let mut backend = WasmtimeBackend::new();
        assert_eq!(
            backend.vm_tuning().memory_reservation,
            WASMTIME_MEMORY_RESERVATION_BYTES
        );
        assert_eq!(
            backend.vm_tuning().memory_guard_size,
            WASMTIME_MEMORY_GUARD_SIZE_BYTES
        );
        assert_eq!(backend.vm_tuning().memory_reservation_for_growth, 0);

        let wat_src = r#"
            (module
                (func $run (export "run") call $middle)
                (func $middle call $fail_inner)
                (func $fail_inner unreachable)
                (func (export "spin")
                    (loop $l (br $l))
                )
            )
        "#;
        let wasm = wat::parse_str(wat_src).expect("valid WAT");
        backend
            .compile_module("Scripts/ai.wasm", &wasm)
            .expect("compile valid wasm");

        // Negative check: invalid hot-reload fails while preserving existing cached module.
        assert!(
            backend
                .compile_module("Scripts/ai.wasm", b"CORRUPT")
                .is_err()
        );
        let cached = backend
            .cached_module("Scripts/ai.wasm")
            .expect("cached module preserved");

        let mut store = Store::new(backend.engine(), ());
        store.set_fuel(1_000).expect("set fuel");
        let instance = Instance::new(&mut store, cached.module(), &[]).expect("instantiate");
        let run_fn = instance
            .get_typed_func::<(), ()>(&mut store, "run")
            .expect("run export");

        let err = run_fn.call(&mut store, ()).expect_err("must trap");
        let report = format_wasmtime_trap(
            &err,
            cached.debug_names(),
            "Scripts/ai.wasm",
            "ae_on_update",
        );
        assert!(report.summary.contains("unreachable"));
        assert!(
            report.trace_frames.len() >= 3,
            "expected multi-frame WasmBacktrace, got {:?}",
            report.trace_frames
        );
        assert!(report.trace_frames[0].contains("fail_inner"));

        // Negative fuel exhaustion check via Wasmtime Trap::OutOfFuel.
        store.set_fuel(50).expect("reset low fuel");
        let spin_fn = instance
            .get_typed_func::<(), ()>(&mut store, "spin")
            .expect("spin export");
        let fuel_err = spin_fn.call(&mut store, ()).expect_err("must exhaust fuel");
        let fuel_report = format_wasmtime_trap(
            &fuel_err,
            &WasmDebugNames::default(),
            "Scripts/ai.wasm",
            "spin",
        );
        assert!(fuel_report.summary.contains("fuel budget exhausted"));
    }
}
