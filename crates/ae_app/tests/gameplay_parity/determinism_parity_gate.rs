// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Automated determinism, snapshot save/restore bit-equality, dual-engine Rhai <-> WASM
//! (`Wasmi` / `Wasmtime`) runtime parity, and API inventory gate for 2D gameplay subsystems.

use super::harness::{ParityHarness, WasmJointDescInput, encode_wasm_joint_desc_v1_wat};
use super::sprite_animator::build_combat_controller;
use ae_2d::physics::DynamicJointKind2D;
use ae_app::WasmVmPreference;
use ae_ecs::Entity;
use ae_plugin_api::{
    Animator, AssetGuid, Position, RigidBodyType2D, Rotation, Scale, ScriptLanguageKind,
    SpriteRenderer,
};
use ae_scripting::AnimatorReadCache;
use ae_scripting_wasm::{
    WASM_JOINT_FLAG_BREAK_FORCE, WASM_JOINT_FLAG_LOCAL_ANCHOR_B, WASM_JOINT_FLAG_SPRING,
};
use std::path::Path;

const PARALLEL_WORKER_RHAI: &str = r#"
let tick = 0;

fn on_update(e, dt) {
    tick += 1;
    if tick == 1 {
        sprite_set_flip_x(e, true);
        sprite_set_tint(e, 1.5, 0.8, 0.4, 0.9);
        anim_set_float(e, "speedMul", 2.0);
        anim_set_trigger(e, "Attack");
        let tok = attach_joint_2d(e, 0, #{
            kind: "spring",
            auto_anchor: false,
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 3.0],
            rest_length: 1.5,
            frequency: 5.0,
            damping_ratio: 0.7
        });
        if tok <= 0 || !is_joint_2d_alive(e, tok) {
            log_info("ERROR: parallel attach failed");
            return;
        }
        apply_impulse_2d(e, 3.5, 2.0);
    } else if tick == 6 {
        apply_impulse_2d(e, -1.25, 0.75);
    }
}
"#;

const SNAPSHOT_DRIVER_RHAI: &str = r#"
let tick = 0;
let tok_spring = 0;
let tok_target = 0;
let tok_rev = 0;

fn on_update(e, dt) {
    tick += 1;
    if tick == 1 {
        tok_spring = attach_joint_2d(e, 0, #{
            kind: "spring",
            auto_anchor: false,
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 4.0],
            rest_length: 1.5,
            frequency: 5.0,
            damping_ratio: 0.7
        });
        tok_target = attach_joint_2d(e, 0, #{
            kind: "target",
            auto_anchor: false,
            target_point: [2.5, 2.0],
            frequency: 6.0,
            damping_ratio: 0.8,
            max_force: 400.0
        });
        tok_rev = attach_joint_2d(e, 0, #{
            kind: "revolute",
            auto_anchor: true,
            enable_motor: true,
            motor_speed: 4.0,
            max_motor_torque: 120.0,
            break_force: 5000.0
        });
    } else if tick == 20 && tok_target > 0 {
        set_target_joint_2d(e, tok_target, 5.0, 2.5);
        apply_impulse_2d(e, 1.5, 0.5);
    }
}
"#;

const SLEEPER_RHAI: &str = r#"
let tick = 0;
fn on_update(e, dt) {
    tick += 1;
    if tick == 2 {
        sleep_2d(e);
    }
}
"#;

const DUAL_PARITY_RHAI: &str = r#"
let tick = 0;
let tok = 0;

