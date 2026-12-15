// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end dynamic 2D joint lifecycle integration gate (`Spring`, `Target`, `Revolute` motor,
//! sleep wake-up, `break_force` rupture callbacks, and explicit `detach_joint_2d`) running identically
//! across `RhaiBackend` and `WasmiBackend` using `100B WasmJointAttachDescV1`.

use super::harness::{ParityHarness, WasmJointDescInput, encode_wasm_joint_desc_v1_wat};
use ae_2d::physics::DynamicJointKind2D;
use ae_ecs::Entity;
use ae_plugin_api::{RigidBodyType2D, ScriptLanguageKind};
use ae_scripting_wasm::{
    WASM_JOINT_FLAG_BREAK_FORCE, WASM_JOINT_FLAG_LOCAL_ANCHOR_B, WASM_JOINT_FLAG_MOTOR,
    WASM_JOINT_FLAG_SPRING, WASM_JOINT_FLAG_TARGET_POINT,
};

const SPRING_DETACH_RHAI: &str = r#"
let tick = 0;
let spring_tok = 0;
let detached = false;

fn on_update(e, dt) {
    tick += 1;
    if tick == 1 {
        spring_tok = attach_joint_2d(e, 0, #{
            kind: "spring",
            auto_anchor: false,
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 4.0],
            rest_length: 1.5,
            frequency: 6.0,
            damping_ratio: 0.7
        });
        if spring_tok <= 0 || !is_joint_2d_alive(e, spring_tok) {
            log_info("ERROR: spring attach shadow invalid");
            return;
        }
        log_info("SPRING_ATTACHED");
    } else if tick == 30 && !detached {
        detached = true;
        detach_joint_2d(e, spring_tok);
        if is_joint_2d_alive(e, spring_tok) {
            log_info("ERROR: spring detach shadow still alive");
            return;
        }
        log_info("SPRING_DETACHED");
    }
}
"#;

const TARGET_SLEEP_WAKE_RHAI: &str = r#"
let tick = 0;
let target_tok = 0;

fn on_update(e, dt) {
    tick += 1;
    if tick == 1 {
        sleep_2d(e);
    } else if tick == 3 {
        if !is_sleeping_2d(e) {
            log_info("ERROR: expected sleeping body before target attach");
            return;
        }
        target_tok = attach_joint_2d(e, 0, #{
            kind: "target",
            auto_anchor: false,
            target_point: [4.0, 2.0],
            frequency: 8.0,
            damping_ratio: 0.8,
            max_force: 600.0
        });
        if target_tok <= 0 || !is_joint_2d_alive(e, target_tok) {
            log_info("ERROR: target attach failed");
            return;
        }
        log_info("TARGET_ATTACHED");
    } else if tick == 4 {
        if is_sleeping_2d(e) {
            log_info("ERROR: target attach did not wake body");
            return;
        }
        log_info("TARGET_AWAKE");
    } else if tick == 12 {
        set_target_joint_2d(e, target_tok, 8.0, 3.0);
        log_info("TARGET_MOVED");
    }
}
"#;

const REVOLUTE_BREAK_RHAI: &str = r#"
let tick = 0;
let hinge_tok = 0;
let broken_tok = 0;
let broken_force = 0.0;

fn on_joint_broken_2d(e, connected, slot_id, peak_force, peak_torque) {
    broken_tok = slot_id;
    broken_force = peak_force;
    log_info("REVOLUTE_BROKEN");
}

