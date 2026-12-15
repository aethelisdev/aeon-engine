// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end 2D Physics integration tests verifying overflow-aware spatial overlaps
//! (`QUERY_SENSORS_ONLY` / `QUERY_SOLIDS_ONLY`), collider disable free-fall & mass preservation,
//! stationary sleeping NeverSleep trigger persistence, sensor teleport exit, and despawn cleanup.

use super::harness::ParityHarness;
use ae_plugin_api::{Position, RigidBodyType2D, ScriptLanguageKind, ScriptTag};
use std::fmt::Write as _;

#[test]
fn overlap_truncation_sensor_filtering_and_deterministic_order() {
    let mut h = ParityHarness::new([0.0, 0.0], 60.0);

    let mut solid_ids = Vec::new();
    let mut sensor_ids = Vec::new();
    for i in 0..40_usize {
        let x = ((i % 8) as f32 - 3.5) * 0.2;
        let y = ((i / 8) as f32 - 2.0) * 0.2;
        let ent = h.spawn_box_2d([x, y], RigidBodyType2D::Fixed, [0.15, 0.15], false, false);
        solid_ids.push(ent.to_bits().get());
    }
    for i in 0..32_usize {
        let x = ((i % 8) as f32 - 3.5) * 0.2;
        let y = ((i / 8) as f32 - 1.5) * 0.2;
        let ent = h.spawn_box_2d([x, y], RigidBodyType2D::Fixed, [0.15, 0.15], true, false);
        sensor_ids.push(ent.to_bits().get());
    }
    let mut all_ids = solid_ids.clone();
    all_ids.extend_from_slice(&sensor_ids);
    all_ids.sort_unstable();
    let expected_first64: Vec<u64> = all_ids.iter().copied().take(64).collect();

    let observer = h.spawn_box_2d(
        [50.0, 50.0],
        RigidBodyType2D::Fixed,
        [0.1, 0.1],
        true,
        false,
    );
    let rhai_src = r#"
fn on_update(e, dt) {
    let all_hits = overlap_box_2d(0.0, 0.0, 5.0, 5.0, 0.0, -1, QUERY_ALL);
    let total_all = overlap_last_total_count();
    let trunc_all = overlap_last_truncated();

    let sens_hits = overlap_box_2d(0.0, 0.0, 5.0, 5.0, 0.0, -1, QUERY_SENSORS_ONLY);
    let total_sens = overlap_last_total_count();
    let trunc_sens = overlap_last_truncated();

    let sol_hits = overlap_capsule_2d(-4.0, 0.0, 4.0, 0.0, 5.0, -1, QUERY_SOLIDS_ONLY);
    let total_sol = overlap_last_total_count();
    let trunc_sol = overlap_last_truncated();

    let all_bits = "";
    for ent in all_hits {
        if all_bits != "" { all_bits += ","; }
        all_bits += ent.bits();
    }
    let sens_bits = "";
    for ent in sens_hits {
        if sens_bits != "" { sens_bits += ","; }
        sens_bits += ent.bits();
    }

    // Negative boundary: negative half-extents must fail closed and reset telemetry.
    let bad = overlap_box_2d(0.0, 0.0, -1.0, 1.0, 0.0, -1, QUERY_ALL);
    let reset_tot = overlap_last_total_count();
    let reset_tr = overlap_last_truncated();

    log_info("ALL:" + all_hits.len() + ":" + total_all + ":" + trunc_all);
    log_info("SENS:" + sens_hits.len() + ":" + total_sens + ":" + trunc_sens);
    log_info("SOL:" + sol_hits.len() + ":" + total_sol + ":" + trunc_sol);
    log_info("BITS_ALL:" + all_bits);
    log_info("BITS_SENS:" + sens_bits);
    log_info("BAD:" + bad.len() + ":" + reset_tot + ":" + reset_tr);
}
"#;
    h.register_script("Scripts/overlap_probe.rhai", rhai_src.as_bytes().to_vec());
    h.attach_script(
        observer,
        1,
        "Scripts/overlap_probe.rhai",
        ScriptLanguageKind::Rhai,
    );
    h.sync_initial_2d();
    h.step_frame(1.0 / 60.0);

    let logs = h.drain_log_messages();
    assert!(logs.iter().any(|m| m == "ALL:64:72:true"), "logs={logs:?}");
    assert!(
        logs.iter().any(|m| m == "SENS:32:32:false"),
        "logs={logs:?}"
    );
    assert!(logs.iter().any(|m| m == "SOL:40:40:false"), "logs={logs:?}");
    assert!(logs.iter().any(|m| m == "BAD:0:0:false"), "logs={logs:?}");

    let mut expected_all_str = String::from("BITS_ALL:");
    for (idx, bits) in expected_first64.iter().enumerate() {
        if idx > 0 {
            expected_all_str.push(',');
        }
        let _ = write!(expected_all_str, "{bits}");
    }
    assert!(logs.contains(&expected_all_str), "logs={logs:?}");

    sensor_ids.sort_unstable();
    let mut expected_sens_str = String::from("BITS_SENS:");
    for (idx, bits) in sensor_ids.iter().enumerate() {
        if idx > 0 {
            expected_sens_str.push(',');
        }
        let _ = write!(expected_sens_str, "{bits}");
    }
    assert!(logs.contains(&expected_sens_str), "logs={logs:?}");
}

