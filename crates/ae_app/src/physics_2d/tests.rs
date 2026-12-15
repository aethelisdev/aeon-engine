// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless end-to-end integration tests for [`Physics2DRuntimeState`]:
//! fixed-timestep `max_steps_per_frame` capping, `ScriptManual` mode, render interpolation,
//! live Rhai + WASM FIFO & spatial queries (`raycast_2d`, `overlap_point_2d`, `is_touching_2d`),
//! and `CollisionEnter2D` callback delivery.

use super::Physics2DRuntimeState;
use crate::core_world::CoreWorld;
use ae_ecs::{EntityCommandBuffer, World};
use ae_plugin_api::{
    Collider2D, ColliderShape2D, CollisionEnter2D, InterpolationMode2D, Joint2D, JointKind2D,
    Physics2DSettings, PhysicsSimulationMode2D, Position, RigidBody2D, RigidBodyType2D, Rotation,
    Scale, ScriptAttachment, ScriptLanguageKind, ScriptStack, TransformDirty, Velocity2D,
};
use ae_scripting::{Physics2DReadCache, Physics2DScriptCommand, ScriptManager, ScriptTickInputs};
use ae_scripting_rhai::RhaiBackend;
use ae_scripting_wasm::wasmi_backend::WasmiBackend;
use ae_state::StateManager;