fn on_update(e, dt) {
    tick += 1;
    if tick == 2 {
        let ok = sprite_set_texture(e, "hero.png");
        sprite_set_flip_x(e, true);
        sprite_set_size(e, 3.0, 2.5);
        sprite_set_tint(e, 1.5, 0.8, 0.4, 0.9);
        anim_set_float(e, "speedMul", 2.0);
        anim_set_trigger(e, "Attack");
        let eff = anim_state_effective_duration(e, 0, "Attack");
        tok = attach_joint_2d(e, 0, #{
            kind: "spring",
            auto_anchor: false,
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 3.0],
            rest_length: 1.5,
            frequency: 5.0,
            damping_ratio: 0.7,
            break_force: 500.0
        });
        apply_impulse_2d(e, 4.0, 1.5);
        if !ok || tok <= 0 || eff != 1.0 {
            log_info("ERROR: rhai dual setup");
            return;
        }
        log_info("STEP1_OK");
    } else if tick == 5 {
        let hits = overlap_box_2d(1.5, 0.0, 1.5, 1.5, 0.0, -1, 2);
        if hits.len() == 1 && is_joint_2d_alive(e, tok) {
            log_info("OVERLAP_OK");
        } else {
            log_info("ERROR: rhai dual overlap");
        }
    }
}
"#;

