// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end 2D physics scripting parity, `1-Thread` vs `N-Thread` lane isolation,
//! deterministic `slot_token` verification, and lifecycle/rupture callbacks across Rhai & WASM.

use super::Physics2DRuntimeState;
use crate::core_world::CoreWorld;
use ae_ecs::{Entity, EntityCommandBuffer, World};
use ae_plugin_api::{
    Collider2D, ColliderShape2D, InterpolationMode2D, Physics2DSettings, Position, RigidBody2D,
    RigidBodyType2D, Rotation, Scale, ScriptAttachment, ScriptLanguageKind, ScriptStack,
    TransformDirty, Velocity2D,
};
use ae_scripting::{DynamicJointKind2D, ScriptManager, ScriptTickInputs};
use ae_scripting_rhai::RhaiBackend;
use ae_scripting_wasm::WASM_JOINT_FLAG_BREAK_FORCE;
use ae_scripting_wasm::wasmi_backend::WasmiBackend;
use ae_state::StateManager;

fn spawn_box_body(
    world: &mut World,
    pos: [f32; 2],
    body_type: RigidBodyType2D,
    half_extents: [f32; 2],
    is_sensor: bool,
    report_events: bool,
) -> Entity {
    let col = Collider2D {
        shape: ColliderShape2D::Cuboid {
            half_extents,
            edge_radius: 0.0,
        },
        is_sensor,
        report_collision_events: report_events,
        ..Collider2D::default()
    };
    let rb = RigidBody2D {
        body_type,
        interpolation: InterpolationMode2D::None,
        ..RigidBody2D::default()
    };
    world.spawn((
        Position::new(pos[0], pos[1], 0.0),
        Rotation::identity(),
        Scale::one(),
        TransformDirty,
        rb,
        Velocity2D::default(),
        col,
    ))
}

