// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration verification for Faz 3-2:
//! - Deterministic `after` / `every` closure timers, `cancel_timer`, and reload-safe named timers
//! - Watch / REPL expression evaluation (`eval_watch`) over live entity `Scope` & fault safety
//! - Idempotent `Scripts/.aeon/aeon_api.rhai` + `Scripts/rhai.toml` workspace stub generation
//! - Two-way Rhai <-> WASM cross-script calls (`call_script`) and `0 ms` AST hot-reload preservation

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    Position, ScriptAttachment, ScriptLanguageKind, ScriptPropertyValue, ScriptStack, ScriptTag,
};
use ae_scripting::{ScriptManager, ScriptRuntimeStatus, ScriptTickInputs};
use ae_scripting_rhai::{RhaiBackend, RhaiSandboxLimits, generate_rhai_workspace_stubs};
use ae_scripting_wasm::WasmiBackend;
use std::fs;
use std::path::Path;

fn make_inputs<'a>(
    world: &'a mut World,
    event_bus: &'a mut DynamicEventBus,
) -> ScriptTickInputs<'a> {
    ScriptTickInputs {
        world,
        physics: None,
        input: None,
        event_bus,
        platform: None,
    }
}

#[test]
fn test_rhai_after_every_closures_cancel_and_named_reload_continuity() {
    let timers_v1 = br#"
let one_shot_hits = 0;
let repeat_hits = 0;
let reload_hits = 0;
let repeat_token = "";
let stop_now = false;

fn on_start(self_ent) {
    after(0.015, || {
        one_shot_hits += 1;
        self_ent.translate(1.0, 0.0, 0.0);
    });

    repeat_token = every(0.010, |e| {
        repeat_hits += 1;
        e.translate(0.0, 2.0, 0.0);
    });

    after(0.035, "on_reload_survivable");
}

fn on_update(self_ent, _dt) {
    if stop_now && repeat_token != "" {
        cancel_timer(repeat_token);
        repeat_token = "";
    }
}

fn on_reload_survivable(self_ent) {
    reload_hits += 1;
    self_ent.translate(0.0, 0.0, 5.0);
}
"#;

    let timers_v2 = br#"
let one_shot_hits = 0;
let repeat_hits = 0;
let reload_hits = 0;
let repeat_token = "";
let stop_now = false;

fn on_update(self_ent, _dt) {
    if stop_now && repeat_token != "" {
        cancel_timer(repeat_token);
        repeat_token = "";
    }
}

fn on_reload_survivable(self_ent) {
    reload_hits += 1;
    self_ent.translate(0.0, 0.0, 50.0);
}
"#;

    let loop_timer_src = br#"
fn on_start(self_ent) {
    after(0.005, || {
        loop {
            let x = 1;
        }
    });
}
"#;

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::with_limits(RhaiSandboxLimits {
        max_operations: 500,
        ..RhaiSandboxLimits::default()
    })));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/timers.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let entity = world.spawn((stack, Position::zero()));

    let mut fault_stack = ScriptStack::new();
    fault_stack.push(ScriptAttachment::new(
        2,
        "Scripts/loop_timer.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let fault_entity = world.spawn((fault_stack, Position::zero()));

    let mut bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/timers.rhai" => Some(timers_v1.to_vec()),
            "Scripts/loop_timer.rhai" => Some(loop_timer_src.to_vec()),
            _ => None,
        }
    };

    // Frame 0 (dt=0.01): `every(0.01)` fires once (y += 2), `loop_timer` fires (0.005<=0.01) & faults.
    manager.step_variable_frame(&mut make_inputs(&mut world, &mut bus), &mut loader, 0.01);
    assert!(
        matches!(
            manager.status_of(fault_entity.to_bits().get(), 2),
            Some(ScriptRuntimeStatus::Faulted { .. })
        ),
        "runaway timer closure must fault cleanly inside max_operations"
    );
    assert_eq!(
        world.get_copied::<Position>(entity),
        Ok(Position::new(0.0, 2.0, 0.0))
    );

    // Frame 1 (dt=0.01, elapsed=0.02): `after(0.015)` fires once (x += 1) and `every(0.01)` fires second time (y += 2).
    manager.step_variable_frame(&mut make_inputs(&mut world, &mut bus), &mut loader, 0.01);
    assert_eq!(
        world.get_copied::<Position>(entity),
        Ok(Position::new(1.0, 4.0, 0.0))
    );

    // Cancel repeating timer via watch/REPL mutation AND hot-reload `timers_v1` -> `timers_v2` BEFORE t=0.035!
    manager
        .eval_watch(
            &mut make_inputs(&mut world, &mut bus),
            entity,
            1,
            "stop_now = true;",
        )
        .expect("cancel flag via watch");

    let swapped = manager
        .swap_reloaded_module(
            ScriptLanguageKind::Rhai,
            "Scripts/timers.rhai",
            timers_v2,
            &world,
        )
        .expect("hot reload v2");
    assert_eq!(swapped, 1);

    // Advance Frame 2 (dt=0.01, elapsed=0.03): `on_update` cancels `repeat_token`; named reload timer still pending.
    let mut loader_v2 = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/timers.rhai" => Some(timers_v2.to_vec()),
            _ => None,
        }
    };
    manager.step_variable_frame(&mut make_inputs(&mut world, &mut bus), &mut loader_v2, 0.01);
    assert_eq!(
        world.get_copied::<Position>(entity),
        Ok(Position::new(1.0, 4.0, 0.0))
    );

    // Advance Frame 3 (dt=0.01, elapsed=0.04 >= 0.035): pre-reload named timer fires into reloaded `v2` function (+50 Z)!
    manager.step_variable_frame(&mut make_inputs(&mut world, &mut bus), &mut loader_v2, 0.01);
    assert_eq!(
        world.get_copied::<Position>(entity),
        Ok(Position::new(1.0, 4.0, 50.0))
    );
    assert_eq!(
        manager.status_of(entity.to_bits().get(), 1),
        Some(&ScriptRuntimeStatus::Running)
    );
}