fn on_update(e, dt) {
    tick += 1;
    if tick == 1 {
        hinge_tok = attach_joint_2d(e, 0, #{
            kind: "revolute",
            auto_anchor: false,
            local_anchor_a: [0.0, 0.5],
            local_anchor_b: [0.0, 0.0],
            enable_motor: true,
            motor_speed: 6.0,
            max_motor_torque: 200.0,
            break_force: 40.0
        });
        if hinge_tok <= 0 || !is_joint_2d_alive(e, hinge_tok) {
            log_info("ERROR: revolute attach failed");
            return;
        }
        log_info("REVOLUTE_ATTACHED");
    } else if tick == 6 {
        if !is_joint_2d_alive(e, hinge_tok) {
            log_info("ERROR: revolute broke prematurely");
            return;
        }
        apply_impulse_2d(e, 300.0, 0.0);
    } else if tick == 10 {
        if broken_tok != hinge_tok || broken_force < 40.0 || is_joint_2d_alive(e, hinge_tok) {
            log_info("ERROR: broken verification failed");
            return;
        }
        log_info("REVOLUTE_VERIFIED");
    }
}
"#;

fn build_spring_detach_wasm() -> Vec<u8> {
    let desc_data = encode_wasm_joint_desc_v1_wat(WasmJointDescInput {
        kind: DynamicJointKind2D::Spring,
        flags: WASM_JOINT_FLAG_LOCAL_ANCHOR_B | WASM_JOINT_FLAG_SPRING,
        auto_anchor: false,
        local_anchor_a: [0.0, 0.0],
        local_anchor_b: [0.0, 4.0],
        rest_length: 1.5,
        frequency: 6.0,
        damping_ratio: 0.7,
        ..Default::default()
    });
    let wat_src = format!(
        r#"(module
            (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_p2d_attach_joint" (func $attach (param i64 i64 i32 i32) (result i64)))
            (import "aeon" "ae_p2d_is_joint_alive" (func $alive (param i64 i64) (result i32)))
            (import "aeon" "ae_p2d_detach_joint" (func $detach (param i64 i64)))
            (memory (export "memory") 1)
            (data (i32.const 64) "SPRING_ATTACHED\00SPRING_DETACHED\00ERROR\00")
            (data (i32.const 256) "{desc_data}")
            (global $tick (mut i32) (i32.const 0))
            (global $tok (mut i64) (i64.const 0))
            (func $log (param $p i32) (param $l i32)
                (call $log_at (i32.const 1) (local.get $p) (local.get $l) (i32.const 0) (i32.const 0) (i32.const 0))
            )
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
                (if (i32.eq (global.get $tick) (i32.const 1))
                    (then
                        (global.set $tok (call $attach (local.get $e) (i64.const 0) (i32.const 256) (i32.const 100)))
                        (if (i64.le_s (global.get $tok) (i64.const 0))
                            (then (call $log (i32.const 96) (i32.const 5)) (return))
                        )
                        (if (i32.eqz (call $alive (local.get $e) (global.get $tok)))
                            (then (call $log (i32.const 96) (i32.const 5)) (return))
                        )
                        (call $log (i32.const 64) (i32.const 15))
                    )
                )
                (if (i32.eq (global.get $tick) (i32.const 30))
                    (then
                        (call $detach (local.get $e) (global.get $tok))
                        (if (call $alive (local.get $e) (global.get $tok))
                            (then (call $log (i32.const 96) (i32.const 5)) (return))
                        )
                        (call $log (i32.const 80) (i32.const 15))
                    )
                )
            )
        )"#
    );
    wat::parse_str(&wat_src).expect("valid spring detach WAT")
}