fn run_lane_isolation_scenario(worker_count: Option<usize>) -> (Vec<u64>, Vec<String>) {
    let mut core = CoreWorld::new();
    core.time.fixed_time_step = 1.0 / 60.0;
    core.resources.insert(Physics2DSettings {
        gravity: [0.0, 0.0],
        ..Physics2DSettings::default()
    });

    let script_a = br#"
let saw_trigger_shadow = false;
let t0 = 0;

fn on_trigger_enter(e, other) {
    set_collider_2d_enabled(e, false);
    t0 = attach_joint_2d(e, 0, #{ kind: "fixed", auto_anchor: true });
}

fn on_update(e, dt) {
    saw_trigger_shadow = (get_collider_2d_enabled(e) == false);
    let t1 = attach_joint_2d(e, 0, #{ kind: "revolute", auto_anchor: true });
    log_info("LANE_A:" + saw_trigger_shadow + ":" + t0 + ":" + t1);
}
"#;

    let script_b = br#"
fn on_update(e, dt) {
    let matches = find_by_tag("actor_a");
    let a = matches[0];
    let enabled_in_b = get_collider_2d_enabled(a);
    let t_b = attach_joint_2d(e, 0, #{ kind: "fixed", auto_anchor: true });
    log_info("LANE_B:" + enabled_in_b + ":" + t_b);
}
"#;

    let ent_a = spawn_box_body(
        &mut core.world,
        [0.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        true,
    );
    let mut stack_a = ScriptStack::new();
    stack_a.push(ScriptAttachment::new(
        1,
        "Scripts/lane_a.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let _ = core
        .world
        .insert(ent_a, (ae_plugin_api::ScriptTag::new("actor_a"), stack_a));

    let ent_b = spawn_box_body(
        &mut core.world,
        [5.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        true,
    );
    let mut stack_b = ScriptStack::new();
    let mut att_b = ScriptAttachment::new(1, "Scripts/lane_b.rhai", ScriptLanguageKind::Rhai);
    att_b.execution_order = 2;
    stack_b.push(att_b);
    let _ = core.world.insert_one(ent_b, stack_b);

    // Place sensor away from ent_a so step_single_fixed_2d does not trigger before the intra-tick probe.
    let sensor = spawn_box_body(
        &mut core.world,
        [20.0, 0.0],
        RigidBodyType2D::Fixed,
        [1.0, 1.0],
        true,
        true,
    );
    let _ = sensor;

    let mut p2d = Physics2DRuntimeState::new();
    let settings = p2d.settings_from_core(&core);
    p2d.sync_dirty_edit(&mut core.world);

    let mut mgr = ScriptManager::new();
    mgr.set_parallel_worker_count(worker_count);
    mgr.register_backend(Box::new(RhaiBackend::new()));

    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/lane_a.rhai" => Some(script_a.to_vec()),
            "Scripts/lane_b.rhai" => Some(script_b.to_vec()),
            _ => None,
        }
    };

    // Frame 1 variable initializes scripts (`on_trigger_enter` fires once Bus triggers arrive).
    p2d.begin_script_scope(&core.world, &settings, &mut mgr);
    mgr.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut core.world,
            physics: None,
            input: Some(&core.input),
            event_bus: &mut core.event_bus,
            platform: None,
        },
        &mut loader,
        core.time.fixed_time_step,
    );
    p2d.end_script_scope(
        &mut core.world,
        &settings,
        &mut core.event_bus,
        core.time.fixed_time_step,
        &mut mgr,
    );
    let init_logs = mgr.drain_logs();
    assert!(
        init_logs
            .iter()
            .all(|l| l.level != ae_scripting::ScriptLogLevel::Error),
        "unexpected script error during init frame: {init_logs:?}"
    );

    // Fixed step queues NO trigger because sensor is at x=20; TriggerEnter is then delivered
    // into fixed_update and followed by Update BEFORE end_script_scope() flushes commands!
    core.event_bus.clear();
    let mut bus_trig = ae_core::events::DynamicEventBus::new();
    bus_trig.send(ae_plugin_api::TriggerEnter2D(ae_plugin_api::PairEvent2D {
        collider_a: ent_a,
        body_a: Some(ent_a),
        collider_b: sensor,
        body_b: Some(sensor),
    }));
    mgr.queue_physics_events_from_bus(&bus_trig);

    p2d.begin_script_scope(&core.world, &settings, &mut mgr);
    mgr.step_fixed_update(
        &mut ScriptTickInputs {
            world: &mut core.world,
            physics: None,
            input: Some(&core.input),
            event_bus: &mut core.event_bus,
            platform: None,
        },
        core.time.fixed_time_step,
    );
    mgr.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut core.world,
            physics: None,
            input: Some(&core.input),
            event_bus: &mut core.event_bus,
            platform: None,
        },
        &mut loader,
        core.time.fixed_time_step,
    );
    p2d.end_script_scope(
        &mut core.world,
        &settings,
        &mut core.event_bus,
        core.time.fixed_time_step,
        &mut mgr,
    );

    let tokens: Vec<u64> = p2d
        .worlds
        .main()
        .ecs_sync
        .joints
        .dynamic_joints
        .iter()
        .map(|((_, tok), _)| *tok)
        .collect();
    let mut logs: Vec<String> = mgr.drain_logs().into_iter().map(|l| l.message).collect();
    logs.sort();
    (tokens, logs)
}

#[test]
fn test_parallel_vs_single_thread_lane_isolation_and_slot_token_parity() {
    let (toks_1t, logs_1t) = run_lane_isolation_scenario(Some(1));
    let (toks_4t, logs_4t) = run_lane_isolation_scenario(Some(4));

    assert_eq!(
        toks_1t.len(),
        5,
        "expected 5 dynamic joints (3 on A across init/trigger/frame2 + 2 on B), got {toks_1t:?}"
    );
    assert_eq!(
        toks_1t, toks_4t,
        "1-Thread vs 4-Thread dynamic joint slot_tokens MUST be bit-for-bit identical"
    );
    assert_eq!(
        logs_1t, logs_4t,
        "1-Thread vs 4-Thread lane isolation outputs MUST be bit-for-bit identical"
    );
    assert!(
        logs_1t.iter().any(|l| l.starts_with("LANE_A:true:")),
        "Script A's on_update MUST observe its own on_trigger_enter shadow in the same tick: {logs_1t:?}"
    );
    assert!(
        logs_1t.iter().any(|l| l.starts_with("LANE_B:true:")),
        "Script B MUST NOT observe Script A's un-flushed shadow even under worker_threads=1: {logs_1t:?}"
    );
}

#[test]
fn test_rhai_and_wasm_end_to_end_physics_2d_parity() {
    let mut core = CoreWorld::new();
    core.time.fixed_time_step = 1.0 / 60.0;
    core.resources.insert(Physics2DSettings {
        gravity: [0.0, -30.0],
        ..Physics2DSettings::default()
    });

    // Two static floors at x = -10 and x = +10 so Rhai actor & WASM actor run side by side.
    let floor_l = spawn_box_body(
        &mut core.world,
        [-10.0, -1.0],
        RigidBodyType2D::Fixed,
        [3.0, 0.5],
        false,
        true,
    );
    let floor_r = spawn_box_body(
        &mut core.world,
        [10.0, -1.0],
        RigidBodyType2D::Fixed,
        [3.0, 0.5],
        false,
        true,
    );
    let _ = (floor_l, floor_r);

    let rhai_actor = spawn_box_body(
        &mut core.world,
        [-10.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        true,
    );
    let mut r_stack = ScriptStack::new();
    r_stack.push(ScriptAttachment::new(
        1,
        "Scripts/parity_actor.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let _ = core.world.insert_one(rhai_actor, r_stack);

    let wasm_actor = spawn_box_body(
        &mut core.world,
        [10.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        true,
    );
    let mut w_stack = ScriptStack::new();
    w_stack.push(ScriptAttachment::new(
        1,
        "Scripts/parity_actor.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let _ = core.world.insert_one(wasm_actor, w_stack);

    let rhai_src = br#"
let attached = false;
let col_stay = 0;
let broke = false;

fn on_collision_stay(e, o, n, imp) { col_stay += 1; }
fn on_joint_broken_2d(e, c, jid, pf, pt) { broke = true; }

fn on_fixed_update(e, dt) {
    if !attached {
        let tok = attach_joint_2d(e, 0, #{ kind: "fixed", auto_anchor: true, break_force: 1.0 });
        attached = tok > 0;
    }
    if col_stay > 0 && broke {
        log_info("RHAI_PARITY_OK:" + col_stay);
    }
}
"#;

    let mut desc = [0u8; 100];
    desc[0..4].copy_from_slice(&1u32.to_le_bytes());
    desc[4..8].copy_from_slice(&(DynamicJointKind2D::Fixed as u32).to_le_bytes());
    desc[8..12].copy_from_slice(&WASM_JOINT_FLAG_BREAK_FORCE.to_le_bytes());
    desc[12..16].copy_from_slice(&1u32.to_le_bytes()); // auto_anchor = true
    desc[52..56].copy_from_slice(&1.0f32.to_le_bytes()); // break_force = 1.0 N
    let mut hex = String::new();
    for &byte in &desc {
        use std::fmt::Write;
        let _ = write!(&mut hex, "\\{byte:02x}");
    }

    let wasm_wat = wat::parse_str(format!(
        r#"
        (module
            (import "aeon" "ae_p2d_attach_joint" (func $attach (param i64 i64 i32 i32) (result i64)))
            (import "aeon" "ae_set_scale" (func $set_scale3 (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (data (i32.const 1024) "{hex}")
            (global $attached (mut i32) (i32.const 0))
            (global $col_stay (mut i32) (i32.const 0))
            (global $broke (mut i32) (i32.const 0))
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 2048))
            (func (export "ae_on_collision_stay") (param $e i64) (param $o i64) (param $nx f32) (param $ny f32) (param $nz f32) (param $imp f32)
                (global.set $col_stay (i32.add (global.get $col_stay) (i32.const 1)))
            )
            (func (export "ae_on_joint_broken_2d") (param $e i64) (param $c i64) (param $jid i64) (param $pf f32) (param $pt f32)
                (global.set $broke (i32.const 1))
            )
            (func (export "ae_on_fixed_update") (param $e i64) (param $dt f32)
                (if (i32.eqz (global.get $attached))
                    (then
                        (drop (call $attach (local.get $e) (i64.const 0) (i32.const 1024) (i32.const 100)))
                        (global.set $attached (i32.const 1))
                    )
                )
                (call $set_scale3
                    (local.get $e)
                    (f32.convert_i32_s (global.get $col_stay))
                    (f32.convert_i32_s (global.get $broke))
                    (f32.const 1.0)
                )
            )
        )
        "#
    ))
    .expect("valid parity wat");

    let mut p2d = Physics2DRuntimeState::new();
    let settings = p2d.settings_from_core(&core);
    p2d.sync_dirty_edit(&mut core.world);

    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(RhaiBackend::new()));
    mgr.register_backend(Box::new(WasmiBackend::new()));

    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/parity_actor.rhai" => Some(rhai_src.to_vec()),
            "Scripts/parity_actor.wasm" => Some(wasm_wat.clone()),
            _ => None,
        }
    };

    let mut state = StateManager::new();
    let mut kcc_buf = EntityCommandBuffer::new();

    // Instantiate scripts before stepping physics.
    p2d.begin_script_scope(&core.world, &settings, &mut mgr);
    mgr.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut core.world,
            physics: None,
            input: Some(&core.input),
            event_bus: &mut core.event_bus,
            platform: None,
        },
        &mut loader,
        core.time.fixed_time_step,
    );
    p2d.end_script_scope(
        &mut core.world,
        &settings,
        &mut core.event_bus,
        core.time.fixed_time_step,
        &mut mgr,
    );

    // Run 6 fixed steps: step 1 attaches break_force=1.0 fixed joint under g=-30, then joint ruptures ->
    // body falls onto floor -> CollisionEnter then CollisionStay fires on subsequent steps.
    for _ in 0..6 {
        p2d.step_single_fixed_2d(&mut core, &settings, &mut mgr, &mut state, &mut kcc_buf);
    }

    let logs: Vec<String> = mgr.drain_logs().into_iter().map(|l| l.message).collect();
    assert!(
        logs.iter().any(|m| m.starts_with("RHAI_PARITY_OK:")),
        "Rhai actor must break dynamic joint (break_force=1.0) and receive on_collision_stay: {logs:?}"
    );
    let w_scale = core
        .world
        .get_copied::<Scale>(wasm_actor)
        .expect("WASM actor Scale");
    assert!(
        w_scale.x >= 1.0 && (w_scale.y - 1.0).abs() < 1e-4,
        "WASM actor must match Rhai parity (col_stay>=1, broke=1), got ({}, {})",
        w_scale.x,
        w_scale.y
    );
}

#[test]
fn test_rhai_and_wasm_collider_size_offset_and_gravity_scale_parity() {
    let mut core = CoreWorld::new();
    core.resources.insert(Physics2DSettings {
        gravity: [0.0, -10.0],
        ..Default::default()
    });

    let rhai_ent = spawn_box_body(
        &mut core.world,
        [-10.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    let mut r_stack = ScriptStack::new();
    r_stack.push(ScriptAttachment::new(
        1,
        "Scripts/col_ctrl.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let _ = core.world.insert_one(rhai_ent, r_stack);

    let wasm_ent = spawn_box_body(
        &mut core.world,
        [10.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    let mut w_stack = ScriptStack::new();
    w_stack.push(ScriptAttachment::new(
        1,
        "Scripts/col_ctrl.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let _ = core.world.insert_one(wasm_ent, w_stack);

    let rhai_src = br#"
fn on_start(e) {
    set_collider_2d_size(e, 3.0, 4.0);
    set_collider_2d_offset(e, 1.5, -0.5);
    set_gravity_scale_2d(e, -2.5);
    // Negative rejection: invalid size must not overwrite shadow.
    set_collider_2d_size(e, -1.0, 2.0);
    let sz = get_collider_2d_size(e);
    let off = get_collider_2d_offset(e);
    let gs = get_gravity_scale_2d(e);
    set_scale(e, sz.x + off.x, sz.y + off.y, gs);
}
"#;
    let wasm_wat = wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_p2d_set_collider_size" (func $set_sz (param i64 f32 f32)))
            (import "aeon" "ae_p2d_get_collider_size" (func $get_sz (param i64 i32) (result i32)))
            (import "aeon" "ae_p2d_set_collider_offset" (func $set_off (param i64 f32 f32)))
            (import "aeon" "ae_p2d_get_collider_offset" (func $get_off (param i64 i32) (result i32)))
            (import "aeon" "ae_p2d_set_gravity_scale" (func $set_gs (param i64 f32)))
            (import "aeon" "ae_p2d_get_gravity_scale" (func $get_gs (param i64 i32) (result i32)))
            (import "aeon" "ae_set_scale" (func $set_scale (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_on_start") (param $e i64)
                (call $set_sz (local.get $e) (f32.const 3.0) (f32.const 4.0))
                (call $set_off (local.get $e) (f32.const 1.5) (f32.const -0.5))
                (call $set_gs (local.get $e) (f32.const -2.5))
                ;; Negative rejection: zero width must not pollute shadow.
                (call $set_sz (local.get $e) (f32.const 0.0) (f32.const 9.0))
                (drop (call $get_sz (local.get $e) (i32.const 64)))
                (drop (call $get_off (local.get $e) (i32.const 96)))
                (drop (call $get_gs (local.get $e) (i32.const 128)))
                (call $set_scale
                    (local.get $e)
                    (f32.add (f32.load (i32.const 64)) (f32.load (i32.const 96)))
                    (f32.add (f32.load (i32.const 68)) (f32.load (i32.const 100)))
                    (f32.load (i32.const 128))
                )
            )
        )
        "#,
    )
    .expect("valid col_ctrl wat");

    let mut p2d = Physics2DRuntimeState::new();
    let settings = p2d.settings_from_core(&core);
    p2d.sync_dirty_edit(&mut core.world);
    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(RhaiBackend::new()));
    mgr.register_backend(Box::new(WasmiBackend::new()));
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/col_ctrl.rhai" => Some(rhai_src.to_vec()),
            "Scripts/col_ctrl.wasm" => Some(wasm_wat.clone()),
            _ => None,
        }
    };
    let mut state = StateManager::new();
    let mut kcc_buf = EntityCommandBuffer::new();

    p2d.begin_script_scope(&core.world, &settings, &mut mgr);
    mgr.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut core.world,
            physics: None,
            input: Some(&core.input),
            event_bus: &mut core.event_bus,
            platform: None,
        },
        &mut loader,
        core.time.fixed_time_step,
    );
    p2d.end_script_scope(
        &mut core.world,
        &settings,
        &mut core.event_bus,
        core.time.fixed_time_step,
        &mut mgr,
    );
    for _ in 0..3 {
        p2d.step_single_fixed_2d(&mut core, &settings, &mut mgr, &mut state, &mut kcc_buf);
    }
    p2d.worlds
        .main_mut()
        .sync_physics_to_ecs(&mut core.world, 1.0, 0.0);

    let logs: Vec<String> = mgr.drain_logs().into_iter().map(|l| l.message).collect();
    for ent in [rhai_ent, wasm_ent] {
        let sc = core.world.get_copied::<Scale>(ent).unwrap();
        assert_eq!(sc.x, 4.5, "logs={logs:?}");
        assert_eq!(sc.y, 3.5);
        assert_eq!(sc.z, -2.5);
        let pos = core.world.get_copied::<Position>(ent).unwrap();
        assert!(pos.y > 0.0, "negative gravity_scale accelerates upward");
        let col = core.world.get_cloned::<Collider2D>(ent).unwrap();
        assert_eq!(col.shape.planar_size(), Some([3.0, 4.0]));
        assert_eq!(col.offset, [1.5, -0.5]);
        let rb = core.world.get_copied::<RigidBody2D>(ent).unwrap();
        assert_eq!(rb.gravity_scale, -2.5);
    }
}