fn spawn_box_body(
    world: &mut World,
    pos: [f32; 2],
    body_type: RigidBodyType2D,
    half_extents: [f32; 2],
    interpolation: InterpolationMode2D,
    report_events: bool,
) -> ae_ecs::Entity {
    let col = Collider2D {
        shape: ColliderShape2D::Cuboid {
            half_extents,
            edge_radius: 0.0,
        },
        report_collision_events: report_events,
        ..Collider2D::default()
    };
    let rb = RigidBody2D {
        body_type,
        interpolation,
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

#[test]
fn test_mode2d_fixed_step_max_steps_and_interpolation() {
    let mut core = CoreWorld::new();
    core.time.fixed_time_step = 1.0 / 60.0;
    core.resources.insert(Physics2DSettings {
        gravity: [0.0, 0.0],
        max_steps_per_frame: 2,
        substeps: 2,
        ..Physics2DSettings::default()
    });

    let body = spawn_box_body(
        &mut core.world,
        [0.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        InterpolationMode2D::Interpolate,
        false,
    );
    if let Ok(vel) = core.world.get_mut::<Velocity2D>(body) {
        vel.linear = [60.0, 0.0];
    }

    let mut p2d = Physics2DRuntimeState::new();
    let mut mgr = ScriptManager::new();
    let mut state = StateManager::new();
    let mut kcc_buf = EntityCommandBuffer::new();

    // Feed 5.5 steps worth of frame delta -> must cap at max_steps_per_frame = 2 and leave 0.5 residual alpha.
    core.time.tick_with_delta(5.5 * core.time.fixed_time_step);
    let (_p_ms, _s_ms, outcome) =
        p2d.step_fixed_frame(&mut core, &mut mgr, &mut state, true, false, &mut kcc_buf);
    assert_eq!(outcome.steps_executed, 2);
    assert!(outcome.capped_by_max_steps);
    assert!((outcome.render_alpha - 0.5).abs() < 1e-3);

    // Drain any residual accumulator cleanly before running an exact 1-step + 0.5-step interpolation test.
    core.time.accumulator = 0.0;

    // Next tiny delta produces fractional accumulator with 0 fixed steps -> Interpolate places visual pose strictly between steps.
    p2d.apply_script_commands(
        &mut core.world,
        &Physics2DSettings::default(),
        &mut core.event_bus,
        core.time.fixed_time_step,
        &[Physics2DScriptCommand::SetVelocity2D {
            entity_bits: body.to_bits().get(),
            linear: [60.0, 0.0],
            angular: 0.0,
        }],
    );
    core.time.tick_with_delta(core.time.fixed_time_step);
    p2d.step_fixed_frame(&mut core, &mut mgr, &mut state, true, false, &mut kcc_buf);
    let pos_at_alpha0 = core.world.get_copied::<Position>(body).expect("pos").x;

    core.time.tick_with_delta(0.5 * core.time.fixed_time_step);
    let (_, _, half_outcome) =
        p2d.step_fixed_frame(&mut core, &mut mgr, &mut state, true, false, &mut kcc_buf);
    assert_eq!(half_outcome.steps_executed, 0);
    assert!((half_outcome.render_alpha - 0.5).abs() < 0.05);
    let pos_interp = core.world.get_copied::<Position>(body).expect("pos").x;
    let curr_physics_x = p2d
        .worlds
        .main()
        .ecs_sync
        .pose_tracker
        .interp_poses
        .get(&body.to_bits().get())
        .expect("interp pose")
        .curr_pos
        .x;
    assert!(
        pos_interp > pos_at_alpha0 && pos_interp < curr_physics_x,
        "Interpolate mode must advance smoothly between alpha=0 ({pos_at_alpha0}) and curr_isometry ({curr_physics_x}), got {pos_interp}"
    );
}

#[test]
fn test_mode2d_rhai_and_wasm_live_queries_fifo_target_joint_and_collisions() {
    let mut core = CoreWorld::new();
    core.time.fixed_time_step = 1.0 / 60.0;
    core.resources.insert(Physics2DSettings {
        gravity: [0.0, 0.0],
        simulation_mode: PhysicsSimulationMode2D::ScriptManual,
        auto_sync_transforms: true,
        ..Physics2DSettings::default()
    });

    // Wall collider at x = 4.0, moving sensor/solid probe at x = 0.0, and target-joint follower at y = 5.0.
    let wall = spawn_box_body(
        &mut core.world,
        [4.0, 0.0],
        RigidBodyType2D::Fixed,
        [0.5, 2.0],
        InterpolationMode2D::None,
        true,
    );
    let wall_bits = wall.to_bits().get();

    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/mover_2d.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let mut mover = spawn_box_body(
        &mut core.world,
        [0.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        InterpolationMode2D::None,
        true,
    );
    let _ = core.world.insert_one(mover, stack);
    let _ = core.world.insert_one(
        mover,
        Joint2D {
            kind: JointKind2D::Target {
                local_anchor: [0.0, 0.0],
                target: [0.0, 0.0],
                max_force: 500.0,
                frequency_hz: 6.0,
                damping_ratio: 1.0,
            },
            ..Joint2D::default()
        },
    );

    let rhai_src = br#"
fn on_update(e, dt) {
    let hit = raycast_2d(0.0, 0.0, 1.0, 0.0, 10.0, -1, e, false);
    let ov = overlap_point_2d(4.0, 0.0, -1, false);
    set_target_joint_2d(e, 3.0, 0.0);
    set_velocity_2d(e, 10.0, 0.0, 0.0);
    let v = get_velocity_2d(e);
    let tj = get_target_joint_2d(e);
    log_info("RAY:" + hit.hit + ":" + hit.entity.bits() + ":OV:" + ov.len() + ":V:" + v.x + ":TJ:" + tj.x);
    physics_2d_step(dt);
}

fn on_collision_enter(e, other, _normal, _impulse) {
    log_info("COL2D:" + other.bits());
}
"#;

    let wasm_wat = wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_p2d_raycast" (func $ray2 (param f32 f32 f32 f32 f32 i32 i64 i32 i32) (result i32)))
            (import "aeon" "ae_p2d_set_velocity" (func $set_vel2 (param i64 f32 f32 f32)))
            (import "aeon" "ae_p2d_get_velocity" (func $get_vel2 (param i64 i32) (result i32)))
            (import "aeon" "ae_set_position" (func $set_pos3 (param i64 f32 f32 f32)))
            (memory (export "memory") 1)
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                ;; Cast ray from (1.0, 0.0) along +X toward wall (x=4.0, half=0.5 -> face at 3.5 -> dist=2.5)
                (drop (call $ray2 (f32.const 1.0) (f32.const 0.0) (f32.const 1.0) (f32.const 0.0) (f32.const 10.0) (i32.const -1) (local.get $e) (i32.const 0) (i32.const 256)))
                ;; Set velocity and verify write-through read into mem[320]
                (call $set_vel2 (local.get $e) (f32.const 4.25) (f32.const 0.0) (f32.const 0.0))
                (drop (call $get_vel2 (local.get $e) (i32.const 320)))
                ;; Store distance + shadowed vx into Position.x / Position.y of probe entity
                (call $set_pos3 (local.get $e) (f32.load (i32.const 296)) (f32.load (i32.const 320)) (f32.const 0.0))
            )
        )
        "#,
    )
    .expect("wat");

    let mut wasm_stack = ScriptStack::new();
    wasm_stack.push(ScriptAttachment::new(
        2,
        "Scripts/probe_2d.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let wasm_probe = core
        .world
        .spawn((Position::new(-2.0, 0.0, 0.0), wasm_stack));

    let mut p2d = Physics2DRuntimeState::new();
    let settings = p2d.settings_from_core(&core);
    p2d.sync_dirty_edit(&mut core.world);

    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(WasmiBackend::new()));
    mgr.register_backend(Box::new(RhaiBackend::new()));

    let mut loader = |path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/mover_2d.rhai" => Some(rhai_src.to_vec()),
            "Scripts/probe_2d.wasm" => Some(wasm_wat.clone()),
            _ => None,
        }
    };

    // Frame 1: `ScriptManual` fixed step does 0 steps automatically; `step_variable_frame` runs
    // both WASM + Rhai scripts inside live 2D query scope and drains `StepManual2D`!
    let mut state = StateManager::new();
    let mut kcc_buf = EntityCommandBuffer::new();
    core.time.tick_with_delta(1.0 / 60.0);
    let (_, _, manual_outcome) =
        p2d.step_fixed_frame(&mut core, &mut mgr, &mut state, true, false, &mut kcc_buf);
    assert_eq!(manual_outcome.steps_executed, 0);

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
        1.0 / 60.0,
    );
    p2d.end_script_scope(
        &mut core.world,
        &settings,
        &mut core.event_bus,
        1.0 / 60.0,
        &mut mgr,
    );

    let logs: Vec<String> = mgr.drain_logs().into_iter().map(|l| l.message).collect();
    assert!(
        logs.iter()
            .any(|m| m == &format!("RAY:true:{wall_bits}:OV:1:V:10.0:TJ:3.0")),
        "expected Rhai live 2D raycast/overlap + write-through log, got {logs:?}"
    );

    let probe_pos = core
        .world
        .get_copied::<Position>(wasm_probe)
        .expect("probe pos");
    assert!(
        (probe_pos.x - 2.5).abs() < 1e-2,
        "WASM 2D raycast distance from x=1.0 to wall at x=4.0 (half=0.5) must be 2.5, got {}",
        probe_pos.x
    );
    assert!((probe_pos.y - 4.25).abs() < 1e-4);

    // Move mover directly into overlap with wall and trigger manual step -> CollisionEnter2D reaches Rhai!
    p2d.apply_script_commands(
        &mut core.world,
        &settings,
        &mut core.event_bus,
        1.0 / 60.0,
        &[
            Physics2DScriptCommand::MovePosition2D {
                entity_bits: mover.to_bits().get(),
                position: [3.2, 0.0],
            },
            Physics2DScriptCommand::StepManual2D { dt: 1.0 / 60.0 },
        ],
    );
    assert!(
        core.event_bus
            .inspect_events::<CollisionEnter2D>()
            .is_some_and(|evs| !evs.is_empty()),
        "manual 2D collision step must publish CollisionEnter2D"
    );
    mgr.queue_physics_events_from_bus(&core.event_bus);
    p2d.begin_script_scope(&core.world, &settings, &mut mgr);
    mgr.step_fixed_update(
        &mut ScriptTickInputs {
            world: &mut core.world,
            physics: None,
            input: Some(&core.input),
            event_bus: &mut core.event_bus,
            platform: None,
        },
        1.0 / 60.0,
    );
    p2d.end_script_scope(
        &mut core.world,
        &settings,
        &mut core.event_bus,
        1.0 / 60.0,
        &mut mgr,
    );

    let col_logs: Vec<String> = mgr.drain_logs().into_iter().map(|l| l.message).collect();
    assert!(
        col_logs.iter().any(|m| m == &format!("COL2D:{wall_bits}")),
        "expected CollisionEnter2D callback in Rhai script, got {col_logs:?}"
    );

    // Mode reset clears cache + rebuilds clean world without leftover Play state.
    p2d.reset_for_mode_transition(&mut core.world, mgr.extensions_mut());
    assert!(
        mgr.extensions()
            .get::<Physics2DReadCache>()
            .and_then(|c| c.query_backend())
            .is_none()
    );
    let _ = &mut mover;
}
