// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WebAssembly C-ABI 2D physics write/read parity, FIFO command queueing, intra-callback
//! write-through shadow resolution, and invalid-pointer/NaN boundary tests.

use crate::host_dispatch::{WASM_JOINT_FLAG_BREAK_FORCE, WASM_JOINT_FLAG_BREAK_TORQUE};
use crate::types::WasmRaycastHit2D;
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, CollisionManifoldEvent2D, CollisionStay2D, ContactPoint2D, JointBroken2D,
    PairEvent2D, Position, ScriptAttachment, ScriptLanguageKind, ScriptStack, TriggerEnter2D,
    TriggerStay2D,
};
use ae_scripting::{
    DynamicJointKind2D, Physics2DBodySnapshot, Physics2DOverlapHit, Physics2DQueryBackend,
    Physics2DQueryFilter, Physics2DRayHit, Physics2DReadCache, Physics2DScriptCommand, QUERY_ALL,
    ScriptManager, ScriptTickInputs,
};
use std::sync::Arc;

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
                slot_token: 0,
            },
            Physics2DScriptCommand::Sleep2D { entity_bits: bits },
            Physics2DScriptCommand::WakeUp2D { entity_bits: bits },
        ]
    );
}

#[derive(Default)]
struct MockOverlapBackend {
    hits: Vec<u64>,
}

