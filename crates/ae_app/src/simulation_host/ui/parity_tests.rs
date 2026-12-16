// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! U3.4 Exit Gate: End-to-end dual-engine runtime UI parity tests proving identical
//! `UiViewModel`, `UiScreenFlowController`, `UiStyleEngine`, `UiLocalizationManager`,
//! `UiVirtualList`, ECS widget mutations, and `UiScriptEvent` hook results across **Rhai**
//! and **WebAssembly** (`Wasmi` + optional `Wasmtime`).

use super::bridge::UiScriptBridge;
use super::runtime::UiRuntimeState;
use ae_core::events::DynamicEventBus;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, ScriptAttachment, ScriptLanguageKind, ScriptStack, UiCanvas, UiElement, UiSlider,
    UiText, UiVirtualList,
};
use ae_scripting::{
    ScriptBackend, ScriptLogLevel, ScriptManager, ScriptTickInputs, UiScriptEvent, UiScriptValue,
};
use ae_scripting_rhai::RhaiBackend;
use ae_scripting_wasm::WasmiBackend;
#[cfg(feature = "script-wasmtime")]
use ae_scripting_wasm::WasmtimeBackend;
use ae_ui::flow::{UiFlowAsset, UiLayerKind, UiScreenDescriptor, UiScreenFlowController};
use ae_ui::reactive::{UiLocaleAsset, UiLocalizedText};

const UI_PARITY_RHAI: &str = r#"
fn on_start(self_ent) {
    ui_vm_set_int("hud", "hp", 80);
    if ui_vm_get_int("hud", "hp") != 80 { log_error("Rhai shadow hp mismatch"); }
    ui_vm_set_bool("hud", "muted", true);
    ui_vm_set_float("hud", "ratio", 0.65);
    ui_vm_set_string("hud", "label", "Wave 2");
    ui_vm_collection_push("hud", "inventory", "sword", "Iron Sword", 12.0);

    ui_flow_push("Settings");
    if ui_flow_top() != "Settings" { log_error("Rhai shadow flow_top mismatch"); }
    if ui_flow_depth() != 2 { log_error("Rhai shadow flow_depth mismatch"); }

    ui_theme_set("high_contrast");
    ui_locale_set("tr-TR");
    ui_widget_set_float(self_ent, "UiSlider", "value", 0.9);
    ui_list_set_count(self_ent, 42);
    ui_list_scroll_to(self_ent, 10);
    ui_widget_set_visible(self_ent, false);
    ui_action_trigger(self_ent, "open_shop");
}

fn on_ui_click(self_ent, target) {
    ui_vm_set_bool("hud", "clicked", true);
}

fn on_ui_value_changed(self_ent, target, prop, val) {
    ui_vm_set_float("hud", "last_val", val);
}

fn on_ui_action(self_ent, target, action_name) {
    ui_vm_set_bool("hud", "action_ran", true);
}
"#;

