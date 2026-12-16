// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end integration tests verifying Rhai UI extension reads, intra-tick `UiWriteShadow`
//! consistency, `clear_frame_shadows()` reset behavior, FIFO `UiScriptCommand` emissions,
//! workspace stub generation, and `UiScriptEvent` hook dispatch.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{EntityGuid, ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    ScriptLogLevel, ScriptManager, ScriptTickInputs, UiReadCache, UiScriptCommand, UiScriptEvent,
    UiScriptValue,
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
