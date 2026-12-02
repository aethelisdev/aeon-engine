// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live `WasmtimeBackend` stress (`400+` concurrent instances), negative trap/boundary checks,
//! and deterministic behavioral equivalence verification against `WasmiBackend`.

use super::WasmtimeBackend;
use crate::types::WasmSandboxLimits;
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_input::{ElementState, InputManager, KeyCode};
use ae_plugin_api::{Position, ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    BackendInstanceHandle, ScriptBackend, ScriptManager, ScriptRuntimeStatus, ScriptTickInputs,
};
use std::collections::BTreeMap;

fn parse_wat(src: &str) -> Vec<u8> {
    wat::parse_str(src).expect("valid WAT module")
}

fn build_mover_wat() -> Vec<u8> {
    parse_wat(
        r#"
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
        "#,
    )
}

#[test]
fn test_wasmtime_400_plus_instances_stress() {
    const ENTITY_COUNT: usize = 420;
    let wasm = build_mover_wat();

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(WasmtimeBackend::new()));

    let mut world = World::new();
    let mut entities = Vec::with_capacity(ENTITY_COUNT);
    for idx in 0..ENTITY_COUNT {
        let mut stack = ScriptStack::new();
        stack.push(ScriptAttachment::new(
            (idx as u64) + 1,
            "Scripts/stress_mover.wasm",
            ScriptLanguageKind::Wasm,
        ));
        entities.push(world.spawn((stack, Position::zero())));
    }

    let mut input = InputManager::new();
    input.process_key_event(KeyCode::KeyD, ElementState::Pressed);
    input.add_mouse_delta(2.25, 0.0);

    let mut event_bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "Scripts/stress_mover.wasm").then(|| wasm.clone())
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

    for (idx, &entity) in entities.iter().enumerate() {
        assert_eq!(
            manager.status_of(entity.to_bits().get(), (idx as u64) + 1),
            Some(&ScriptRuntimeStatus::Running),
            "entity {idx} failed to stay Running under 420-instance Wasmtime load"
        );
        let pos = world.get_copied::<Position>(entity).expect("position");
        assert!((pos.x - 10.0).abs() < 1e-4, "entity {idx} x={}", pos.x);
        assert!((pos.y - 1.0).abs() < 1e-4, "entity {idx} y={}", pos.y);
        assert!((pos.z - 2.25).abs() < 1e-4, "entity {idx} z={}", pos.z);
    }
}

#[test]
fn test_wasmtime_traps_invalid_handles_and_malformed_reload() {
    let infinite_loop = parse_wat(
        r#"
        (module
            (memory (export "memory") 1)
            (func (export "ae_on_update") (param i64 f32)
                (loop $l (br $l))
            )
        )
        "#,
    );
    let oob_memory = parse_wat(
        r#"
        (module
            (memory (export "memory") 1)
            (func (export "ae_on_update") (param i64 f32)
                (drop (i32.load (i32.const 1048576)))
            )
        )
        "#,
    );
    let healthy = parse_wat(
        r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                (call $set_pos (local.get $e) (f32.const 4.0) (f32.const 5.0) (f32.const 6.0))
            )
        )
        "#,
    );

    let limits = WasmSandboxLimits {
        max_fuel_per_call: 500,
        ..WasmSandboxLimits::default()
    };
    let mut backend = WasmtimeBackend::with_limits_and_tuning(limits, Default::default());
    assert!(backend.load_module("bad.wasm", b"NOT_WASM").is_err());
    assert!(
        backend
            .apply_overrides(BackendInstanceHandle(999), &BTreeMap::new())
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
            "loop.wasm" => Some(infinite_loop.clone()),
            "oob.wasm" => Some(oob_memory.clone()),
            "healthy.wasm" => Some(healthy.clone()),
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
        Ok(Position::new(4.0, 5.0, 6.0))
    );

    assert!(
        manager
            .swap_reloaded_module(ScriptLanguageKind::Wasm, "healthy.wasm", b"GARBAGE", &world)
            .is_err()
    );
    assert_eq!(
        manager.status_of(ok_ent.to_bits().get(), 3),
        Some(&ScriptRuntimeStatus::Running)
    );
}