fn build_ui_parity_wat() -> Vec<u8> {
    wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_ui_vm_set_int" (func $vm_set_int (param i32 i32 i32 i32 i64)))
            (import "aeon" "ae_ui_vm_get_int" (func $vm_get_int (param i32 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_set_bool" (func $vm_set_bool (param i32 i32 i32 i32 i32)))
            (import "aeon" "ae_ui_vm_set_float" (func $vm_set_float (param i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_vm_set_string" (func $vm_set_str (param i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_ui_vm_collection_push" (func $col_push (param i32 i32 i32 i32 i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_flow_push" (func $flow_push (param i32 i32)))
            (import "aeon" "ae_ui_flow_top" (func $flow_top (param i32 i32) (result i32)))
            (import "aeon" "ae_ui_flow_depth" (func $flow_depth (result i32)))
            (import "aeon" "ae_ui_theme_set" (func $theme_set (param i32 i32)))
            (import "aeon" "ae_ui_locale_set" (func $locale_set (param i32 i32)))
            (import "aeon" "ae_ui_widget_set_float" (func $w_set_f (param i64 i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_widget_set_visible" (func $w_set_vis (param i64 i32)))
            (import "aeon" "ae_ui_list_set_count" (func $list_cnt (param i64 i32)))
            (import "aeon" "ae_ui_list_scroll_to" (func $list_scroll (param i64 i32)))
            (import "aeon" "ae_ui_action_trigger" (func $act_trig (param i64 i32 i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "hud")
            (data (i32.const 72) "hp")
            (data (i32.const 80) "muted")
            (data (i32.const 88) "ratio")
            (data (i32.const 96) "label")
            (data (i32.const 104) "Wave 2")
            (data (i32.const 112) "inventory")
            (data (i32.const 128) "sword")
            (data (i32.const 136) "Iron Sword")
            (data (i32.const 152) "Settings")
            (data (i32.const 168) "high_contrast")
            (data (i32.const 184) "tr-TR")
            (data (i32.const 192) "UiSlider")
            (data (i32.const 208) "value")
            (data (i32.const 216) "open_shop")
            (data (i32.const 232) "clicked")
            (data (i32.const 240) "last_val")
            (data (i32.const 256) "action_ran")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_start") (param $ent i64)
                (call $vm_set_int (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i64.const 80))
                (if (i32.ne (call $vm_get_int (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i32.const 512)) (i32.const 1))
                    (then (unreachable)))
                (if (i64.ne (i64.load (i32.const 512)) (i64.const 80))
                    (then (unreachable)))

                (call $vm_set_bool (i32.const 64) (i32.const 3) (i32.const 80) (i32.const 5) (i32.const 1))
                (call $vm_set_float (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const 0.65))
                ;; NaN float must be safely rejected without corrupting ViewModel state.
                (call $vm_set_float (i32.const 64) (i32.const 3) (i32.const 88) (i32.const 5) (f32.const nan))
                (call $vm_set_str (i32.const 64) (i32.const 3) (i32.const 96) (i32.const 5) (i32.const 104) (i32.const 6))
                (call $col_push (i32.const 64) (i32.const 3) (i32.const 112) (i32.const 9) (i32.const 128) (i32.const 5) (i32.const 136) (i32.const 10) (f32.const 12.0))

                (call $flow_push (i32.const 152) (i32.const 8))
                (if (i32.ne (call $flow_depth) (i32.const 2))
                    (then (unreachable)))
                (if (i32.ne (call $flow_top (i32.const 544) (i32.const 64)) (i32.const 8))
                    (then (unreachable)))

                (call $theme_set (i32.const 168) (i32.const 13))
                (call $locale_set (i32.const 184) (i32.const 5))
                (call $w_set_f (local.get $ent) (i32.const 192) (i32.const 8) (i32.const 208) (i32.const 5) (f32.const 0.9))
                (call $list_cnt (local.get $ent) (i32.const 42))
                (call $list_scroll (local.get $ent) (i32.const 10))
                (call $w_set_vis (local.get $ent) (i32.const 0))
                (call $act_trig (local.get $ent) (i32.const 216) (i32.const 9))
            )
            (func (export "ae_on_ui_click") (param $ent i64) (param $target i64)
                (call $vm_set_bool (i32.const 64) (i32.const 3) (i32.const 232) (i32.const 7) (i32.const 1))
            )
            (func (export "ae_on_ui_value_changed") (param $ent i64) (param $target i64) (param $pp i32) (param $pl i32) (param $vp i32) (param $vl i32) (param $f f32)
                (call $vm_set_float (i32.const 64) (i32.const 3) (i32.const 240) (i32.const 8) (local.get $f))
            )
            (func (export "ae_on_ui_action") (param $ent i64) (param $target i64) (param $ap i32) (param $al i32)
                (call $vm_set_bool (i32.const 64) (i32.const 3) (i32.const 256) (i32.const 10) (i32.const 1))
            )
        )
        "#,
    )
    .expect("valid parity WAT")
}

#[derive(Debug, PartialEq)]
struct UiParityOutcome {
    vm_hp: Option<i64>,
    vm_muted: Option<bool>,
    vm_ratio_bits: Option<u32>,
    vm_label: Option<String>,
    vm_clicked: Option<bool>,
    vm_last_val_bits: Option<u32>,
    vm_action_ran: Option<bool>,
    vm_inv_len: usize,
    flow_stack: Vec<String>,
    active_theme: String,
    active_locale: String,
    localized_text: String,
    slider_value_bits: u32,
    visible: bool,
    list_count: usize,
    list_scroll_bits: u32,
    recorded_actions: Vec<String>,
}

fn seed_ui_runtime() -> UiRuntimeState {
    let mut rt = UiRuntimeState::new();
    let flow = UiFlowAsset::new(
        "MainMenu",
        vec![
            UiScreenDescriptor::new("MainMenu", UiLayerKind::Menu),
            UiScreenDescriptor::new("Settings", UiLayerKind::Modal),
        ],
        Vec::new(),
    );
    rt.screen_flow = Some(UiScreenFlowController::from_asset(flow).expect("valid UI flow"));

    let mut en = UiLocaleAsset::new("en-US");
    en.insert("greeting", "Hello");
    let mut tr = UiLocaleAsset::new("tr-TR");
    tr.insert("greeting", "Merhaba");
    rt.localization.upsert_table(en).expect("en locale");
    rt.localization.upsert_table(tr).expect("tr locale");
    rt
}

fn make_inputs<'a>(world: &'a mut World, bus: &'a mut DynamicEventBus) -> ScriptTickInputs<'a> {
    ScriptTickInputs {
        world,
        physics: None,
        input: None,
        event_bus: bus,
        platform: None,
    }
}

fn run_ui_parity_scenario(
    backend: Box<dyn ScriptBackend>,
    lang: ScriptLanguageKind,
    script_path: &'static str,
    script_bytes: Vec<u8>,
) -> UiParityOutcome {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(), UiElement::default()));
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(1, script_path, lang));
    let widget = world.spawn((
        Parent(canvas),
        UiElement::default(),
        UiSlider {
            value: 0.1,
            min: 0.0,
            max: 1.0,
            ..Default::default()
        },
        UiVirtualList::new("Inv", 10, 32.0),
        stack,
    ));
    let label_ent: Entity = world.spawn((
        Parent(canvas),
        UiElement::default(),
        UiText {
            text: "Hello".to_string(),
            ..Default::default()
        },
        UiLocalizedText::new("greeting"),
    ));

    let mut rt = seed_ui_runtime();
    let bridge = UiScriptBridge::new();
    let mut manager = ScriptManager::new();
    manager.register_backend(backend);

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == script_path).then(|| script_bytes.clone())
    };

    bridge.begin_script_scope(&world, &rt, manager.extensions_mut());
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    bridge.end_script_scope(&mut world, &mut rt, &mut manager, true);

    // Emit interactive Click & ValueChanged in addition to ActionTriggered queued by script.
    let widget_bits = widget.to_bits().get();
    rt.pending_script_events.push(UiScriptEvent::Click {
        entity_bits: widget_bits,
    });
    rt.pending_script_events.push(UiScriptEvent::ValueChanged {
        entity_bits: widget_bits,
        widget_type: "UiSlider".to_string(),
        property: "value".to_string(),
        value: UiScriptValue::Float(0.75),
    });
    let mut inputs = make_inputs(&mut world, &mut bus);
    bridge.dispatch_pending_hooks(&mut rt, &mut manager, &mut inputs, 1.0 / 60.0);

    let logs = manager.drain_logs();
    assert!(
        !logs.iter().any(|l| l.level == ScriptLogLevel::Error),
        "Unexpected script error for {lang:?}: {logs:?}"
    );

    let vm = rt.bindings.view_model("hud").expect("hud viewmodel");
    let to_i64 = |k: &str| match vm.get(k) {
        Some(ae_ui::core::reflection::UiPropertyValue::Int(v)) => Some(*v),
        _ => None,
    };
    let to_bool = |k: &str| match vm.get(k) {
        Some(ae_ui::core::reflection::UiPropertyValue::Bool(v)) => Some(*v),
        _ => None,
    };
    let to_f32_bits = |k: &str| match vm.get(k) {
        Some(ae_ui::core::reflection::UiPropertyValue::Float(v)) => Some(v.to_bits()),
        _ => None,
    };
    let to_str = |k: &str| match vm.get(k) {
        Some(ae_ui::core::reflection::UiPropertyValue::Text(v)) => Some(v.clone()),
        _ => None,
    };

    let flow_stack = rt
        .screen_flow
        .as_ref()
        .map(|f| f.stack().iter().map(|s| s.screen_id.clone()).collect())
        .unwrap_or_default();
    let slider = world.get_copied::<UiSlider>(widget).expect("UiSlider");
    let elem = world.get_copied::<UiElement>(widget).expect("UiElement");
    let vlist = world
        .get_cloned::<UiVirtualList>(widget)
        .expect("UiVirtualList");
    let loc_txt = world.get_cloned::<UiText>(label_ent).expect("UiText");

    let out = UiParityOutcome {
        vm_hp: to_i64("hp"),
        vm_muted: to_bool("muted"),
        vm_ratio_bits: to_f32_bits("ratio"),
        vm_label: to_str("label"),
        vm_clicked: to_bool("clicked"),
        vm_last_val_bits: to_f32_bits("last_val"),
        vm_action_ran: to_bool("action_ran"),
        vm_inv_len: vm.collection("inventory").map_or(0, |c| c.len()),
        flow_stack,
        active_theme: rt.style_engine.theme().theme_id.clone(),
        active_locale: rt.localization.active_locale().to_owned(),
        localized_text: loc_txt.text,
        slider_value_bits: slider.value.to_bits(),
        visible: elem.visible,
        list_count: vlist.item_count,
        list_scroll_bits: vlist.scroll_offset.to_bits(),
        recorded_actions: rt
            .recorded_action_triggers
            .iter()
            .map(|(_, a)| a.clone())
            .collect(),
    };

    // Negative/reset checks: NaN rejection + mode-transition reset leave clean empty state.
    bridge.reset(&mut rt, manager.extensions_mut());
    assert!(rt.bindings.view_model("hud").is_none());
    assert!(rt.recorded_action_triggers.is_empty());
    out
}

#[test]
fn ui_nan_float_rejected_without_corrupting_viewmodel() {
    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/nan_ui.rhai",
        ScriptLanguageKind::Rhai,
    ));
    world.spawn((stack,));

    let src = r#"
fn on_start(self_ent) {
    ui_vm_set_float("hud", "ratio", 0.5);
    ui_vm_set_float("hud", "ratio", 0.0 / 0.0);
}
"#;
    let mut rt = seed_ui_runtime();
    let bridge = UiScriptBridge::new();
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));
    let mut bus = DynamicEventBus::new();
    let mut loader = |_: &str, _: ScriptLanguageKind| Some(src.as_bytes().to_vec());

    bridge.begin_script_scope(&world, &rt, manager.extensions_mut());
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    bridge.end_script_scope(&mut world, &mut rt, &mut manager, true);

    let logs = manager.drain_logs();
    assert!(
        logs.iter()
            .any(|l| l.level == ScriptLogLevel::Error && l.message.contains("Non-finite"))
    );
    let vm = rt.bindings.view_model("hud").expect("hud viewmodel");
    assert_eq!(
        vm.get("ratio"),
        Some(&ae_ui::core::reflection::UiPropertyValue::Float(0.5))
    );
}

#[test]
fn u3_4_exit_gate_rhai_and_wasm_ui_parity() {
    let rhai = run_ui_parity_scenario(
        Box::new(RhaiBackend::new()),
        ScriptLanguageKind::Rhai,
        "Scripts/ui_parity.rhai",
        UI_PARITY_RHAI.as_bytes().to_vec(),
    );
    let wasm_bytes = build_ui_parity_wat();
    let wasmi = run_ui_parity_scenario(
        Box::new(WasmiBackend::new()),
        ScriptLanguageKind::Wasm,
        "Scripts/ui_parity.wasm",
        wasm_bytes.clone(),
    );

    assert_eq!(rhai, wasmi);
    assert_eq!(rhai.vm_hp, Some(80));
    assert_eq!(rhai.vm_muted, Some(true));
    assert_eq!(rhai.vm_ratio_bits, Some(0.65_f32.to_bits()));
    assert_eq!(rhai.vm_label.as_deref(), Some("Wave 2"));
    assert_eq!(rhai.vm_clicked, Some(true));
    assert_eq!(rhai.vm_last_val_bits, Some(0.75_f32.to_bits()));
    assert_eq!(rhai.vm_action_ran, Some(true));
    assert_eq!(rhai.vm_inv_len, 1);
    assert_eq!(rhai.flow_stack, vec!["MainMenu", "Settings"]);
    assert_eq!(rhai.active_theme, "high_contrast");
    assert_eq!(rhai.active_locale, "tr-TR");
    assert_eq!(rhai.localized_text, "Merhaba");
    assert_eq!(rhai.slider_value_bits, 0.9_f32.to_bits());
    assert!(!rhai.visible);
    assert_eq!(rhai.list_count, 42);
    assert_eq!(rhai.recorded_actions, vec!["open_shop"]);

    #[cfg(feature = "script-wasmtime")]
    {
        let wasmtime = run_ui_parity_scenario(
            Box::new(WasmtimeBackend::new()),
            ScriptLanguageKind::Wasm,
            "Scripts/ui_parity.wasm",
            wasm_bytes,
        );
        assert_eq!(rhai, wasmtime);
    }
}