#[test]
fn test_rhai_watch_repl_scope_eval_mutation_and_negative_isolation() {
    let script_src = br#"
let speed = 5.0;
let hits = 2;

fn helper_bonus(x) {
    x * 10
}

fn on_update(self_ent, dt) {
    hits += 1;
    self_ent.translate(speed * dt, 0.0, 0.0);
}
"#;

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::with_limits(RhaiSandboxLimits {
        max_operations: 400,
        ..RhaiSandboxLimits::default()
    })));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        10,
        "Scripts/watch.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let entity = world.spawn((stack, Position::zero()));

    let mut bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "Scripts/watch.rhai").then(|| script_src.to_vec())
    };

    // Frame 0: hits -> 3, x -> 5.0 * 0.2 = 1.0
    manager.step_variable_frame(&mut make_inputs(&mut world, &mut bus), &mut loader, 0.2);
    assert_eq!(
        world.get_copied::<Position>(entity),
        Ok(Position::new(1.0, 0.0, 0.0))
    );

    // Inspect scope variable + helper function + live host query `get_position(SELF_ENTITY)`.
    let expr_out = manager
        .eval_watch(
            &mut make_inputs(&mut world, &mut bus),
            entity,
            10,
            "speed * 2.0 + hits + helper_bonus(3)",
        )
        .expect("watch expression");
    assert_eq!(expr_out, "43.0");

    let pos_out = manager
        .eval_watch(
            &mut make_inputs(&mut world, &mut bus),
            entity,
            10,
            "get_position(SELF_ENTITY).x",
        )
        .expect("live host query in watch");
    assert_eq!(pos_out, "1.0");

    // Mutate `speed` via REPL & run a deferred transform command; local `let temp` must rewind cleanly.
    let mut_out = manager
        .eval_watch(
            &mut make_inputs(&mut world, &mut bus),
            entity,
            10,
            "let temp = 999; speed = 25.0; SELF_ENTITY.translate(0.0, 5.0, 0.0); speed + temp",
        )
        .expect("watch mutation");
    assert_eq!(mut_out, "1024.0");
    assert_eq!(
        world.get_copied::<Position>(entity),
        Ok(Position::new(1.0, 5.0, 0.0))
    );
    assert_eq!(
        manager.get_cached_property(entity.to_bits().get(), "temp"),
        None,
        "temporary REPL `let` binding must not pollute entity Scope"
    );

    // Negative boundary checks: empty expression, syntax error, and runaway loop MUST NOT fault live script!
    assert!(
        manager
            .eval_watch(&mut make_inputs(&mut world, &mut bus), entity, 10, "   ")
            .is_err()
    );
    assert!(
        manager
            .eval_watch(
                &mut make_inputs(&mut world, &mut bus),
                entity,
                10,
                "speed + ("
            )
            .is_err()
    );
    assert!(
        manager
            .eval_watch(
                &mut make_inputs(&mut world, &mut bus),
                entity,
                10,
                "loop { let a = 1; }"
            )
            .is_err()
    );
    assert_eq!(
        manager.status_of(entity.to_bits().get(), 10),
        Some(&ScriptRuntimeStatus::Running)
    );

    // Next frame uses mutated `speed = 25.0` (25.0 * 0.2 = 5.0 delta -> x = 6.0).
    manager.step_variable_frame(&mut make_inputs(&mut world, &mut bus), &mut loader, 0.2);
    assert_eq!(
        world.get_copied::<Position>(entity),
        Ok(Position::new(6.0, 5.0, 0.0))
    );
}