#[cfg(feature = "backend-wasmi")]
#[test]
fn test_wasmi_and_wasmtime_output_equivalence() {
    use crate::wasmi_backend::WasmiBackend;
    use ae_ecs::Entity;
    use ae_light::Light;
    use ae_plugin_api::{CameraRig, ScriptPropertyValue, ScriptTag};
    use ae_scripting::SymbolInterner;

    let caller_wat = parse_wat(
        r#"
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
            (import "aeon" "ae_debug_draw_line" (func $draw_line (param f32 f32 f32 f32 f32 f32 f32 f32 f32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "Target")
            (data (i32.const 80) "ping")
            (data (i32.const 96) "hi")
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (local $tag_sym i32)
                (local $fn_sym i32)
                (local $target i64)
                (local $spawned i64)
                (local.set $tag_sym (call $intern (i32.const 64) (i32.const 6)))
                (if (i32.eq (call $find_tag (local.get $tag_sym) (i32.const 512) (i32.const 4)) (i32.const 1))
                    (then
                        (local.set $target (i64.load (i32.const 512)))
                        (if (i32.eq (call $batch_get (i32.const 512) (i32.const 600) (i32.const 1)) (i32.const 1))
                            (then
                                (f32.store (i32.const 608)
                                    (f32.add (f32.load (i32.const 608)) (f32.const 5.0)))
                                (drop (call $batch_set (i32.const 600) (i32.const 1)))
                            )
                        )
                        (drop (call $get_light (local.get $target) (i32.const 700)))
                        (local.set $spawned (call $spawn_empty))
                        (call $set_pos
                            (local.get $spawned)
                            (call $get_fov (local.get $target))
                            (f32.load (i32.const 712))
                            (f32.const 1.5))
                        (local.set $fn_sym (call $intern (i32.const 80) (i32.const 4)))
                        (drop (call $call_script (local.get $target) (i32.const 0) (local.get $fn_sym) (i32.const 96) (i32.const 2)))
                        (call $draw_line
                            (f32.const 0.0) (f32.const 0.0) (f32.const 0.0)
                            (f32.const 1.0) (f32.const 2.0) (f32.const 3.0)
                            (f32.const 1.0) (f32.const 0.5) (f32.const 0.0))
                    )
                )
            )
        )
        "#,
    );
    let target_wat = parse_wat(
        r#"
        (module
            (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_on_custom_call")
                (param $ent i64) (param i32) (param i32) (param i32) (param i32) (result i32)
                (call $translate (local.get $ent) (f32.const 0.0) (f32.const 3.0) (f32.const 0.0))
                (i32.const 0)
            )
        )
        "#,
    );
    let props_wat = parse_wat(
        r#"
        (module
            (memory (export "memory") 1)
            (data (i32.const 2048) "\64\00\00\00\00\00\00\00")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_serialize_fields") (param $ptr i32) (param $cap i32) (result i32)
                (i32.store (local.get $ptr) (i32.const 1))
                (i32.store16 (i32.add (local.get $ptr) (i32.const 4)) (i32.const 2))
                (i32.store8 (i32.add (local.get $ptr) (i32.const 6)) (i32.const 104))
                (i32.store8 (i32.add (local.get $ptr) (i32.const 7)) (i32.const 112))
                (i32.store8 (i32.add (local.get $ptr) (i32.const 8)) (i32.const 1))
                (i64.store (i32.add (local.get $ptr) (i32.const 9)) (i64.load (i32.const 2048)))
                (i32.const 17)
            )
            (func (export "ae_deserialize_fields") (param $ptr i32) (param $len i32)
                (if (i32.ge_s (local.get $len) (i32.const 17))
                    (then
                        (i64.store (i32.const 2048) (i64.load (i32.add (local.get $ptr) (i32.const 9))))
                    )
                )
            )
            (func (export "ae_read_property")
                (param i32) (param i32) (param $out_ptr i32) (param i32) (result i32)
                (i32.store8 (local.get $out_ptr) (i32.const 1))
                (i64.store (i32.add (local.get $out_ptr) (i32.const 1)) (i64.load (i32.const 2048)))
                (i32.const 9)
            )
        )
        "#,
    );

    let run_world = |backend: Box<dyn ScriptBackend>| -> (Position, Vec<Position>, usize) {
        let mut manager = ScriptManager::new();
        manager.register_backend(backend);

        let mut world = World::new();
        let cam = CameraRig {
            fov_y: 75.0,
            ..CameraRig::default()
        };
        let light = Light {
            intensity: 4.25,
            ..Light::default()
        };
        let mut target_stack = ScriptStack::new();
        target_stack.push(ScriptAttachment::new(
            1,
            "target.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let target = world.spawn((
            target_stack,
            Position::new(10.0, 0.0, 0.0),
            ScriptTag::new("Target"),
            light,
            cam,
        ));

        let mut caller_stack = ScriptStack::new();
        caller_stack.push(ScriptAttachment::new(
            2,
            "caller.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let caller = world.spawn((caller_stack,));

        let mut event_bus = DynamicEventBus::new();
        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            match path {
                "caller.wasm" => Some(caller_wat.clone()),
                "target.wasm" => Some(target_wat.clone()),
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

        let target_pos = world.get_copied::<Position>(target).expect("target pos");
        let spawned_positions: Vec<Position> = world
            .query::<(Entity, &Position)>()
            .iter()
            .filter(|(e, _)| *e != target && *e != caller)
            .map(|(_, p)| *p)
            .collect();
        let debug_verts = manager.take_debug_line_vertices().len();
        (target_pos, spawned_positions, debug_verts)
    };

    let (wasmi_target, wasmi_spawns, wasmi_verts) = run_world(Box::<WasmiBackend>::default());
    let (wt_target, wt_spawns, wt_verts) = run_world(Box::<WasmtimeBackend>::default());

    assert_eq!(wasmi_target, Position::new(15.0, 3.0, 0.0));
    assert_eq!(wasmi_target, wt_target);
    assert_eq!(wasmi_spawns, vec![Position::new(75.0, 4.25, 1.5)]);
    assert_eq!(wasmi_spawns, wt_spawns);
    assert_eq!(wasmi_verts, 2);
    assert_eq!(wasmi_verts, wt_verts);

    // Snapshot & property parity between WasmiBackend and WasmtimeBackend.
    let check_snapshot_parity =
        |mut backend: Box<dyn ScriptBackend>| -> Option<ScriptPropertyValue> {
            backend
                .load_module("props.wasm", &props_wat)
                .expect("load props");
            let h1 = backend
                .instantiate("props.wasm", 1, 1)
                .expect("instantiate 1");
            let mut syms = SymbolInterner::new();
            let mut restored = backend.export_fields(h1, &mut syms);
            let h2 = backend
                .instantiate("props.wasm", 2, 1)
                .expect("instantiate 2");
            let hp_sym = syms.intern("hp");
            restored.insert(hp_sym, ScriptPropertyValue::Int(777));
            backend.import_fields(h2, &restored, &syms);
            backend.read_property(h2, "hp")
        };

    let wasmi_prop = check_snapshot_parity(Box::<WasmiBackend>::default());
    let wt_prop = check_snapshot_parity(Box::<WasmtimeBackend>::default());
    assert_eq!(wasmi_prop, Some(ScriptPropertyValue::Int(777)));
    assert_eq!(wasmi_prop, wt_prop);
}