fn build_target_wake_wasm() -> Vec<u8> {
    let desc_data = encode_wasm_joint_desc_v1_wat(WasmJointDescInput {
        kind: DynamicJointKind2D::Target,
        flags: WASM_JOINT_FLAG_TARGET_POINT | WASM_JOINT_FLAG_SPRING,
        auto_anchor: false,
        target_point: [4.0, 2.0],
        frequency: 8.0,
        damping_ratio: 0.8,
        max_force: 600.0,
        ..Default::default()
    });
    let wat_src = format!(
        r#"(module
            (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_p2d_sleep" (func $sleep (param i64)))
            (import "aeon" "ae_p2d_is_sleeping" (func $is_sleeping (param i64) (result i32)))
            (import "aeon" "ae_p2d_attach_joint" (func $attach (param i64 i64 i32 i32) (result i64)))
            (import "aeon" "ae_p2d_is_joint_alive" (func $alive (param i64 i64) (result i32)))
            (import "aeon" "ae_p2d_set_target_joint_slot" (func $set_target (param i64 i64 f32 f32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "TARGET_ATTACHED\00TARGET_AWAKE\00TARGET_MOVED\00ERROR\00")
            (data (i32.const 256) "{desc_data}")
            (global $tick (mut i32) (i32.const 0))
            (global $tok (mut i64) (i64.const 0))
            (func $log (param $p i32) (param $l i32)
                (call $log_at (i32.const 1) (local.get $p) (local.get $l) (i32.const 0) (i32.const 0) (i32.const 0))
            )
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
                (if (i32.eq (global.get $tick) (i32.const 1))
                    (then (call $sleep (local.get $e)))
                )
                (if (i32.eq (global.get $tick) (i32.const 3))
                    (then
                        (if (i32.eqz (call $is_sleeping (local.get $e)))
                            (then (call $log (i32.const 106) (i32.const 5)) (return))
                        )
                        (global.set $tok (call $attach (local.get $e) (i64.const 0) (i32.const 256) (i32.const 100)))
                        (if (i64.le_s (global.get $tok) (i64.const 0))
                            (then (call $log (i32.const 106) (i32.const 5)) (return))
                        )
                        (if (i32.eqz (call $alive (local.get $e) (global.get $tok)))
                            (then (call $log (i32.const 106) (i32.const 5)) (return))
                        )
                        (call $log (i32.const 64) (i32.const 15))
                    )
                )
                (if (i32.eq (global.get $tick) (i32.const 4))
                    (then
                        (if (call $is_sleeping (local.get $e))
                            (then (call $log (i32.const 106) (i32.const 5)) (return))
                        )
                        (call $log (i32.const 80) (i32.const 12))
                    )
                )
                (if (i32.eq (global.get $tick) (i32.const 12))
                    (then
                        (call $set_target (local.get $e) (global.get $tok) (f32.const 8.0) (f32.const 3.0))
                        (call $log (i32.const 93) (i32.const 12))
                    )
                )
            )
        )"#
    );
    wat::parse_str(&wat_src).expect("valid target wake WAT")
}

fn build_revolute_break_wasm() -> Vec<u8> {
    let desc_data = encode_wasm_joint_desc_v1_wat(WasmJointDescInput {
        kind: DynamicJointKind2D::Revolute,
        flags: WASM_JOINT_FLAG_LOCAL_ANCHOR_B | WASM_JOINT_FLAG_MOTOR | WASM_JOINT_FLAG_BREAK_FORCE,
        auto_anchor: false,
        enable_motor: true,
        local_anchor_a: [0.0, 0.5],
        local_anchor_b: [0.0, 0.0],
        motor_speed: 6.0,
        max_motor_torque: 200.0,
        break_force: 40.0,
        ..Default::default()
    });
    let wat_src = format!(
        r#"(module
            (import "aeon" "ae_log_at" (func $log_at (param i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_p2d_attach_joint" (func $attach (param i64 i64 i32 i32) (result i64)))
            (import "aeon" "ae_p2d_is_joint_alive" (func $alive (param i64 i64) (result i32)))
            (import "aeon" "ae_p2d_apply_impulse" (func $impulse (param i64 f32 f32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "REVOLUTE_ATTACHED\00REVOLUTE_BROKEN\00REVOLUTE_VERIFIED\00ERROR\00")
            (data (i32.const 256) "{desc_data}")
            (global $tick (mut i32) (i32.const 0))
            (global $tok (mut i64) (i64.const 0))
            (global $broken_tok (mut i64) (i64.const 0))
            (global $broken_force (mut f32) (f32.const 0.0))
            (func $log (param $p i32) (param $l i32)
                (call $log_at (i32.const 1) (local.get $p) (local.get $l) (i32.const 0) (i32.const 0) (i32.const 0))
            )
            (func (export "ae_on_joint_broken_2d") (param $e i64) (param $c i64) (param $jid i64) (param $pf f32) (param $pt f32)
                (global.set $broken_tok (local.get $jid))
                (global.set $broken_force (local.get $pf))
                (call $log (i32.const 82) (i32.const 15))
            )
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
                (if (i32.eq (global.get $tick) (i32.const 1))
                    (then
                        (global.set $tok (call $attach (local.get $e) (i64.const 0) (i32.const 256) (i32.const 100)))
                        (if (i64.le_s (global.get $tok) (i64.const 0))
                            (then (call $log (i32.const 116) (i32.const 5)) (return))
                        )
                        (if (i32.eqz (call $alive (local.get $e) (global.get $tok)))
                            (then (call $log (i32.const 116) (i32.const 5)) (return))
                        )
                        (call $log (i32.const 64) (i32.const 17))
                    )
                )
                (if (i32.eq (global.get $tick) (i32.const 6))
                    (then
                        (if (i32.eqz (call $alive (local.get $e) (global.get $tok)))
                            (then (call $log (i32.const 116) (i32.const 5)) (return))
                        )
                        (call $impulse (local.get $e) (f32.const 300.0) (f32.const 0.0))
                    )
                )
                (if (i32.eq (global.get $tick) (i32.const 10))
                    (then
                        (if (i64.ne (global.get $broken_tok) (global.get $tok))
                            (then (call $log (i32.const 116) (i32.const 5)) (return))
                        )
                        (if (f32.lt (global.get $broken_force) (f32.const 40.0))
                            (then (call $log (i32.const 116) (i32.const 5)) (return))
                        )
                        (if (call $alive (local.get $e) (global.get $tok))
                            (then (call $log (i32.const 116) (i32.const 5)) (return))
                        )
                        (call $log (i32.const 98) (i32.const 17))
                    )
                )
            )
        )"#
    );
    wat::parse_str(&wat_src).expect("valid revolute break WAT")
}

fn run_spring_target_scenario(
    lang: ScriptLanguageKind,
    spring_bytes: Vec<u8>,
    target_bytes: Vec<u8>,
) -> Vec<(Entity, [f32; 2])> {
    let mut h = ParityHarness::new([0.0, -9.81], 60.0);
    h.register_script("spring_detach", spring_bytes);
    h.register_script("target_wake", target_bytes);

    let spring_ent = h.spawn_box_2d(
        [0.0, 2.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    h.attach_script(spring_ent, 1, "spring_detach", lang);

    let target_ent = h.spawn_box_2d(
        [0.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    h.attach_script(target_ent, 2, "target_wake", lang);
    h.sync_initial_2d();

    let mut pos_after_25 = [0.0, 0.0];
    let mut pos_after_target_move = [0.0, 0.0];
    let mut all_logs = Vec::new();

    for frame in 1..=35 {
        h.step_frame(0.017);
        all_logs.extend(h.drain_log_messages());
        if frame == 11 {
            pos_after_target_move = h.body_pos_vel_2d(target_ent).expect("target body").0;
        }
        if frame == 25 {
            assert!(
                !h.dynamic_joint_tokens().is_empty(),
                "spring + target dynamic joints must be alive on frame 25"
            );
            pos_after_25 = h.body_pos_vel_2d(spring_ent).expect("spring body").0;
        }
    }

    let spring_end = h.body_pos_vel_2d(spring_ent).expect("spring body").0;
    let target_end = h.body_pos_vel_2d(target_ent).expect("target body").0;
    assert!(
        !all_logs.iter().any(|l| l.starts_with("ERROR")),
        "unexpected script errors ({lang:?}): {all_logs:?}"
    );
    for expected in [
        "SPRING_ATTACHED",
        "SPRING_DETACHED",
        "TARGET_ATTACHED",
        "TARGET_AWAKE",
        "TARGET_MOVED",
    ] {
        assert!(
            all_logs.iter().any(|l| l == expected),
            "missing log '{expected}' ({lang:?}): {all_logs:?}"
        );
    }
    assert!(
        pos_after_25[1] > 1.0,
        "spring joint must hold owner aloft against gravity ({lang:?}): y={}",
        pos_after_25[1]
    );
    assert!(
        spring_end[1] < pos_after_25[1],
        "detached spring body must resume falling ({lang:?}): before={}, after={}",
        pos_after_25[1],
        spring_end[1]
    );
    assert!(
        pos_after_target_move[0] < 4.5 && target_end[0] > 7.5,
        "set_target_joint_2d must pull awake body rightward ({lang:?}): before_move_x={}, end_x={}",
        pos_after_target_move[0],
        target_end[0]
    );
    assert!(
        !h.dynamic_joint_tokens()
            .iter()
            .any(|(owner, _)| *owner == spring_ent.to_bits().get()),
        "detached spring joint must be cleared from dynamic_joints ({lang:?})"
    );
    vec![(spring_ent, spring_end), (target_ent, target_end)]
}

fn run_revolute_break_scenario(lang: ScriptLanguageKind, script_bytes: Vec<u8>) {
    let mut h = ParityHarness::new([0.0, -9.81], 60.0);
    h.register_script("rev_break", script_bytes);

    let blade = h.spawn_box_2d(
        [0.0, 0.0],
        RigidBodyType2D::Dynamic,
        [0.4, 0.4],
        false,
        false,
    );
    h.attach_script(blade, 10, "rev_break", lang);
    h.sync_initial_2d();

    let mut all_logs = Vec::new();
    for frame in 0..14 {
        let step_dt = if frame == 6 { 0.045 } else { 0.017 };
        h.step_frame(step_dt);
        all_logs.extend(h.drain_log_messages());
    }

    assert!(
        !all_logs.iter().any(|l| l.starts_with("ERROR")),
        "unexpected script errors ({lang:?}): {all_logs:?}"
    );
    for expected in ["REVOLUTE_ATTACHED", "REVOLUTE_BROKEN", "REVOLUTE_VERIFIED"] {
        assert!(
            all_logs.iter().any(|l| l == expected),
            "missing log '{expected}' ({lang:?}): {all_logs:?}"
        );
    }
    assert_eq!(
        all_logs
            .iter()
            .filter(|l| l.as_str() == "REVOLUTE_BROKEN")
            .count(),
        1,
        "joint broken hook must fire strictly once ({lang:?}): {all_logs:?}"
    );
    assert!(
        h.dynamic_joint_tokens().is_empty(),
        "broken revolute joint must be removed from dynamic_joints ({lang:?})"
    );
}

#[test]
fn dynamic_joint_spring_target_sleep_wake_and_detach_rhai_and_wasm() {
    let _ = run_spring_target_scenario(
        ScriptLanguageKind::Rhai,
        SPRING_DETACH_RHAI.as_bytes().to_vec(),
        TARGET_SLEEP_WAKE_RHAI.as_bytes().to_vec(),
    );
    let _ = run_spring_target_scenario(
        ScriptLanguageKind::Wasm,
        build_spring_detach_wasm(),
        build_target_wake_wasm(),
    );
}

#[test]
fn dynamic_joint_revolute_motor_break_force_and_callback_rhai_and_wasm() {
    run_revolute_break_scenario(
        ScriptLanguageKind::Rhai,
        REVOLUTE_BREAK_RHAI.as_bytes().to_vec(),
    );
    run_revolute_break_scenario(ScriptLanguageKind::Wasm, build_revolute_break_wasm());
}