impl Physics2DQueryBackend for MockOverlapBackend {
    fn raycast_2d(
        &self,
        _origin: [f32; 2],
        _direction: [f32; 2],
        _max_distance: f32,
        _filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn linecast_2d(
        &self,
        _start: [f32; 2],
        _end: [f32; 2],
        _filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn circle_cast_2d(
        &self,
        _origin: [f32; 2],
        _radius: f32,
        _direction: [f32; 2],
        _max_distance: f32,
        _filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn box_cast_2d(
        &self,
        _origin: [f32; 2],
        _half_extents: [f32; 2],
        _angle_rad: f32,
        _direction: [f32; 2],
        _max_distance: f32,
        _filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn overlap_point_2d(
        &self,
        _point: [f32; 2],
        _filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.collect()
    }

    fn overlap_circle_2d(
        &self,
        _center: [f32; 2],
        _radius: f32,
        _filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.collect()
    }

    fn overlap_box_2d(
        &self,
        _center: [f32; 2],
        _half_extents: [f32; 2],
        _angle_rad: f32,
        _filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.collect()
    }

    fn overlap_capsule_2d(
        &self,
        _p0: [f32; 2],
        _p1: [f32; 2],
        _radius: f32,
        _filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.collect()
    }

    fn closest_point_2d(&self, _entity_bits: u64, _point: [f32; 2]) -> Option<[f32; 2]> {
        None
    }

    fn distance_2d(&self, _entity_a_bits: u64, _entity_b_bits: u64) -> Option<f32> {
        None
    }

    fn is_touching_2d(&self, _entity_a_bits: u64, _entity_b_bits: u64) -> bool {
        false
    }
}

impl MockOverlapBackend {
    fn collect(&self) -> Vec<Physics2DOverlapHit> {
        self.hits
            .iter()
            .map(|&entity_bits| Physics2DOverlapHit {
                collider_entity_bits: entity_bits,
                body_entity_bits: Some(entity_bits),
                is_sensor: false,
            })
            .collect()
    }
}

fn write_joint_desc_v1_into_bytes(
    kind: u32,
    flags: u32,
    break_force: f32,
    break_torque: f32,
) -> [u8; 100] {
    let mut b = [0u8; 100];
    b[0..4].copy_from_slice(&1u32.to_le_bytes());
    b[4..8].copy_from_slice(&kind.to_le_bytes());
    b[8..12].copy_from_slice(&flags.to_le_bytes());
    b[12..16].copy_from_slice(&1u32.to_le_bytes()); // auto_anchor = true
    b[52..56].copy_from_slice(&break_force.to_le_bytes());
    b[56..60].copy_from_slice(&break_torque.to_le_bytes());
    b[84..88].copy_from_slice(&4.0f32.to_le_bytes());
    b[88..92].copy_from_slice(&0.5f32.to_le_bytes());
    b[92..96].copy_from_slice(&1.0f32.to_le_bytes());
    b[96..100].copy_from_slice(&100.0f32.to_le_bytes());
    b
}

#[test]
fn test_wasmi_joint_desc_v1_unaligned_bounds_strict_flags_and_lifecycle() {
    let valid_desc = write_joint_desc_v1_into_bytes(
        DynamicJointKind2D::Revolute as u32,
        WASM_JOINT_FLAG_BREAK_FORCE,
        150.0,
        0.0,
    );
    let bad_bf_desc = write_joint_desc_v1_into_bytes(
        DynamicJointKind2D::Fixed as u32,
        WASM_JOINT_FLAG_BREAK_FORCE,
        -5.0,
        0.0,
    );
    let nan_bt_desc = write_joint_desc_v1_into_bytes(
        DynamicJointKind2D::Fixed as u32,
        WASM_JOINT_FLAG_BREAK_TORQUE,
        0.0,
        f32::NAN,
    );
    let unknown_flag_desc =
        write_joint_desc_v1_into_bytes(DynamicJointKind2D::Fixed as u32, 0x100, 0.0, 0.0);

    let to_wat_escaped = |bytes: &[u8]| -> String {
        let mut s = String::new();
        for &byte in bytes {
            use std::fmt::Write;
            let _ = write!(&mut s, "\\{byte:02x}");
        }
        s
    };

    let wat_src = format!(
        r#"
        (module
            (import "aeon" "ae_p2d_attach_joint" (func $attach (param i64 i64 i32 i32) (result i64)))
            (import "aeon" "ae_p2d_detach_joint" (func $detach (param i64 i64)))
            (import "aeon" "ae_p2d_is_joint_alive" (func $alive (param i64 i64) (result i32)))
            (import "aeon" "ae_p2d_set_collider_enabled" (func $set_col (param i64 i32)))
            (import "aeon" "ae_p2d_get_collider_enabled" (func $get_col (param i64) (result i32)))
            (import "aeon" "ae_set_position" (func $set_pos3 (param i64 f32 f32 f32)))
            (import "aeon" "ae_set_scale" (func $set_scale3 (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            ;; Place valid descriptor at UNALIGNED offset 1025 (1 mod 4).
            (data (i32.const 1025) "{valid}")
            (data (i32.const 1200) "{bad_bf}")
            (data (i32.const 1400) "{nan_bt}")
            (data (i32.const 1600) "{unk_flag}")
            (global $col_stay_cnt (mut i32) (i32.const 0))
            (global $trig_stay_cnt (mut i32) (i32.const 0))
            (global $jb_seen (mut i64) (i64.const 0))
            (global $saved_tok (mut i64) (i64.const 0))
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 4096))
            (func (export "ae_on_trigger_enter") (param $ent i64) (param $other i64)
                ;; Mutate collider enabled in trigger enter; MUST stay visible in on_update!
                (call $set_col (local.get $ent) (i32.const 0))
                ;; Attach valid unaligned descriptor to world anchor (0).
                (global.set $saved_tok (call $attach (local.get $ent) (i64.const 0) (i32.const 1025) (i32.const 100)))
            )
            (func (export "ae_on_collision_stay") (param $e i64) (param $o i64) (param $nx f32) (param $ny f32) (param $nz f32) (param $imp f32)
                (global.set $col_stay_cnt (i32.add (global.get $col_stay_cnt) (i32.const 1)))
            )
            (func (export "ae_on_trigger_stay") (param $e i64) (param $o i64)
                (global.set $trig_stay_cnt (i32.add (global.get $trig_stay_cnt) (i32.const 1)))
            )
            (func (export "ae_on_joint_broken_2d") (param $e i64) (param $c i64) (param $jid i64) (param $pf f32) (param $pt f32)
                (global.set $jb_seen (local.get $jid))
            )
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (local $bad_len i64)
                (local $bad_oob i64)
                (local $bad_bf i64)
                (local $bad_nan i64)
                (local $bad_flag i64)
                (local $bad_self i64)
                (local $alive_before i32)
                (local $alive_after i32)
                (local.set $bad_len (call $attach (local.get $ent) (i64.const 0) (i32.const 1025) (i32.const 96)))
                (local.set $bad_oob (call $attach (local.get $ent) (i64.const 0) (i32.const 65500) (i32.const 100)))
                (local.set $bad_bf (call $attach (local.get $ent) (i64.const 0) (i32.const 1200) (i32.const 100)))
                (local.set $bad_nan (call $attach (local.get $ent) (i64.const 0) (i32.const 1400) (i32.const 100)))
                (local.set $bad_flag (call $attach (local.get $ent) (i64.const 0) (i32.const 1600) (i32.const 100)))
                (local.set $bad_self (call $attach (local.get $ent) (local.get $ent) (i32.const 1025) (i32.const 100)))
                (local.set $alive_before (call $alive (local.get $ent) (global.get $saved_tok)))
                (call $detach (local.get $ent) (global.get $saved_tok))
                (local.set $alive_after (call $alive (local.get $ent) (global.get $saved_tok)))
                ;; Position stores: (shadowed_col_enabled, alive_before - alive_after, rejected_or_nonzero_sum)
                (call $set_pos3
                    (local.get $ent)
                    (f32.convert_i32_s (call $get_col (local.get $ent)))
                    (f32.convert_i32_s (i32.sub (local.get $alive_before) (local.get $alive_after)))
                    (f32.convert_i64_s
                        (i64.add (i64.add (local.get $bad_len) (local.get $bad_oob))
                            (i64.add (i64.add (local.get $bad_bf) (local.get $bad_nan))
                                     (i64.add (local.get $bad_flag) (local.get $bad_self)))))
                )
                (call $set_scale3
                    (local.get $ent)
                    (f32.convert_i32_s (global.get $col_stay_cnt))
                    (f32.convert_i32_s (global.get $trig_stay_cnt))
                    (f32.convert_i32_s (i64.ne (global.get $jb_seen) (i64.const 0)))
                )
            )
        )
        "#,
        valid = to_wat_escaped(&valid_desc),
        bad_bf = to_wat_escaped(&bad_bf_desc),
        nan_bt = to_wat_escaped(&nan_bt_desc),
        unk_flag = to_wat_escaped(&unknown_flag_desc),
    );
    let wasm = wat::parse_str(wat_src).expect("valid wat");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(crate::wasmi_backend::WasmiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/joint_abi.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let ent = world.spawn((
        Position::new(0.0, 0.0, 0.0),
        ae_plugin_api::Scale::one(),
        Collider2D::default(),
        stack,
    ));
    let other = world.spawn((Position::new(1.0, 0.0, 0.0), Collider2D::default()));
    let bits = ent.to_bits().get();
    let other_bits = other.to_bits().get();

    let mut cache = Physics2DReadCache::new();
    cache.insert_snapshot(
        bits,
        Physics2DBodySnapshot {
            has_rigid_body: true,
            ..Physics2DBodySnapshot::default()
        },
    );
    cache.insert_collider_enabled(bits, true);
    manager.extensions_mut().insert(cache);

    let mut bus = DynamicEventBus::new();
    let mut manifold = CollisionManifoldEvent2D::new(ent, Some(ent), other, Some(other));
    manifold.push_contact(ContactPoint2D {
        point: [0.5, 0.0],
        normal: [0.0, 1.0],
        relative_velocity: [0.0, 0.0],
        normal_impulse: 5.0,
        tangent_impulse: 0.0,
        separation: 0.0,
    });
    bus.send(CollisionStay2D(manifold));
    bus.send(TriggerStay2D(PairEvent2D {
        collider_a: ent,
        body_a: Some(ent),
        collider_b: other,
        body_b: Some(other),
    }));
    bus.send(JointBroken2D {
        joint_entity: ent,
        body_a: ent,
        body_b: Some(other),
        peak_force: 200.0,
        peak_torque: 0.0,
        dynamic_joint_id: Some(777),
    });

    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/joint_abi.wasm").then(|| wasm.clone())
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
    // Simulate TriggerEnter firing in the same tick right before Update (which stays inside tick!).
    let mut trigger_bus = DynamicEventBus::new();
    trigger_bus.send(TriggerEnter2D(PairEvent2D {
        collider_a: ent,
        body_a: Some(ent),
        collider_b: other,
        body_b: Some(other),
    }));
    manager.queue_physics_events_from_bus(&trigger_bus);
    manager.queue_physics_events_from_bus(&bus);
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

    let pos = world.get_copied::<Position>(ent).expect("Position");
    let diagnostic_logs = manager.drain_logs();
    assert!(
        pos.x.abs() < 1e-4,
        "shadowed collider enabled set in on_trigger_enter MUST stay visible (=0) in on_update, got {} (logs: {diagnostic_logs:?})",
        pos.x
    );
    assert!(
        (pos.y - 1.0).abs() < 1e-4,
        "joint alive before (1) minus alive after detach (0) must equal 1, got {} (logs: {diagnostic_logs:?})",
        pos.y
    );
    assert!(
        pos.z.abs() < 1e-4,
        "all 6 invalid attach descriptors/targets must return 0, got {}",
        pos.z
    );
    let scale = world
        .get_copied::<ae_plugin_api::Scale>(ent)
        .expect("Scale");
    assert!(
        (scale.x - 1.0).abs() < 1e-4,
        "ae_on_collision_stay must fire once"
    );
    assert!(
        (scale.y - 1.0).abs() < 1e-4,
        "ae_on_trigger_stay must fire once"
    );
    assert!(
        (scale.z - 1.0).abs() < 1e-4,
        "ae_on_joint_broken_2d must fire once"
    );

    let cmds = manager.drain_extension_commands::<Physics2DScriptCommand>();
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            Physics2DScriptCommand::AttachDynamicJoint2D { owner_bits, .. } if *owner_bits == bits
        )),
        "expected valid unaligned AttachDynamicJoint2D command, got {cmds:?}"
    );
    assert!(
        cmds.iter().any(|c| matches!(
            c,
            Physics2DScriptCommand::SetColliderEnabled2D { entity_bits, enabled: false } if *entity_bits == bits
        )),
        "expected SetColliderEnabled2D(false)"
    );
    let _ = other_bits;
}

#[test]
fn test_wasmi_overlap_snprintf_truncation_sorting_and_oob_safety() {
    let wat_src = format!(
        r#"
        (module
            (import "aeon" "ae_p2d_overlap_box" (func $ov_box (param f32 f32 f32 f32 f32 i32 i32 i64 i32 i32) (result i32)))
            (import "aeon" "ae_p2d_overlap_capsule" (func $ov_cap (param f32 f32 f32 f32 f32 i32 i32 i64 i32 i32) (result i32)))
            (import "aeon" "ae_set_position" (func $set_pos3 (param i64 f32 f32 f32)))
            (import "aeon" "ae_set_scale" (func $set_scale3 (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 4096))
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                (local $tot_small i32)
                (local $tot_probe i32)
                (local $err_oob i32)
                (local $err_bad i32)
                ;; Place sentinel at mem[272] right past 2x u64 buffer (256..272)
                (i64.store (i32.const 272) (i64.const 9999))
                (local.set $tot_small (call $ov_box (f32.const 0.0) (f32.const 0.0) (f32.const 2.0) (f32.const 2.0) (f32.const 0.0) (i32.const -1) (i32.const {all}) (i64.const 0) (i32.const 256) (i32.const 2)))
                ;; Probe capacity 0 with null pointer (snprintf sizing query)
                (local.set $tot_probe (call $ov_cap (f32.const 0.0) (f32.const 0.0) (f32.const 1.0) (f32.const 0.0) (f32.const 0.5) (i32.const -1) (i32.const {all}) (i64.const 0) (i32.const 0) (i32.const 0)))
                ;; OOB out_ptr returns -2 cleanly
                (local.set $err_oob (call $ov_box (f32.const 0.0) (f32.const 0.0) (f32.const 1.0) (f32.const 1.0) (f32.const 0.0) (i32.const -1) (i32.const {all}) (i64.const 0) (i32.const 1000000) (i32.const 2)))
                ;; Negative half_extents returns -1 cleanly
                (local.set $err_bad (call $ov_box (f32.const 0.0) (f32.const 0.0) (f32.const -1.0) (f32.const 1.0) (f32.const 0.0) (i32.const -1) (i32.const {all}) (i64.const 0) (i32.const 512) (i32.const 4)))
                (call $set_pos3
                    (local.get $ent)
                    (f32.convert_i32_s (local.get $tot_small))
                    (f32.convert_i32_s (local.get $tot_probe))
                    (f32.convert_i64_s (i64.load (i32.const 256)))
                )
                (call $set_scale3
                    (local.get $ent)
                    (f32.convert_i64_s (i64.load (i32.const 272)))
                    (f32.convert_i32_s (local.get $err_oob))
                    (f32.convert_i32_s (local.get $err_bad))
                )
            )
        )
        "#,
        all = QUERY_ALL
    );
    let wasm = wat::parse_str(wat_src).expect("valid overlap wat");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(crate::wasmi_backend::WasmiBackend::new()));
    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/ov.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let ent = world.spawn((
        Position::new(0.0, 0.0, 0.0),
        ae_plugin_api::Scale::one(),
        stack,
    ));

    let mut cache = Physics2DReadCache::new();
    cache.set_query_backend(Some(Arc::new(MockOverlapBackend {
        hits: vec![50, 10, 40, 20, 30],
    })));
    manager.extensions_mut().insert(cache);

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/ov.wasm").then(|| wasm.clone())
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

    let pos = world.get_copied::<Position>(ent).expect("Position");
    assert!(
        (pos.x - 5.0).abs() < 1e-4,
        "snprintf must return total 5 hits"
    );
    assert!(
        (pos.y - 5.0).abs() < 1e-4,
        "probe with cap=0 must return total 5 hits"
    );
    assert!(
        (pos.z - 10.0).abs() < 1e-4,
        "first written hit must be sorted smallest entity_bits (10)"
    );

    let scale = world
        .get_copied::<ae_plugin_api::Scale>(ent)
        .expect("Scale");
    assert!(
        (scale.x - 9999.0).abs() < 1e-2,
        "guard sentinel past out_cap=2 must remain untouched"
    );
    assert!(
        (scale.y + 2.0).abs() < 1e-4,
        "OOB pointer must return -2, got {}",
        scale.y
    );
    assert!(
        (scale.z + 1.0).abs() < 1e-4,
        "invalid geometry must return -1, got {}",
        scale.z
    );
}
