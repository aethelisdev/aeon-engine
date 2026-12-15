// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WebAssembly C-ABI 2D physics write/read parity, FIFO command queueing, intra-callback
//! write-through shadow resolution, and invalid-pointer/NaN boundary tests.

use crate::types::WasmRaycastHit2D;
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{Position, ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    Physics2DBodySnapshot, Physics2DReadCache, Physics2DScriptCommand, ScriptManager,
    ScriptTickInputs,
};

fn build_physics_2d_wat() -> Vec<u8> {
    wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos3 (param i64 f32 f32 f32)))
            (import "aeon" "ae_p2d_set_velocity" (func $set_vel2 (param i64 f32 f32 f32)))
            (import "aeon" "ae_p2d_move_position" (func $move_pos2 (param i64 f32 f32)))
            (import "aeon" "ae_p2d_set_target_joint" (func $set_tj (param i64 f32 f32)))
            (import "aeon" "ae_p2d_sleep" (func $sleep2 (param i64)))
            (import "aeon" "ae_p2d_wake_up" (func $wake2 (param i64)))
            (import "aeon" "ae_p2d_get_velocity" (func $get_vel2 (param i64 i32) (result i32)))
            (import "aeon" "ae_p2d_get_position" (func $get_pos2 (param i64 i32) (result i32)))
            (import "aeon" "ae_p2d_get_target_joint" (func $get_tj (param i64 i32) (result i32)))
            (import "aeon" "ae_p2d_is_sleeping" (func $is_sleep (param i64) (result i32)))
            (import "aeon" "ae_p2d_is_grounded" (func $is_ground (param i64) (result i32)))
            (memory (export "memory") 1)
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_fixed_update") (param $ent i64) (param $dt f32)
                ;; Write velocity and immediately read back via Write-Through Shadow into mem[256..264].
                (call $set_vel2 (local.get $ent) (f32.const 8.5) (f32.const -2.5) (f32.const 0.5))
                (drop (call $get_vel2 (local.get $ent) (i32.const 256)))

                ;; Move position and target joint anchor, reading both back immediately.
                (call $move_pos2 (local.get $ent) (f32.const 11.0) (f32.const 22.0))
                (drop (call $get_pos2 (local.get $ent) (i32.const 264)))
                (call $set_tj (local.get $ent) (f32.const 3.0) (f32.const 4.0))
                (drop (call $get_tj (local.get $ent) (i32.const 272)))

                ;; Verify Sleep -> IsSleeping==1 -> WakeUp -> IsSleeping==0 in same callback.
                (call $sleep2 (local.get $ent))
                (local.set $dt (f32.convert_i32_s (call $is_sleep (local.get $ent))))
                (call $wake2 (local.get $ent))

                ;; Store shadowed vx + move_pos.x, target_joint.x + local sleep bit, and grounded into Position.
                (call $set_pos3
                    (local.get $ent)
                    (f32.add (f32.load (i32.const 256)) (f32.load (i32.const 264)))
                    (f32.add (f32.load (i32.const 272)) (local.get $dt))
                    (f32.convert_i32_s (i32.add (call $is_sleep (local.get $ent)) (call $is_ground (local.get $ent))))
                )
            )
        )
        "#,
    )
    .expect("valid wat")
}

#[test]
fn test_wasmi_physics_2d_write_through_shadow_and_fifo_layout() {
    assert_eq!(core::mem::size_of::<WasmRaycastHit2D>(), 48);
    assert_eq!(core::mem::align_of::<WasmRaycastHit2D>(), 8);

    let mut manager = ScriptManager::new();
    let backend = crate::wasmi_backend::WasmiBackend::new();
    manager.register_backend(Box::new(backend));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/p2d_test.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let ent = world.spawn((Position::new(0.0, 0.0, 0.0), stack));
    let bits = ent.to_bits().get();

    let mut cache = Physics2DReadCache::new();
    cache.insert_snapshot(
        bits,
        Physics2DBodySnapshot {
            is_sleeping: true,
            is_grounded: true,
            ..Physics2DBodySnapshot::default()
        },
    );
    manager.extensions_mut().insert(cache);

    let wasm = build_physics_2d_wat();
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/p2d_test.wasm").then(|| wasm.clone())
    };
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        &mut loader,
        1.0 / 60.0,
    );
    manager.step_fixed_update(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        1.0 / 60.0,
    );

    let pos = world.get_copied::<Position>(ent).expect("Position");
    assert!((pos.x - (8.5 + 11.0)).abs() < 1e-4);
    assert!((pos.y - (3.0 + 1.0)).abs() < 1e-4);
    assert!((pos.z - 1.0).abs() < 1e-4); // is_sleep (0 after wake) + is_grounded (1)

    let cmds = manager.drain_extension_commands::<Physics2DScriptCommand>();
    assert_eq!(
        cmds,
        vec![
            Physics2DScriptCommand::SetVelocity2D {
                entity_bits: bits,
                linear: [8.5, -2.5],
                angular: 0.5,
            },
            Physics2DScriptCommand::MovePosition2D {
                entity_bits: bits,
                position: [11.0, 22.0],
            },
            Physics2DScriptCommand::SetTargetJoint2D {
                entity_bits: bits,
                target: [3.0, 4.0],
            },
            Physics2DScriptCommand::Sleep2D { entity_bits: bits },
            Physics2DScriptCommand::WakeUp2D { entity_bits: bits },
        ]
    );
}
