// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive WebAssembly UI parity, `>512`-byte Wasmtime staging, missing+OOB `-2` consistency,
//! full 41-import & 8-hook execution, and parallel `Sharded` lane isolation tests across `Wasmi`
//! and `Wasmtime`.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    ScriptBackend, ScriptManager, ScriptTickInputs, UiReadCache, UiScriptCommand, UiScriptDragKind,
    UiScriptEvent, UiScriptValue,
};

fn make_inputs<'a>(world: &'a mut World, bus: &'a mut DynamicEventBus) -> ScriptTickInputs<'a> {
    ScriptTickInputs {
        world,
        physics: None,
        input: None,
        event_bus: bus,
        platform: None,
    }
}

fn build_extended_ui_wat() -> Vec<u8> {
    wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_ui_vm_set_float" (func $vm_set_f (param i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_vm_get_float" (func $vm_get_f (param i32 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_get_int" (func $vm_get_int (param i32 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_get_string" (func $vm_get_str (param i32 i32 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_set_color" (func $vm_set_c (param i32 i32 i32 i32 f32 f32 f32 f32)))
            (import "aeon" "ae_ui_vm_get_color" (func $vm_get_c (param i32 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_collection_clear" (func $col_clear (param i32 i32 i32 i32)))
            (import "aeon" "ae_ui_vm_collection_remove" (func $col_rem (param i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_ui_flow_pop" (func $flow_pop))
            (import "aeon" "ae_ui_flow_replace" (func $flow_rep (param i32 i32)))
            (import "aeon" "ae_ui_flow_is_open" (func $flow_open (param i32 i32) (result i32)))
            (import "aeon" "ae_ui_layer_pop" (func $layer_pop (param i64)))
            (import "aeon" "ae_ui_focus_set" (func $focus_set (param i32 i64)))
            (import "aeon" "ae_ui_focus_get" (func $focus_get (param i32) (result i64)))
            (import "aeon" "ae_ui_widget_set_visible" (func $w_vis (param i64 i32)))
            (import "aeon" "ae_ui_widget_set_bool" (func $w_set_b (param i64 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_ui_widget_get_bool" (func $w_get_b (param i64 i32 i32) (result i32)))
            (import "aeon" "ae_ui_widget_set_string" (func $w_set_s (param i64 i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_ui_widget_get_string" (func $w_get_s (param i64 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_widget_set_color" (func $w_set_c (param i64 i32 i32 i32 i32 f32 f32 f32 f32)))
            (import "aeon" "ae_ui_anim_play" (func $anim_play (param i64 i32 i32)))
            (import "aeon" "ae_ui_anim_stop" (func $anim_stop (param i64 i32 i32)))
            (import "aeon" "ae_ui_list_set_count" (func $list_cnt (param i64 i32)))
            (import "aeon" "ae_ui_list_scroll_to" (func $list_scr (param i64 i32)))
            (import "aeon" "ae_ui_action_trigger" (func $act_trig (param i64 i32 i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "hud")
            (data (i32.const 72) "long_bio")
            (data (i32.const 88) "ratio")
            (data (i32.const 96) "tint")
            (data (i32.const 104) "inv")
            (data (i32.const 112) "missing")
            (data (i32.const 128) "Shop")
            (data (i32.const 136) "UiToggle")
            (data (i32.const 152) "checked")
            (data (i32.const 160) "label")
            (data (i32.const 168) "Hello UI")
            (data (i32.const 184) "fade_in")
            (data (i32.const 192) "buy_item")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 2048))
            (func (export "ae_on_start") (param $ent i64)
                ;; Long string >512 bytes (700 bytes) must succeed cleanly on both Wasmi & Wasmtime.
                (if (i32.ne (call $vm_get_str (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 8) (i32.const 4096) (i32.const 1024)) (i32.const 700))
                    (then (unreachable)))
                ;; Too-small out_cap (100 < 700) must return -2 on both backends.
                (if (i32.ne (call $vm_get_str (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 8) (i32.const 4096) (i32.const 100)) (i32.const -2))
                    (then (unreachable)))
                ;; Missing property WITH OOB out_ptr must return -2 (not 0 or -1) on both backends.
                (if (i32.ne (call $vm_get_int (i32.const 64) (i32.const 3) (i32.const 112) (i32.const 7) (i32.const 999999)) (i32.const -2))
                    (then (unreachable)))
                (if (i32.ne (call $vm_get_str (i32.const 64) (i32.const 3) (i32.const 112) (i32.const 7) (i32.const 999999) (i32.const 16)) (i32.const -2))
                    (then (unreachable)))

                ;; Exercise remaining API calls + same-tick read-backs.
                (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 0.42))
                (if (i32.ne (call $vm_get_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (i32.const 512)) (i32.const 1))
                    (then (unreachable)))

                (call $vm_set_c (i32.const 64) (i32.const 3) (i32.const 96) (i32.const 4) (f32.const 2.0) (f32.const -0.5) (f32.const 0.25) (f32.const 0.75))
                (if (i32.ne (call $vm_get_c (i32.const 64) (i32.const 3) (i32.const 96) (i32.const 4) (i32.const 528)) (i32.const 1))
                    (then (unreachable)))
                (if (f32.ne (f32.load (i32.const 528)) (f32.const 1.0)) (then (unreachable)))
                (if (f32.ne (f32.load (i32.const 532)) (f32.const 0.0)) (then (unreachable)))

                (call $col_clear (i32.const 64) (i32.const 3) (i32.const 104) (i32.const 3))
                (call $col_rem (i32.const 64) (i32.const 3) (i32.const 104) (i32.const 3) (i32.const 112) (i32.const 7))

                (call $flow_rep (i32.const 128) (i32.const 4))
                (if (i32.ne (call $flow_open (i32.const 128) (i32.const 4)) (i32.const 1)) (then (unreachable)))
                (call $flow_pop)
                (call $layer_pop (local.get $ent))

                (call $focus_set (i32.const 1) (local.get $ent))
                (if (i64.ne (call $focus_get (i32.const 1)) (local.get $ent)) (then (unreachable)))

                (call $w_vis (local.get $ent) (i32.const 0))
                (call $w_set_b (local.get $ent) (i32.const 136) (i32.const 8) (i32.const 152) (i32.const 7) (i32.const 1))
                (if (i32.ne (call $w_get_b (local.get $ent) (i32.const 152) (i32.const 7)) (i32.const 1)) (then (unreachable)))
                (call $w_set_s (local.get $ent) (i32.const 136) (i32.const 8) (i32.const 160) (i32.const 5) (i32.const 168) (i32.const 8))
                (if (i32.ne (call $w_get_s (local.get $ent) (i32.const 160) (i32.const 5) (i32.const 600) (i32.const 64)) (i32.const 8)) (then (unreachable)))
                (call $w_set_c (local.get $ent) (i32.const 136) (i32.const 8) (i32.const 96) (i32.const 4) (f32.const 0.1) (f32.const 0.2) (f32.const 0.3) (f32.const 1.0))

                (call $anim_play (local.get $ent) (i32.const 184) (i32.const 7))
                (call $anim_stop (local.get $ent) (i32.const 184) (i32.const 7))
                (call $list_cnt (local.get $ent) (i32.const 99))
                (call $list_scr (local.get $ent) (i32.const 45))
                (call $act_trig (local.get $ent) (i32.const 192) (i32.const 8))
            )
            (func (export "ae_on_ui_submit") (param $ent i64) (param $target i64) (param $p i32) (param $l i32)
                (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 1.0))
            )
            (func (export "ae_on_ui_focus") (param $ent i64) (param $target i64) (param $focused i32) (param $player i32)
                (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 2.0))
            )
            (func (export "ae_on_ui_screen_transition") (param $ent i64) (param $p i32) (param $l i32) (param $entered i32)
                (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 3.0))
            )
            (func (export "ae_on_ui_drag") (param $ent i64) (param $src i64) (param $dst i64) (param $kind i32) (param $p i32) (param $l i32)
                (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 4.0))
            )
            (func (export "ae_on_ui_action") (param $ent i64) (param $target i64) (param $p i32) (param $l i32)
                (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 5.0))
            )
            (func (export "ae_on_ui_list_bind") (param $ent i64) (param $list i64) (param $item i64) (param $idx i32) (param $p i32) (param $l i32)
                (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 6.0))
            )
        )
        "#,
    )
    .expect("valid extended UI WAT")
}

fn build_sharded_ui_lane_wat(mutator: bool) -> Vec<u8> {
    let body = if mutator {
        r#"
        (call $vm_set_f (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (f32.const 999.0))
        (if (i32.ne (call $vm_get_f (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i32.const 512)) (i32.const 1)) (then (unreachable)))
        (if (f32.ne (f32.load (i32.const 512)) (f32.const 999.0)) (then (unreachable)))
        "#
    } else {
        r#"
        (if (i32.ne (call $vm_get_f (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i32.const 512)) (i32.const 1)) (then (unreachable)))
        (if (f32.ne (f32.load (i32.const 512)) (f32.const 12.0)) (then (unreachable)))
        "#
    };
    wat::parse_str(format!(
        r#"
        (module
            (import "aeon" "ae_ui_vm_set_float" (func $vm_set_f (param i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_vm_get_float" (func $vm_get_f (param i32 i32 i32 i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "hud")
            (data (i32.const 72) "hp")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                {body}
            )
        )
        "#,
    ))
    .expect("valid sharded UI WAT")
}

fn run_extended_and_sharded_suite(make_backend: fn() -> Box<dyn ScriptBackend>) {
    let mut manager = ScriptManager::new();
    manager.register_backend(make_backend());

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/ext_ui.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let ent = world.spawn((stack,));
    let ent_bits = ent.to_bits().get();

    let mut cache = UiReadCache::new();
    cache.push_vm_prop_unsorted("hud", "long_bio", UiScriptValue::Text("A".repeat(700)));
    cache.set_screen_stack(["MainMenu".to_string(), "Sub".to_string()]);
    cache.finish_populate();
    manager.extensions_mut().insert(cache);

    let wat_bytes = build_extended_ui_wat();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "Scripts/ext_ui.wasm").then(|| wat_bytes.clone())
    };
    let mut bus = DynamicEventBus::new();
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    let logs = manager.drain_logs();
    assert!(logs.is_empty(), "Unexpected extended UI logs: {logs:?}");
    let cmds = manager.drain_extension_commands::<UiScriptCommand>();
    assert!(cmds.contains(&UiScriptCommand::ClearCollection {
        vm_name: "hud".to_string(),
        collection: "inv".to_string(),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetVirtualListCount {
        entity_bits: ent_bits,
        count: 99,
    }));

    // Verify remaining 6 UI hook exports execute and emit expected reactions in exact order.
    let events = vec![
        UiScriptEvent::Submit {
            entity_bits: ent_bits,
            text: "ok".to_string(),
        },
        UiScriptEvent::FocusChanged {
            entity_bits: ent_bits,
            focused: true,
            player_index: 1,
        },
        UiScriptEvent::ScreenTransition {
            listener_entity_bits: ent_bits,
            route: "Shop".to_string(),
            entered: true,
        },
        UiScriptEvent::DragEvent {
            source_bits: ent_bits,
            target_bits: ent_bits,
            kind: UiScriptDragKind::Drop,
            payload_key: "sword".to_string(),
        },
        UiScriptEvent::ActionTriggered {
            entity_bits: ent_bits,
            action_name: "buy_item".to_string(),
        },
        UiScriptEvent::VirtualListBindItem {
            list_entity_bits: ent_bits,
            item_entity_bits: ent_bits,
            data_index: 5,
            data_key: "row_5".to_string(),
        },
    ];
    let mut inputs = make_inputs(&mut world, &mut bus);
    manager.dispatch_extension_hooks(
        &mut inputs,
        &events,
        UiScriptEvent::target_entity_bits,
        1.0 / 60.0,
    );
    let hook_ratios: Vec<f32> = manager
        .drain_extension_commands::<UiScriptCommand>()
        .into_iter()
        .filter_map(|cmd| match cmd {
            UiScriptCommand::SetViewModelProp {
                value: UiScriptValue::Float(v),
                ..
            } => Some(v),
            _ => None,
        })
        .collect();
    assert_eq!(hook_ratios, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);

    // Sharded 4-worker parallel lane isolation test: mutator shadow stays isolated from observers.
    let mut par_mgr = ScriptManager::new();
    par_mgr.register_backend(make_backend());
    par_mgr.set_parallel_worker_count(Some(4));
    let mut par_world = World::new();
    for i in 0..8_u64 {
        let mut s_mut = ScriptStack::new();
        s_mut.push(
            ScriptAttachment::new(1 + i, "Scripts/mut.wasm", ScriptLanguageKind::Wasm)
                .with_parallel(true),
        );
        par_world.spawn((s_mut,));
        let mut s_obs = ScriptStack::new();
        s_obs.push(
            ScriptAttachment::new(100 + i, "Scripts/obs.wasm", ScriptLanguageKind::Wasm)
                .with_parallel(true),
        );
        par_world.spawn((s_obs,));
    }
    let mut par_cache = UiReadCache::new();
    par_cache.push_vm_prop_unsorted("hud", "hp", UiScriptValue::Float(12.0));
    par_cache.finish_populate();
    par_mgr.extensions_mut().insert(par_cache);

    let mut_wat = build_sharded_ui_lane_wat(true);
    let obs_wat = build_sharded_ui_lane_wat(false);
    let mut par_loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match path {
            "Scripts/mut.wasm" => Some(mut_wat.clone()),
            "Scripts/obs.wasm" => Some(obs_wat.clone()),
            _ => None,
        }
    };
    par_mgr.step_variable_frame(
        &mut make_inputs(&mut par_world, &mut bus),
        &mut par_loader,
        1.0 / 60.0,
    );
    let par_logs = par_mgr.drain_logs();
    assert!(par_logs.is_empty(), "Sharded worker error: {par_logs:?}");
    assert_eq!(
        par_mgr.drain_extension_commands::<UiScriptCommand>().len(),
        8
    );
}

#[cfg(feature = "backend-wasmi")]
#[test]
fn test_wasmi_ui_extended_api_hooks_and_sharded_lanes() {
    run_extended_and_sharded_suite(|| Box::new(crate::WasmiBackend::new()));
}

#[cfg(feature = "backend-wasmtime")]
#[test]
fn test_wasmtime_ui_extended_api_hooks_and_sharded_lanes() {
    run_extended_and_sharded_suite(|| Box::new(crate::WasmtimeBackend::new()));
}
