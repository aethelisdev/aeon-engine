// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end integration tests verifying Rhai UI extension reads, intra-tick `UiWriteShadow`
//! consistency, `clear_frame_shadows()` reset behavior, FIFO `UiScriptCommand` emissions,
//! workspace stub generation, and `UiScriptEvent` hook dispatch.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{EntityGuid, ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    ScriptLogLevel, ScriptManager, ScriptTickInputs, UiReadCache, UiScriptCommand,
    UiScriptDragKind, UiScriptEvent, UiScriptLayerKind, UiScriptValue,
};
use ae_scripting_rhai::{RhaiBackend, generate_rhai_workspace_stubs};
use std::fs;
use std::path::Path;

fn make_inputs<'a>(world: &'a mut World, bus: &'a mut DynamicEventBus) -> ScriptTickInputs<'a> {
    ScriptTickInputs {
        world,
        physics: None,
        input: None,
        event_bus: bus,
        platform: None,
    }
}

#[test]
fn rhai_ui_writes_shadow_reads_hooks_and_stubs_work_end_to_end() {
    let stub_dir = std::env::temp_dir().join("aeon_rhai_ui_stubs_check");
    let _ = fs::remove_dir_all(&stub_dir);
    generate_rhai_workspace_stubs(&stub_dir).expect("generate stubs");
    let api_stub = fs::read_to_string(Path::new(&stub_dir).join("Scripts/.aeon/aeon_api.rhai"))
        .expect("read aeon_api.rhai");
    for expected in [
        "fn ui_vm_set_float(",
        "fn ui_vm_get_float(",
        "fn ui_flow_push(",
        "fn ui_theme_set(",
        "fn ui_locale_set(",
        "fn ui_widget_set_float(",
        "fn ui_action_trigger(",
        "on_ui_click(",
    ] {
        assert!(api_stub.contains(expected), "Missing stub `{expected}`");
    }
    let _ = fs::remove_dir_all(&stub_dir);

    let script_src = br#"
        fn on_start(self_ent) {
            ui_vm_set_float("hud", "hp", 75.5);
            ui_vm_set_string("hud", "player", "Aethel");
            ui_vm_collection_push("hud", "bag", "key_red", "Red Key", 1.0);
            ui_flow_push("Pause");
            ui_theme_set("high_contrast");
            ui_locale_set("tr-TR");
            ui_focus_set(self_ent);

            if ui_vm_get_float("hud", "hp") != 75.5 {
                log_error("shadow hp mismatch");
            }
            if ui_vm_get_string("hud", "player") != "Aethel" {
                log_error("shadow string mismatch");
            }
            if ui_vm_collection_len("hud", "bag") != 1 {
                log_error("shadow collection len mismatch");
            }
            if ui_flow_top() != "Pause" || !ui_flow_is_open("Pause") || ui_flow_depth() != 1 {
                log_error("shadow screen flow mismatch");
            }
            if ui_theme_get() != "high_contrast" || ui_locale_get() != "tr-TR" {
                log_error("shadow theme/locale mismatch");
            }
            if ui_focus_get(0) != self_ent {
                log_error("shadow focus mismatch");
            }
        }

        fn on_update(self_ent, _dt) {
            let hp = ui_vm_get_float("hud", "hp");
            if hp == () {
                log_info("UPDATE_HP:none");
            } else {
                log_info("UPDATE_HP:" + hp);
            }
        }

        fn on_ui_click(self_ent, target) {
            ui_vm_set_bool("hud", "clicked", true);
            ui_widget_set_float(target, "UiProgressBar", "value", 0.5);
        }

        fn on_ui_value_changed(self_ent, target, prop, val) {
            ui_vm_set_string("hud", "last_prop", prop);
            ui_vm_set_float("hud", "last_val", val);
        }
    "#;

    let mut world = World::new();
    let entity = world.spawn((
        EntityGuid(901),
        ScriptStack {
            entries: vec![ScriptAttachment::new(
                1,
                "Scripts/ui_test.rhai",
                ScriptLanguageKind::Rhai,
            )],
        },
    ));

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));
    let mut cache = UiReadCache::new();
    cache.set_active_theme("dark");
    cache.set_active_locale("en-US");
    cache.set_screen_flow_meta(true, false, ["Pause".to_string()]);
    manager.extensions_mut().insert(cache);

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/ui_test.rhai").then(|| script_src.to_vec())
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let logs = manager.drain_logs();
    assert!(
        !logs.iter().any(|l| l.level == ScriptLogLevel::Error),
        "Unexpected Rhai error: {logs:?}"
    );
    assert!(logs.iter().any(|l| l.message == "UPDATE_HP:75.5"));

    let cmds = manager.drain_extension_commands::<UiScriptCommand>();
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "hud".to_string(),
        prop_path: "hp".to_string(),
        value: UiScriptValue::Float(75.5),
    }));
    assert!(cmds.contains(&UiScriptCommand::PushScreen {
        route: "Pause".to_string(),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetTheme {
        theme_name: "high_contrast".to_string(),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetLocale {
        locale_code: "tr-TR".to_string(),
    }));

    // Clearing frame shadows drops intra-tick overlay back to baseline cache.
    manager.clear_frame_shadows();
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    let tick2_logs = manager.drain_logs();
    assert!(tick2_logs.iter().any(|l| l.message == "UPDATE_HP:none"));

    // Dispatch UiScriptEvent hooks cleanly via generic extension hook channel.
    let events = vec![
        UiScriptEvent::Click {
            entity_bits: entity.to_bits().get(),
        },
        UiScriptEvent::ValueChanged {
            entity_bits: entity.to_bits().get(),
            widget_type: "UiSlider".to_string(),
            property: "volume".to_string(),
            value: UiScriptValue::Float(0.8),
        },
    ];
    let mut inputs = make_inputs(&mut world, &mut bus);
    manager.dispatch_extension_hooks(
        &mut inputs,
        &events,
        UiScriptEvent::target_entity_bits,
        1.0 / 60.0,
    );

    let hook_cmds = manager.drain_extension_commands::<UiScriptCommand>();
    assert!(hook_cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "hud".to_string(),
        prop_path: "clicked".to_string(),
        value: UiScriptValue::Bool(true),
    }));
    assert!(hook_cmds.contains(&UiScriptCommand::SetWidgetProp {
        entity_bits: entity.to_bits().get(),
        widget_type: "UiProgressBar".to_string(),
        prop_name: "value".to_string(),
        value: UiScriptValue::Float(0.5),
    }));
    assert!(hook_cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "hud".to_string(),
        prop_path: "last_prop".to_string(),
        value: UiScriptValue::Text("volume".to_string()),
    }));
}