#[test]
fn collider_disable_freefall_mass_preservation_teleport_neversleep_and_despawn() {
    let mut h = ParityHarness::new([0.0, -9.81], 60.0);

    // 1. Dynamic enemy positioned cleanly above a fixed floor at y=-2.0.
    let _floor = h.spawn_box_2d(
        [0.0, -2.0],
        RigidBodyType2D::Fixed,
        [10.0, 0.5],
        false,
        false,
    );
    let enemy = h.spawn_box_2d(
        [0.0, 0.5],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        false,
    );
    let _ = h.core.world.insert_one(enemy, ScriptTag::new("enemy"));

    // 2. Dynamic sleeper starts outside sensor_a (x=27.0) so Tick 1 warms sleeper.rhai before
    // moving into sensor_a (x=30.0) on Tick 2, verifying Enter -> Sleep NeverSleep -> Teleport Exit -> Despawn Exit.
    let _sleeper_floor = h.spawn_box_2d(
        [30.0, -0.5],
        RigidBodyType2D::Fixed,
        [6.0, 0.5],
        false,
        false,
    );
    let _sensor_b_floor = h.spawn_box_2d(
        [40.0, -0.5],
        RigidBodyType2D::Fixed,
        [4.0, 0.5],
        false,
        false,
    );
    let sleeper = h.spawn_box_2d(
        [27.0, 0.5],
        RigidBodyType2D::Dynamic,
        [0.5, 0.5],
        false,
        true,
    );
    let sensor_a = h.spawn_box_2d([30.0, 0.5], RigidBodyType2D::Fixed, [1.5, 1.5], true, true);
    let sensor_b = h.spawn_box_2d([40.0, 0.5], RigidBodyType2D::Fixed, [1.5, 1.5], true, true);
    let _ = h.core.world.insert_one(sleeper, ScriptTag::new("sleeper"));
    let _ = h
        .core
        .world
        .insert_one(sensor_a, ScriptTag::new("sensor_a"));
    let _ = h
        .core
        .world
        .insert_one(sensor_b, ScriptTag::new("sensor_b"));

    let ctrl = h.spawn_box_2d(
        [80.0, 80.0],
        RigidBodyType2D::Fixed,
        [0.1, 0.1],
        true,
        false,
    );
    let ctrl_src = r#"
let tick = 0;
let phase = 0;

fn on_update(me, dt) {
    tick += 1;
    let enemy = find_by_tag("enemy")[0];
    let sleeper = find_by_tag("sleeper")[0];
    let sensor_a_list = find_by_tag("sensor_a");
    let sensor_b_list = find_by_tag("sensor_b");

    if tick == 1 {
        set_collider_2d_enabled(enemy, false);
    } else if tick == 2 {
        set_position(sleeper, vec3(30.0, 0.5, 0.0));
    } else if tick == 75 {
        // Re-enable enemy collider after falling past floor (y=-2.0) and verify free-fall.
        set_collider_2d_enabled(enemy, true);
        let pos_e = get_position_2d(enemy);
        log_info("ENEMY_FELL:" + (pos_e.y < -2.5));
    }

    if tick >= 5 && phase == 0 && is_sleeping_2d(sleeper) {
        phase = 1;
        log_info("SLEPT:" + tick);
    } else if phase == 1 {
        // Teleport sensor_a 100m away while sleeper is still asleep -> triggers Exit, stops Stay.
        phase = 2;
        set_position(sensor_a_list[0], vec3(130.0, 0.0, 0.0));
    } else if phase == 2 {
        phase = 3;
        // Move sleeper onto sensor_b, then let fixed step detect Enter before despawning sensor_b.
        set_position(sleeper, vec3(40.0, 0.5, 0.0));
    } else if phase == 3 {
        phase = 4;
    } else if phase == 4 {
        phase = 5;
        despawn(sensor_b_list[0]);
    } else if phase == 5 {
        phase = 6;
        let alive_b = find_by_tag("sensor_b").len();
        let sens_b = overlap_box_2d(40.0, 0.5, 2.0, 2.0, 0.0, -1, QUERY_SENSORS_ONLY);
        let all_b = overlap_box_2d(40.0, 0.5, 2.0, 2.0, 0.0, -1, QUERY_ALL);
        log_info("DESPAWN_CHECK:" + alive_b + ":" + sens_b.len() + ":" + all_b.len());
    }
}
"#;

    let sleeper_src = format!(
        r#"
let sa = {sa};
let sb = {sb};
let enter_a = 0;
let stay_while_sleep_a = 0;
let exit_a = 0;
let stay_after_tp_a = 0;
let enter_b = 0;
let exit_b = 0;

fn on_trigger_enter(me, other) {{
    if other.bits() == sa {{ enter_a += 1; }}
    if other.bits() == sb {{ enter_b += 1; }}
    log_info("TRIG_ENTER:" + other.bits());
}}

fn on_trigger_stay(me, other) {{
    if other.bits() == sa {{
        if is_sleeping_2d(me) {{
            stay_while_sleep_a += 1;
        }}
        let sp = get_position(other);
        if sp.x > 100.0 {{
            stay_after_tp_a += 1;
        }}
    }}
}}

fn on_trigger_exit(me, other) {{
    if other.bits() == sa {{ exit_a += 1; }}
    if other.bits() == sb {{ exit_b += 1; }}
    log_info("TRIG_EXIT:" + other.bits());
}}

fn on_update(me, dt) {{
    if stay_while_sleep_a > 0 && exit_a > 0 && enter_b > 0 && exit_b > 0 {{
        log_info("SUMMARY:" + enter_a + ":" + stay_while_sleep_a + ":" + exit_a + ":" + stay_after_tp_a + ":" + enter_b + ":" + exit_b);
    }}
}}
"#,
        sa = sensor_a.to_bits().get(),
        sb = sensor_b.to_bits().get(),
    );

    h.register_script("Scripts/ctrl.rhai", ctrl_src.as_bytes().to_vec());
    h.register_script("Scripts/sleeper.rhai", sleeper_src.into_bytes());
    h.attach_script(ctrl, 1, "Scripts/ctrl.rhai", ScriptLanguageKind::Rhai);
    h.attach_script(sleeper, 2, "Scripts/sleeper.rhai", ScriptLanguageKind::Rhai);
    h.sync_initial_2d();

    let initial_mass = h.body_mass_2d(enemy).expect("enemy mass before disable");
    assert!(initial_mass > 0.0);

    // Step 1 applies set_collider_2d_enabled(enemy, false) and settles sleeper inside sensor_a.
    h.step_frame(0.017);
    let disabled_mass = h.body_mass_2d(enemy).expect("enemy mass while disabled");
    assert!(
        (disabled_mass - initial_mass).abs() < 1e-5,
        "disabled mass {disabled_mass} deviated from {initial_mass}"
    );

    // Step with dt=0.017 (> 1/60s) so every frame advances at least 1 fixed physics step deterministically.
    for _ in 0..200 {
        h.step_frame(0.017);
    }

    let restored_mass = h.body_mass_2d(enemy).expect("enemy mass after re-enable");
    assert!(
        (restored_mass - initial_mass).abs() < 1e-5,
        "restored mass {restored_mass} must equal initial {initial_mass}"
    );
    let logs = h.drain_log_messages();
    let enemy_y = h
        .core
        .world
        .get_copied::<Position>(enemy)
        .expect("enemy pos")
        .y;
    assert!(
        enemy_y < -2.5,
        "enemy must have fallen freely below floor while collider was disabled (enemy_y={enemy_y}, logs={logs:?})"
    );
    assert!(logs.iter().any(|m| m == "ENEMY_FELL:true"), "logs={logs:?}");
    assert!(
        logs.iter().any(|m| m.starts_with("SLEPT:")),
        "sleeper never slept; logs={logs:?}"
    );
    assert!(
        !h.core.world.contains(sensor_b),
        "sensor_b should be despawned"
    );
    assert!(
        logs.iter().any(|m| m == "DESPAWN_CHECK:0:0:2"),
        "despawned sensor_b leaked or sleeper failed to relocate to sensor_b; logs={logs:?}"
    );
    assert!(
        logs.iter()
            .any(|m| { m.starts_with("SUMMARY:") && m.ends_with(":0:1:1") }),
        "expected NeverSleep trigger stay + teleport exit (0 post-tp stays) + despawn exit; logs={logs:?}"
    );
}