fn build_dual_parity_wasm() -> Vec<u8> {
    let desc_data = encode_wasm_joint_desc_v1_wat(WasmJointDescInput {
        kind: DynamicJointKind2D::Spring,
        flags: WASM_JOINT_FLAG_LOCAL_ANCHOR_B
            | WASM_JOINT_FLAG_SPRING
            | WASM_JOINT_FLAG_BREAK_FORCE,
        auto_anchor: false,
        local_anchor_a: [0.0, 0.0],
        local_anchor_b: [0.0, 3.0],
        rest_length: 1.5,
        frequency: 5.0,
        damping_ratio: 0.7,
        break_force: 500.0,
        ..Default::default()
    });
    let wat_src = format!(
        r#"(module
            (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
            (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_sprite_set_texture" (func $set_tex (param i64 i32 i32) (result i32)))
            (import "aeon" "ae_sprite_set_flip_x" (func $set_flip_x (param i64 i32)))
            (import "aeon" "ae_sprite_set_size" (func $set_size (param i64 f32 f32)))
            (import "aeon" "ae_sprite_set_tint" (func $set_tint (param i64 f32 f32 f32 f32)))
            (import "aeon" "ae_anim_set_float" (func $anim_f32 (param i64 i32 f32)))
            (import "aeon" "ae_anim_set_trigger" (func $anim_trig (param i64 i32)))
            (import "aeon" "ae_anim_state_effective_duration" (func $anim_eff (param i64 i32 i32 i32) (result f32)))
            (import "aeon" "ae_p2d_attach_joint" (func $attach (param i64 i64 i32 i32) (result i64)))
            (import "aeon" "ae_p2d_is_joint_alive" (func $alive (param i64 i64) (result i32)))
            (import "aeon" "ae_p2d_apply_impulse" (func $impulse (param i64 f32 f32)))
            (import "aeon" "ae_p2d_overlap_box" (func $overlap_box (param f32 f32 f32 f32 f32 i32 i32 i64 i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "hero.png\00Attack\00STEP1_OK\00OVERLAP_OK\00ERROR\00")
            (data (i32.const 128) "speedMul\00")
            (data (i32.const 256) "{desc_data}")
            (global $tick (mut i32) (i32.const 0))
            (global $tok (mut i64) (i64.const 0))
            (func $log (param $p i32) (param $l i32)
                (call $log_at (i32.const 1) (local.get $p) (local.get $l) (i32.const 0) (i32.const 0) (i32.const 0))
            )
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                (local $ok i32)
                (local $eff f32)
                (local $hits i32)
                (local $sym_spd i32)
                (local $sym_atk i32)
                (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
                (if (i32.eq (global.get $tick) (i32.const 2))
                    (then
                        (local.set $sym_spd (call $intern (i32.const 128) (i32.const 8)))
                        (local.set $sym_atk (call $intern (i32.const 73) (i32.const 6)))
                        (local.set $ok (call $set_tex (local.get $e) (i32.const 64) (i32.const 8)))
                        (call $set_flip_x (local.get $e) (i32.const 1))
                        (call $set_size (local.get $e) (f32.const 3.0) (f32.const 2.5))
                        (call $set_tint (local.get $e) (f32.const 1.5) (f32.const 0.8) (f32.const 0.4) (f32.const 0.9))
                        (call $anim_f32 (local.get $e) (local.get $sym_spd) (f32.const 2.0))
                        (call $anim_trig (local.get $e) (local.get $sym_atk))
                        (local.set $eff (call $anim_eff (local.get $e) (i32.const 0) (i32.const 73) (i32.const 6)))
                        (global.set $tok (call $attach (local.get $e) (i64.const 0) (i32.const 256) (i32.const 100)))
                        (call $impulse (local.get $e) (f32.const 4.0) (f32.const 1.5))
                        (if (i32.or (i32.eqz (local.get $ok))
                                (i32.or (i64.le_s (global.get $tok) (i64.const 0))
                                        (f32.ne (local.get $eff) (f32.const 1.0))))
                            (then (call $log (i32.const 100) (i32.const 5)) (return))
                        )
                        (call $log (i32.const 80) (i32.const 8))
                    )
                )
                (if (i32.eq (global.get $tick) (i32.const 5))
                    (then
                        (local.set $hits (call $overlap_box
                            (f32.const 1.5) (f32.const 0.0)
                            (f32.const 1.5) (f32.const 1.5)
                            (f32.const 0.0) (i32.const -1) (i32.const 2) (i64.const 0)
                            (i32.const 512) (i32.const 8)))
                        (if (i32.and (i32.eq (local.get $hits) (i32.const 1))
                                     (call $alive (local.get $e) (global.get $tok)))
                            (then (call $log (i32.const 89) (i32.const 10)))
                            (else (call $log (i32.const 100) (i32.const 5)))
                        )
                    )
                )
            )
        )"#
    );
    wat::parse_str(&wat_src).expect("valid dual parity WAT")
}

struct ParallelRunOutcome {
    joint_tokens: Vec<(u64, u64)>,
    body_bits: Vec<(u64, [u32; 4])>,
    anim_bits: Vec<(u64, u64, u32, u32, u32)>,
    snapshot: Vec<u8>,
}

fn run_parallel_determinism(workers: usize) -> ParallelRunOutcome {
    let mut h = ParityHarness::new([0.0, -9.81], 60.0);
    h.sim
        .script_manager
        .set_parallel_worker_count(Some(workers));
    let ctrl_guid = AssetGuid::from_raw(u128::from(0xA04C_1001_u32));
    h.register_controller(ctrl_guid, &build_combat_controller());
    h.register_script("worker.rhai", PARALLEL_WORKER_RHAI.as_bytes().to_vec());

    let mut entities = Vec::with_capacity(6);
    for idx in 0..6_i32 {
        let e = h.spawn_box_2d(
            [idx as f32 * 2.0, 1.5],
            RigidBodyType2D::Dynamic,
            [0.5, 0.5],
            false,
            false,
        );
        let _ = h.core.world.insert(
            e,
            (
                SpriteRenderer::default(),
                Animator::with_controller(ctrl_guid),
            ),
        );
        h.attach_script_with(
            e,
            (idx + 1) as u64,
            "worker.rhai",
            ScriptLanguageKind::Rhai,
            idx,
            true,
        );
        entities.push(e);
    }
    h.sync_initial_2d();

    for _ in 0..16 {
        h.step_frame(0.017);
        let logs = h.drain_log_messages();
        assert!(
            !logs.iter().any(|l| l.starts_with("ERROR")),
            "worker script failure (workers={workers}): {logs:?}"
        );
    }

    let anim_cache = h
        .sim
        .script_manager
        .extensions()
        .get::<AnimatorReadCache>()
        .expect("AnimatorReadCache");
    let mut body_bits = Vec::with_capacity(entities.len());
    let mut anim_bits = Vec::with_capacity(entities.len());
    for e in entities {
        let (pos, vel) = h.body_pos_vel_2d(e).expect("worker body");
        body_bits.push((
            e.to_bits().get(),
            [
                pos[0].to_bits(),
                pos[1].to_bits(),
                vel[0].to_bits(),
                vel[1].to_bits(),
            ],
        ));
        let frame = anim_cache
            .layer_state(e.to_bits().get(), 0)
            .expect("worker anim layer");
        anim_bits.push((
            e.to_bits().get(),
            frame.state_hash,
            frame.normalized_time.to_bits(),
            frame.transition_progress.to_bits(),
            frame.loop_count,
        ));
    }

    ParallelRunOutcome {
        joint_tokens: h.dynamic_joint_tokens(),
        body_bits,
        anim_bits,
        snapshot: h.capture_physics_2d_snapshot(),
    }
}

fn spawn_snapshot_harness() -> (ParityHarness, Entity, Entity) {
    let mut h = ParityHarness::new([0.0, -9.81], 60.0);
    h.register_script("driver.rhai", SNAPSHOT_DRIVER_RHAI.as_bytes().to_vec());
    h.register_script("sleeper.rhai", SLEEPER_RHAI.as_bytes().to_vec());

    let driver = h.spawn_box_2d(
        [1.0, 2.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    h.attach_script(driver, 1, "driver.rhai", ScriptLanguageKind::Rhai);

    let sleeper = h.spawn_box_2d(
        [6.0, 1.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    h.attach_script(sleeper, 2, "sleeper.rhai", ScriptLanguageKind::Rhai);

    let _floor = h.spawn_box_2d(
        [6.0, -2.0],
        RigidBodyType2D::Fixed,
        [10.0, 0.5],
        false,
        false,
    );
    h.sync_initial_2d();
    (h, driver, sleeper)
}

#[test]
fn parallel_worker_count_one_vs_four_is_bit_identical() {
    let single = run_parallel_determinism(1);
    let quad = run_parallel_determinism(4);
    assert_eq!(single.joint_tokens.len(), 6);
    assert_eq!(single.joint_tokens, quad.joint_tokens);
    assert_eq!(single.body_bits, quad.body_bits);
    assert_eq!(single.anim_bits, quad.anim_bits);
    assert_eq!(single.snapshot, quad.snapshot);
}

#[test]
fn physics_2d_snapshot_capture_and_restore_is_bit_identical() {
    let (mut h_ref, driver_ref, _) = spawn_snapshot_harness();
    for _ in 0..15 {
        h_ref.step_frame(0.017);
    }
    let snap_15 = h_ref.capture_physics_2d_snapshot();
    for _ in 15..45 {
        h_ref.step_frame(0.017);
    }
    let snap_45_ref = h_ref.capture_physics_2d_snapshot();
    let ref_pose = h_ref.body_pos_vel_2d(driver_ref).expect("ref driver pose");

    let (mut h_res, driver_res, _) = spawn_snapshot_harness();
    for _ in 0..15 {
        h_res.step_frame(0.017);
    }
    // Intentionally perturb the physics world before restoring `snap_15` without advancing
    // ECS fixed-step cadence or script counters, proving restore resets the entire physics world.
    let rogue_handle = h_res
        .sim
        .physics_2d
        .worlds
        .main()
        .ecs_sync
        .entity_to_body
        .get(&driver_res.to_bits().get())
        .copied()
        .expect("driver handle");
    if let Some(rb) = h_res
        .sim
        .physics_2d
        .worlds
        .main_mut()
        .rigid_body_set
        .get_mut(rogue_handle)
    {
        rb.set_translation([99.0, -42.0].into(), true);
    }
    assert_ne!(snap_15, h_res.capture_physics_2d_snapshot());
    h_res.restore_physics_2d_snapshot(&snap_15);
    for _ in 15..45 {
        h_res.step_frame(0.017);
    }
    let snap_45_res = h_res.capture_physics_2d_snapshot();
    let res_pose = h_res.body_pos_vel_2d(driver_res).expect("restored pose");

    assert_eq!(h_ref.dynamic_joint_tokens().len(), 3);
    assert_eq!(h_ref.dynamic_joint_tokens(), h_res.dynamic_joint_tokens());
    assert_eq!(ref_pose.0[0].to_bits(), res_pose.0[0].to_bits());
    assert_eq!(ref_pose.0[1].to_bits(), res_pose.0[1].to_bits());
    assert_eq!(snap_45_ref, snap_45_res);
}

struct DualEngineOutcome {
    sprite: SpriteRenderer,
    anim_state_hash: u64,
    anim_norm_bits: u32,
    anim_eff_dur_bits: u32,
    anim_loops: u32,
    body_bits: [u32; 4],
    joint_tokens: Vec<(u64, u64)>,
    snapshot: Vec<u8>,
}

fn run_dual_engine_scenario(
    pref: WasmVmPreference,
    lang: ScriptLanguageKind,
    script_bytes: Vec<u8>,
) -> DualEngineOutcome {
    let mut h = ParityHarness::with_wasm_preference([0.0, -9.81], 60.0, pref);
    let _hero_tex = h.register_texture("hero.png");
    let ctrl_guid = AssetGuid::from_raw(u128::from(0xA04C_1001_u32));
    h.register_controller(ctrl_guid, &build_combat_controller());
    h.register_script("dual_actor", script_bytes);

    let player = h.spawn_box_2d(
        [0.0, 2.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    let _ = h.core.world.insert(
        player,
        (
            SpriteRenderer::default(),
            Animator::with_controller(ctrl_guid),
        ),
    );
    h.attach_script(player, 1, "dual_actor", lang);

    let _sensor = h.core.world.spawn((
        Position::new(1.5, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        ae_plugin_api::TransformDirty,
        ae_plugin_api::Collider2D {
            shape: ae_plugin_api::ColliderShape2D::Cuboid {
                half_extents: [0.5, 0.5],
                edge_radius: 0.0,
            },
            is_sensor: true,
            ..ae_plugin_api::Collider2D::default()
        },
    ));
    h.sync_initial_2d();

    let mut logs = Vec::new();
    for _ in 0..12 {
        h.step_frame(0.017);
        logs.extend(h.drain_log_messages());
    }
    assert!(
        !logs.iter().any(|l| l.starts_with("ERROR")),
        "dual-engine error ({pref:?}, {lang:?}): {logs:?}"
    );
    assert!(logs.iter().any(|l| l == "STEP1_OK"), "{logs:?}");
    assert!(logs.iter().any(|l| l == "OVERLAP_OK"), "{logs:?}");

    let sprite = h
        .core
        .world
        .get_cloned::<SpriteRenderer>(player)
        .expect("player sprite");
    let anim_frame = h
        .sim
        .script_manager
        .extensions()
        .get::<AnimatorReadCache>()
        .and_then(|c| c.layer_state(player.to_bits().get(), 0))
        .expect("player anim frame");
    let (pos, vel) = h.body_pos_vel_2d(player).expect("player body");
    DualEngineOutcome {
        sprite,
        anim_state_hash: anim_frame.state_hash,
        anim_norm_bits: anim_frame.normalized_time.to_bits(),
        anim_eff_dur_bits: anim_frame.transition_progress.to_bits(),
        anim_loops: anim_frame.loop_count,
        body_bits: [
            pos[0].to_bits(),
            pos[1].to_bits(),
            vel[0].to_bits(),
            vel[1].to_bits(),
        ],
        joint_tokens: h.dynamic_joint_tokens(),
        snapshot: h.capture_physics_2d_snapshot(),
    }
}

#[test]
fn rhai_and_wasm_dual_engine_gameplay_parity_gate() {
    let rhai = run_dual_engine_scenario(
        WasmVmPreference::Wasmi,
        ScriptLanguageKind::Rhai,
        DUAL_PARITY_RHAI.as_bytes().to_vec(),
    );
    let wasm_bytes = build_dual_parity_wasm();
    #[cfg(feature = "script-wasmtime")]
    let wasmi_bytes = wasm_bytes.clone();
    #[cfg(not(feature = "script-wasmtime"))]
    let wasmi_bytes = wasm_bytes;
    let wasmi = run_dual_engine_scenario(
        WasmVmPreference::Wasmi,
        ScriptLanguageKind::Wasm,
        wasmi_bytes,
    );

    assert_eq!(rhai.sprite.flip_x, wasmi.sprite.flip_x);
    assert_eq!(rhai.sprite.size, wasmi.sprite.size);
    assert_eq!(rhai.sprite.tint, wasmi.sprite.tint);
    assert_eq!(
        rhai.sprite.texture.is_some(),
        wasmi.sprite.texture.is_some()
    );
    assert_eq!(rhai.anim_state_hash, wasmi.anim_state_hash);
    assert_eq!(rhai.anim_norm_bits, wasmi.anim_norm_bits);
    assert_eq!(rhai.anim_eff_dur_bits, wasmi.anim_eff_dur_bits);
    assert_eq!(rhai.anim_loops, wasmi.anim_loops);
    assert_eq!(rhai.body_bits, wasmi.body_bits);
    assert_eq!(rhai.joint_tokens, wasmi.joint_tokens);
    assert_eq!(rhai.snapshot, wasmi.snapshot);

    #[cfg(feature = "script-wasmtime")]
    {
        let wasmtime = run_dual_engine_scenario(
            WasmVmPreference::Wasmtime,
            ScriptLanguageKind::Wasm,
            wasm_bytes,
        );
        assert_eq!(wasmi.sprite.flip_x, wasmtime.sprite.flip_x);
        assert_eq!(wasmi.body_bits, wasmtime.body_bits);
        assert_eq!(wasmi.snapshot, wasmtime.snapshot);
    }
}

#[test]
fn api_inventory_parity_gate_across_rhai_wasm_and_sdk() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("workspace root");

    let rhai_p2d =
        std::fs::read_to_string(root.join("crates/ae_scripting_rhai/src/api/physics_2d_ext.rs"))
            .expect("rhai physics_2d_ext.rs");
    let rhai_spr = std::fs::read_to_string(root.join("crates/ae_scripting_rhai/src/api/sprite.rs"))
        .expect("rhai sprite.rs");
    let rhai_anim =
        std::fs::read_to_string(root.join("crates/ae_scripting_rhai/src/api/animator.rs"))
            .expect("rhai animator.rs");
    let wasm_p2d = std::fs::read_to_string(
        root.join("crates/ae_scripting_wasm/src/abi_binder/physics_2d_bindings.rs"),
    )
    .expect("physics_2d_bindings.rs");
    let rhai_gp =
        std::fs::read_to_string(root.join("crates/ae_scripting_rhai/src/api/gameplay.rs"))
            .expect("rhai gameplay.rs");
    let wasm_sync = std::fs::read_to_string(
        root.join("crates/ae_scripting_wasm/src/abi_binder/sync_bindings.rs"),
    )
    .expect("sync_bindings.rs");
    let wasm_qry = std::fs::read_to_string(
        root.join("crates/ae_scripting_wasm/src/abi_binder/query_bindings.rs"),
    )
    .expect("query_bindings.rs");
    let wasm_spr = std::fs::read_to_string(
        root.join("crates/ae_scripting_wasm/src/abi_binder/sprite_bindings.rs"),
    )
    .expect("sprite_bindings.rs");
    let sdk_gp = std::fs::read_to_string(root.join("sdk/rust/aeon_wasm_sdk/src/gameplay.rs"))
        .expect("sdk gameplay.rs");
    let sdk_p2d = std::fs::read_to_string(root.join("sdk/rust/aeon_wasm_sdk/src/physics_2d.rs"))
        .expect("sdk physics_2d.rs");
    let sdk_spr = std::fs::read_to_string(root.join("sdk/rust/aeon_wasm_sdk/src/sprite.rs"))
        .expect("sdk sprite.rs");
    let sdk_anim = std::fs::read_to_string(root.join("sdk/rust/aeon_wasm_sdk/src/animator.rs"))
        .expect("sdk animator.rs");

    for (rhai_sym, wasm_sym, sdk_sym) in [
        ("attach_joint_2d", "ae_p2d_attach_joint", "attach_joint_2d"),
        ("detach_joint_2d", "ae_p2d_detach_joint", "detach_joint_2d"),
        (
            "is_joint_2d_alive",
            "ae_p2d_is_joint_alive",
            "is_joint_2d_alive",
        ),
        (
            "set_collider_2d_size",
            "ae_p2d_set_collider_size",
            "set_collider_2d_size",
        ),
        (
            "get_collider_2d_size",
            "ae_p2d_get_collider_size",
            "get_collider_2d_size",
        ),
        (
            "set_collider_2d_offset",
            "ae_p2d_set_collider_offset",
            "set_collider_2d_offset",
        ),
        (
            "get_collider_2d_offset",
            "ae_p2d_get_collider_offset",
            "get_collider_2d_offset",
        ),
        (
            "set_gravity_scale_2d",
            "ae_p2d_set_gravity_scale",
            "set_gravity_scale_2d",
        ),
        (
            "get_gravity_scale_2d",
            "ae_p2d_get_gravity_scale",
            "get_gravity_scale_2d",
        ),
        ("overlap_box_2d", "ae_p2d_overlap_box", "overlap_box_2d"),
        (
            "sprite_set_flip_x",
            "ae_sprite_set_flip_x",
            "sprite_set_flip_x",
        ),
        ("sprite_set_tint", "ae_sprite_set_tint", "sprite_set_tint"),
        (
            "anim_state_effective_duration",
            "ae_anim_state_effective_duration",
            "anim_state_effective_duration",
        ),
        (
            "play_audio_channel",
            "ae_play_audio_channel",
            "play_audio_channel",
        ),
        (
            "stop_audio_channel",
            "ae_stop_audio_channel",
            "stop_audio_channel",
        ),
        (
            "set_audio_channel_volume",
            "ae_set_audio_channel_volume",
            "set_audio_channel_volume",
        ),
        (
            "set_audio_channel_pitch",
            "ae_set_audio_channel_pitch",
            "set_audio_channel_pitch",
        ),
        (
            "is_audio_channel_playing",
            "ae_is_audio_channel_playing",
            "is_audio_channel_playing",
        ),
    ] {
        assert!(
            rhai_p2d.contains(rhai_sym)
                || rhai_spr.contains(rhai_sym)
                || rhai_anim.contains(rhai_sym)
                || rhai_gp.contains(rhai_sym),
            "Rhai API missing {rhai_sym}"
        );
        assert!(
            wasm_p2d.contains(wasm_sym)
                || wasm_qry.contains(wasm_sym)
                || wasm_spr.contains(wasm_sym)
                || wasm_sync.contains(wasm_sym),
            "WASM ABI missing {wasm_sym}"
        );
        assert!(
            sdk_p2d.contains(sdk_sym)
                || sdk_spr.contains(sdk_sym)
                || sdk_anim.contains(sdk_sym)
                || sdk_gp.contains(sdk_sym),
            "WASM SDK missing {sdk_sym}"
        );
    }
}

#[test]
fn ui_api_inventory_parity_gate_across_rhai_wasm_and_sdk() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("workspace root");

    let rhai_ui = std::fs::read_to_string(root.join("crates/ae_scripting_rhai/src/api/ui.rs"))
        .expect("rhai ui.rs");
    let wasm_ui = std::fs::read_to_string(
        root.join("crates/ae_scripting_wasm/src/abi_binder/ui_bindings.rs"),
    )
    .expect("ui_bindings.rs");
    let wasm_qry = std::fs::read_to_string(
        root.join("crates/ae_scripting_wasm/src/abi_binder/query_bindings.rs"),
    )
    .expect("query_bindings.rs");
    let sdk_ui =
        std::fs::read_to_string(root.join("sdk/rust/aeon_wasm_sdk/src/ui.rs")).expect("sdk ui.rs");

    for (rhai_sym, wasm_sym, sdk_sym) in [
        ("ui_vm_set_bool", "ae_ui_vm_set_bool", "ui_vm_set_bool"),
        ("ui_vm_get_bool", "ae_ui_vm_get_bool", "ui_vm_get_bool"),
        ("ui_vm_set_int", "ae_ui_vm_set_int", "ui_vm_set_int"),
        ("ui_vm_get_int", "ae_ui_vm_get_int", "ui_vm_get_int"),
        ("ui_vm_set_float", "ae_ui_vm_set_float", "ui_vm_set_float"),
        ("ui_vm_get_float", "ae_ui_vm_get_float", "ui_vm_get_float"),
        (
            "ui_vm_set_string",
            "ae_ui_vm_set_string",
            "ui_vm_set_string",
        ),
        (
            "ui_vm_get_string",
            "ae_ui_vm_get_string",
            "ui_vm_get_string",
        ),
        ("ui_vm_set_color", "ae_ui_vm_set_color", "ui_vm_set_color"),
        ("ui_vm_get_color", "ae_ui_vm_get_color", "ui_vm_get_color"),
        (
            "ui_vm_collection_len",
            "ae_ui_vm_collection_len",
            "ui_vm_collection_len",
        ),
        (
            "ui_vm_collection_clear",
            "ae_ui_vm_collection_clear",
            "ui_vm_collection_clear",
        ),
        (
            "ui_vm_collection_push",
            "ae_ui_vm_collection_push",
            "ui_vm_collection_push",
        ),
        (
            "ui_vm_collection_remove",
            "ae_ui_vm_collection_remove",
            "ui_vm_collection_remove",
        ),
        ("ui_flow_push", "ae_ui_flow_push", "ui_flow_push"),
        ("ui_flow_pop", "ae_ui_flow_pop", "ui_flow_pop"),
        ("ui_flow_replace", "ae_ui_flow_replace", "ui_flow_replace"),
        ("ui_flow_top", "ae_ui_flow_top", "ui_flow_top"),
        ("ui_flow_depth", "ae_ui_flow_depth", "ui_flow_depth"),
        ("ui_flow_is_open", "ae_ui_flow_is_open", "ui_flow_is_open"),
        ("ui_layer_push", "ae_ui_layer_push", "ui_layer_push"),
        ("ui_layer_pop", "ae_ui_layer_pop", "ui_layer_pop"),
        ("ui_focus_set", "ae_ui_focus_set", "ui_focus_set"),
        ("ui_focus_get", "ae_ui_focus_get", "ui_focus_get"),
        (
            "ui_widget_set_visible",
            "ae_ui_widget_set_visible",
            "ui_widget_set_visible",
        ),
        (
            "ui_widget_set_bool",
            "ae_ui_widget_set_bool",
            "ui_widget_set_bool",
        ),
        (
            "ui_widget_get_bool",
            "ae_ui_widget_get_bool",
            "ui_widget_get_bool",
        ),
        (
            "ui_widget_set_float",
            "ae_ui_widget_set_float",
            "ui_widget_set_float",
        ),
        (
            "ui_widget_get_float",
            "ae_ui_widget_get_float",
            "ui_widget_get_float",
        ),
        (
            "ui_widget_set_string",
            "ae_ui_widget_set_string",
            "ui_widget_set_string",
        ),
        (
            "ui_widget_get_string",
            "ae_ui_widget_get_string",
            "ui_widget_get_string",
        ),
        (
            "ui_widget_set_color",
            "ae_ui_widget_set_color",
            "ui_widget_set_color",
        ),
        ("ui_anim_play", "ae_ui_anim_play", "ui_anim_play"),
        ("ui_anim_stop", "ae_ui_anim_stop", "ui_anim_stop"),
        ("ui_theme_set", "ae_ui_theme_set", "ui_theme_set"),
        ("ui_theme_get", "ae_ui_theme_get", "ui_theme_get"),
        ("ui_locale_set", "ae_ui_locale_set", "ui_locale_set"),
        ("ui_locale_get", "ae_ui_locale_get", "ui_locale_get"),
        (
            "ui_list_set_count",
            "ae_ui_list_set_count",
            "ui_list_set_count",
        ),
        (
            "ui_list_scroll_to",
            "ae_ui_list_scroll_to",
            "ui_list_scroll_to",
        ),
        (
            "ui_action_trigger",
            "ae_ui_action_trigger",
            "ui_action_trigger",
        ),
    ] {
        assert!(rhai_ui.contains(rhai_sym), "Rhai UI API missing {rhai_sym}");
        assert!(
            wasm_ui.contains(wasm_sym) || wasm_qry.contains(wasm_sym),
            "WASM UI ABI missing {wasm_sym}"
        );
        assert!(sdk_ui.contains(sdk_sym), "WASM UI SDK missing {sdk_sym}");
    }
}