#[test]
fn rhai_ui_rejects_nan_invalid_entities_bad_layers_and_accepts_color_overloads() {
    let script_src = br#"
        fn on_start(self_ent) {
            let inv = entity_invalid();
            let nan_val = 0.0 / 0.0;
            let inf_val = 1.0 / 0.0;

            if ui_vm_set_float("hud", "hp", nan_val) { log_error("nan vm float accepted"); }
            if ui_vm_set_float("hud", "hp", inf_val) { log_error("inf vm float accepted"); }
            if ui_vm_collection_push("hud", "bag", "k", "L", nan_val) { log_error("nan push accepted"); }
            if ui_vm_set_color("hud", "tint", nan_val, 0.5, 0.5, 1.0) { log_error("nan color accepted"); }
            if ui_vm_set_color("hud", "tint", [1.0, 2.0]) { log_error("short array color accepted"); }
            if ui_widget_set_float(self_ent, "UiSlider", "value", nan_val) { log_error("nan widget float"); }
            if ui_widget_set_color(self_ent, "UiPanel", "color", [1.0, inf_val, 0.0, 1.0]) {
                log_error("inf array widget color");
            }
            if ui_widget_set_vec2(self_ent, "UiRenderTransform", "translation", nan_val, 0.0) {
                log_error("nan widget vec2 accepted");
            }
            if ui_widget_set_vec2(self_ent, "UiRenderTransform", "scale", [1.0, inf_val]) {
                log_error("inf array widget vec2 accepted");
            }
            if ui_widget_set_vec2(self_ent, "UiRenderTransform", "scale", [1.0]) {
                log_error("short array widget vec2 accepted");
            }
            if ui_widget_set_vec2(inv, "UiRenderTransform", "translation", 1.0, 2.0) {
                log_error("invalid entity widget vec2 accepted");
            }
            if ui_widget_set_visible(inv, true) { log_error("invalid entity accepted"); }
            if ui_layer_push(self_ent, 99, false) { log_error("bad layer kind accepted"); }
            if ui_layer_push(inv, 4, true) { log_error("invalid layer entity accepted"); }
            if ui_list_set_count(self_ent, -1) { log_error("negative list count accepted"); }

            // Color overloads (`ColorRgba` and 4-element `Array`) + remaining control bindings:
            if !ui_vm_set_color("hud", "c_struct", color_rgba(0.25, 0.5, 0.75, 1.0)) {
                log_error("ColorRgba vm overload failed");
            }
            if !ui_vm_set_color("hud", "c_arr", [0.1, 0.2, 0.3, 0.9]) {
                log_error("Array vm overload failed");
            }
            if !ui_widget_set_color(self_ent, "UiPanel", "bg", color_rgba(0.2, 0.4, 0.6, 0.8)) {
                log_error("ColorRgba widget overload failed");
            }
            if !ui_widget_set_color(self_ent, "UiPanel", "fg", [0.3, 0.6, 0.9, 1.0]) {
                log_error("Array widget overload failed");
            }
            if !ui_widget_set_vec2(self_ent, "UiRenderTransform", "translation", 4.0, -2.0) {
                log_error("scalar vec2 overload failed");
            }
            if !ui_widget_set_vec2(self_ent, "UiRenderTransform", "scale", [1.05, 1.3]) {
                log_error("array vec2 overload failed");
            }
            if !ui_layer_push(self_ent, 2, false) || !ui_layer_pop(self_ent) {
                log_error("Overlay layer commands failed");
            }
            if !ui_anim_play(self_ent, "pulse") || !ui_anim_stop(self_ent, "pulse") {
                log_error("anim commands failed");
            }
            if !ui_list_set_count(self_ent, 12) || !ui_list_scroll_to(self_ent, 3) {
                log_error("virtual list commands failed");
            }
            if !ui_action_trigger(self_ent, "confirm") {
                log_error("action trigger command failed");
            }
            if abs(ui_vm_get_color("hud", "c_arr")[3] - 0.9) > 0.001 {
                log_error("shadow array color mismatch");
            }
        }
    "#;

    let mut world = World::new();
    let entity = world.spawn((
        EntityGuid(902),
        ScriptStack {
            entries: vec![ScriptAttachment::new(
                1,
                "Scripts/ui_edge.rhai",
                ScriptLanguageKind::Rhai,
            )],
        },
    ));
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/ui_edge.rhai").then(|| script_src.to_vec())
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let logs = manager.drain_logs();
    assert!(
        !logs.iter().any(|l| l.level == ScriptLogLevel::Error),
        "Unexpected negative/overload error: {logs:?}"
    );
    let cmds = manager.drain_extension_commands::<UiScriptCommand>();
    let ebits = entity.to_bits().get();
    assert!(cmds.contains(&UiScriptCommand::PushLayer {
        entity_bits: ebits,
        layer: UiScriptLayerKind::Overlay,
        dismiss_outside: false,
    }));
    assert!(cmds.contains(&UiScriptCommand::PopLayer { entity_bits: ebits }));
    assert!(cmds.contains(&UiScriptCommand::PlayAnim {
        entity_bits: ebits,
        clip_name: "pulse".to_string(),
    }));
    assert!(cmds.contains(&UiScriptCommand::StopAnim {
        entity_bits: ebits,
        clip_name: "pulse".to_string(),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetVirtualListCount {
        entity_bits: ebits,
        count: 12,
    }));
    assert!(cmds.contains(&UiScriptCommand::ScrollVirtualListTo {
        entity_bits: ebits,
        index: 3,
    }));
    assert!(cmds.contains(&UiScriptCommand::TriggerAction {
        entity_bits: ebits,
        action_name: "confirm".to_string(),
    }));
}

#[test]
fn rhai_ui_remaining_hooks_ae_aliases_and_sharded_lanes() {
    let script_src = br#"
        fn ae_on_ui_submit(self_ent, target, text) {
            ui_vm_set_string("h", "sub", text);
        }
        fn ae_on_ui_focus(self_ent, target, focused, player_index) {
            ui_vm_set_int("h", "foc_p", player_index);
        }
        fn ae_on_ui_screen_transition(self_ent, route, entered) {
            ui_vm_set_bool("h", "scr_in", entered);
        }
        fn ae_on_ui_drag(self_ent, src, dst, kind, payload_key) {
            ui_vm_set_string("h", "drag", kind + ":" + payload_key);
        }
        fn ae_on_ui_action(self_ent, target, action_name) {
            ui_vm_set_string("h", "act", action_name);
        }
        fn ae_on_ui_list_bind(self_ent, list_ent, item_ent, data_index, data_key) {
            ui_vm_set_string("h", "bind", data_key + ":" + data_index);
        }
        fn on_ui_pointer_down(self_ent, target) {
            ui_vm_set_bool("h", "pdown", true);
        }
        fn on_ui_pointer_up(self_ent, target, button) {
            ui_vm_set_int("h", "pup_btn", button);
        }
    "#;

    let mut world = World::new();
    let entity = world.spawn((
        EntityGuid(903),
        ScriptStack {
            entries: vec![ScriptAttachment::new(
                1,
                "Scripts/ui_hooks.rhai",
                ScriptLanguageKind::Rhai,
            )],
        },
    ));
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/ui_hooks.rhai").then(|| script_src.to_vec())
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    let _ = manager.drain_extension_commands::<UiScriptCommand>();

    let ebits = entity.to_bits().get();
    let events = vec![
        UiScriptEvent::Submit {
            entity_bits: ebits,
            text: "Aethel".to_string(),
        },
        UiScriptEvent::FocusChanged {
            entity_bits: ebits,
            focused: true,
            player_index: 2,
        },
        UiScriptEvent::ScreenTransition {
            listener_entity_bits: ebits,
            route: "Settings".to_string(),
            entered: true,
        },
        UiScriptEvent::DragEvent {
            source_bits: ebits,
            target_bits: ebits,
            kind: UiScriptDragKind::Drop,
            payload_key: "sword".to_string(),
        },
        UiScriptEvent::ActionTriggered {
            entity_bits: ebits,
            action_name: "open_inv".to_string(),
        },
        UiScriptEvent::VirtualListBindItem {
            list_entity_bits: ebits,
            item_entity_bits: ebits,
            data_index: 7,
            data_key: "slot_7".to_string(),
        },
        UiScriptEvent::PointerDown {
            entity_bits: ebits,
            button: 0,
        },
        UiScriptEvent::PointerUp {
            entity_bits: ebits,
            button: 1,
        },
    ];
    let mut inputs = make_inputs(&mut world, &mut bus);
    manager.dispatch_extension_hooks(
        &mut inputs,
        &events,
        UiScriptEvent::target_entity_bits,
        1.0 / 60.0,
    );
    let cmds = manager.drain_extension_commands::<UiScriptCommand>();
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "sub".to_string(),
        value: UiScriptValue::Text("Aethel".to_string()),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "foc_p".to_string(),
        value: UiScriptValue::Int(2),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "scr_in".to_string(),
        value: UiScriptValue::Bool(true),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "drag".to_string(),
        value: UiScriptValue::Text("drop:sword".to_string()),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "pdown".to_string(),
        value: UiScriptValue::Bool(true),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "pup_btn".to_string(),
        value: UiScriptValue::Int(1),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "act".to_string(),
        value: UiScriptValue::Text("open_inv".to_string()),
    }));
    assert!(cmds.contains(&UiScriptCommand::SetViewModelProp {
        vm_name: "h".to_string(),
        prop_path: "bind".to_string(),
        value: UiScriptValue::Text("slot_7:7".to_string()),
    }));

    // 4-worker Sharded lane isolation test: each worker's UiWriteShadow remains private.
    let lane_script = br#"
        fn on_update(self_ent, _dt) {
            let tag = "" + self_ent.bits();
            ui_vm_set_string("lane", "owner", tag);
            ui_vm_set_string("lane", "only_" + tag, "ok");
            if ui_vm_get_string("lane", "owner") != tag {
                log_error("sharded UI shadow cross-talk detected");
            }
        }
    "#;
    let mut shard_world = World::new();
    for g in 1..=8u128 {
        shard_world.spawn((
            EntityGuid(1000 + g),
            ScriptStack {
                entries: vec![
                    ScriptAttachment::new(1, "Scripts/ui_shard.rhai", ScriptLanguageKind::Rhai)
                        .with_parallel(true),
                ],
            },
        ));
    }
    let mut shard_mgr = ScriptManager::new();
    shard_mgr.set_parallel_worker_count(Some(4));
    shard_mgr.register_backend(Box::new(RhaiBackend::new()));
    let mut shard_bus = DynamicEventBus::new();
    let mut shard_loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/ui_shard.rhai").then(|| lane_script.to_vec())
    };
    shard_mgr.step_variable_frame(
        &mut make_inputs(&mut shard_world, &mut shard_bus),
        &mut shard_loader,
        1.0 / 60.0,
    );
    let shard_logs = shard_mgr.drain_logs();
    assert!(
        !shard_logs.iter().any(|l| l.level == ScriptLogLevel::Error),
        "Sharded Rhai UI error: {shard_logs:?}"
    );
}