#[test]
fn test_rhai_stub_gen_creates_api_and_config_idempotently() {
    assert!(generate_rhai_workspace_stubs(Path::new("")).is_err());

    let temp_root = std::env::temp_dir().join(format!("ae_rhai_stubs_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_root);

    let paths = generate_rhai_workspace_stubs(&temp_root).expect("generate stubs");
    assert!(paths.api_stub_path.ends_with("Scripts/.aeon/aeon_api.rhai"));
    assert!(paths.config_path.ends_with("Scripts/rhai.toml"));

    let stub_text = fs::read_to_string(&paths.api_stub_path).expect("read stub");
    for symbol in [
        "const SELF_ENTITY",
        "fn after(",
        "fn every(",
        "fn cancel_timer(",
        "fn physics_raycast(",
        "fn batch_set_transforms(",
        "fn on_update(",
    ] {
        assert!(stub_text.contains(symbol), "missing stub entry `{symbol}`");
    }

    let config_text = fs::read_to_string(&paths.config_path).expect("read config");
    assert!(config_text.contains("prelude = \".aeon/aeon_api.rhai\""));
    assert!(config_text.contains("roots = [\".\"]"));

    // Idempotent second call preserves mtime without touching unchanged files.
    let mtime_before = fs::metadata(&paths.api_stub_path)
        .expect("meta before")
        .modified()
        .expect("mtime");
    let _ = generate_rhai_workspace_stubs(&temp_root).expect("repeat generate");
    let mtime_after = fs::metadata(&paths.api_stub_path)
        .expect("meta after")
        .modified()
        .expect("mtime");
    assert_eq!(mtime_before, mtime_after);

    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
fn test_rhai_and_wasm_two_way_cross_calls_and_0ms_ast_reload() {
    let player_rhai_v1 = br#"
let hp = 100;
let called_once = false;

fn on_update(self_ent, _dt) {
    if !called_once {
        called_once = true;
        let enemies = find_by_tag("Enemy");
        if enemies.len() > 0 {
            call_script(enemies[0], "Scripts/enemy.wasm", "take_damage", "ping");
        }
    }
}

fn on_enemy_reply(self_ent, payload) {
    if payload == "pong" {
        hp += 42;
        self_ent.translate(7.0, 0.0, 0.0);
    }
    "ack"
}
"#;

    let player_rhai_v2 = br#"
let hp = 100;
let shield = 50;
let called_once = false;

fn on_update(self_ent, _dt) {
    if called_once {
        self_ent.translate(0.0, 1.0, 0.0);
    }
}
"#;

    let enemy_wat = r#"
    (module
        (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
        (import "aeon" "ae_translate" (func $translate (param i64 f32 f32 f32)))
        (import "aeon" "ae_find_by_tag" (func $find_tag (param i32 i32 i32) (result i32)))
        (import "aeon" "ae_call_script" (func $call_script (param i64 i32 i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 64) "Player")
        (data (i32.const 80) "Scripts/player.rhai")
        (data (i32.const 112) "on_enemy_reply")
        (data (i32.const 144) "pong")
        (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
        (func (export "ae_on_custom_call")
            (param $ent i64) (param $fn_ptr i32) (param $fn_len i32) (param $pay_ptr i32) (param $pay_len i32)
            (result i32)
            (local $tag_sym i32)
            (local $found i32)
            (local $player i64)
            (local $script_sym i32)
            (local $cb_sym i32)
            ;; Verify payload == "ping" ('p' = 112, len = 4)
            (if (i32.and
                    (i32.eq (i32.load8_u (local.get $pay_ptr)) (i32.const 112))
                    (i32.eq (local.get $pay_len) (i32.const 4)))
                (then
                    (call $translate (local.get $ent) (f32.const 0.0) (f32.const 13.0) (f32.const 0.0))
                    (local.set $tag_sym (call $intern (i32.const 64) (i32.const 6)))
                    (local.set $found (call $find_tag (local.get $tag_sym) (i32.const 256) (i32.const 4)))
                    (if (i32.gt_s (local.get $found) (i32.const 0))
                        (then
                            (local.set $player (i64.load (i32.const 256)))
                            (local.set $script_sym (call $intern (i32.const 80) (i32.const 19)))
                            (local.set $cb_sym (call $intern (i32.const 112) (i32.const 14)))
                            (drop (call $call_script (local.get $player) (local.get $script_sym) (local.get $cb_sym) (i32.const 144) (i32.const 4)))
                        )
                    )
                )
            )
            (i32.const 0)
        )
    )
    "#;
    let enemy_wasm = wat::parse_str(enemy_wat).expect("valid WAT module");

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));
    manager.register_backend(Box::new(WasmiBackend::new()));

    let mut world = World::new();

    let mut player_stack = ScriptStack::new();
    player_stack.push(ScriptAttachment::new(
        1,
        "Scripts/player.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let player_ent = world.spawn((
        player_stack,
        ScriptTag {
            tag: "Player".to_owned(),
        },
        Position::zero(),
    ));

    let mut enemy_stack = ScriptStack::new();
    enemy_stack.push(ScriptAttachment::new(
        2,
        "Scripts/enemy.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let enemy_ent = world.spawn((
        enemy_stack,
        ScriptTag {
            tag: "Enemy".to_owned(),
        },
        Position::zero(),
    ));

    let mut bus = DynamicEventBus::new();
    let mut loader = |path: &str, lang: ScriptLanguageKind| -> Option<Vec<u8>> {
        match (path, lang) {
            ("Scripts/player.rhai", ScriptLanguageKind::Rhai) => Some(player_rhai_v1.to_vec()),
            ("Scripts/enemy.wasm", ScriptLanguageKind::Wasm) => Some(enemy_wasm.clone()),
            _ => None,
        }
    };

    // Frame 0 triggers two-way Rhai -> WASM -> Rhai cross calls in the same frame!
    manager.step_variable_frame(&mut make_inputs(&mut world, &mut bus), &mut loader, 0.016);

    assert_eq!(
        world.get_copied::<Position>(enemy_ent),
        Ok(Position::new(0.0, 13.0, 0.0))
    );
    assert_eq!(
        world.get_copied::<Position>(player_ent),
        Ok(Position::new(7.0, 0.0, 0.0))
    );
    assert_eq!(
        manager.get_cached_property(player_ent.to_bits().get(), "hp"),
        Some(ScriptPropertyValue::Int(142))
    );

    // AST hot-reload preserves mutated `hp = 142` and initializes new `shield = 50`.
    let swapped = manager
        .swap_reloaded_module(
            ScriptLanguageKind::Rhai,
            "Scripts/player.rhai",
            player_rhai_v2,
            &world,
        )
        .expect("reload player v2");
    assert_eq!(swapped, 1);
    assert_eq!(manager.reload_count(player_ent.to_bits().get(), 1), Some(1));

    let mut loader_v2 = |path: &str, lang: ScriptLanguageKind| -> Option<Vec<u8>> {
        match (path, lang) {
            ("Scripts/player.rhai", ScriptLanguageKind::Rhai) => Some(player_rhai_v2.to_vec()),
            ("Scripts/enemy.wasm", ScriptLanguageKind::Wasm) => Some(enemy_wasm.clone()),
            _ => None,
        }
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader_v2,
        0.016,
    );
    assert_eq!(
        world.get_copied::<Position>(player_ent),
        Ok(Position::new(7.0, 1.0, 0.0))
    );
    assert_eq!(
        manager.eval_watch(
            &mut make_inputs(&mut world, &mut bus),
            player_ent,
            1,
            "hp + shield"
        ),
        Ok("192".to_owned())
    );
}
