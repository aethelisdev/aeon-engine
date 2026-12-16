// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WebAssembly C-ABI UI extension tests verifying `UiWriteShadow` same-tick continuity,
//! out-of-bounds/invalid-UTF-8 `-2` guards, `UiScriptCommand` emission, `dispatch_extension_hooks`
//! UI callbacks (`ae_on_ui_click`, `ae_on_ui_value_changed`), and backend parity across `Wasmi`
//! and `Wasmtime`.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    ScriptBackend, ScriptManager, ScriptTickInputs, UiReadCache, UiScriptCommand, UiScriptEvent,
    UiScriptLayerKind, UiScriptValue,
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

fn seeded_ui_cache(widget_bits: u64) -> UiReadCache {
    let mut cache = UiReadCache::new();
    cache.push_vm_prop_unsorted("hud", "hp", UiScriptValue::Int(100));
    cache.push_widget_prop_unsorted(widget_bits, "value", UiScriptValue::Float(0.25));
    cache.set_screen_stack(["MainMenu".to_string()]);
    cache.set_active_theme("dark");
    cache.set_active_locale("en");
    cache.set_focused_entity(0, widget_bits);
    cache.finish_populate();
    cache
}

fn build_ui_roundtrip_wat() -> Vec<u8> {
    wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_ui_vm_set_int" (func $vm_set_int (param i32 i32 i32 i32 i64)))
            (import "aeon" "ae_ui_vm_get_int" (func $vm_get_int (param i32 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_set_bool" (func $vm_set_bool (param i32 i32 i32 i32 i32)))
            (import "aeon" "ae_ui_vm_get_bool" (func $vm_get_bool (param i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_set_float" (func $vm_set_float (param i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_vm_set_string" (func $vm_set_str (param i32 i32 i32 i32 i32 i32)))
            (import "aeon" "ae_ui_vm_get_string" (func $vm_get_str (param i32 i32 i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_vm_collection_push" (func $col_push (param i32 i32 i32 i32 i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_vm_collection_len" (func $col_len (param i32 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_flow_push" (func $flow_push (param i32 i32)))
            (import "aeon" "ae_ui_flow_top" (func $flow_top (param i32 i32) (result i32)))
            (import "aeon" "ae_ui_flow_depth" (func $flow_depth (result i32)))
            (import "aeon" "ae_ui_theme_set" (func $theme_set (param i32 i32)))
            (import "aeon" "ae_ui_theme_get" (func $theme_get (param i32 i32) (result i32)))
            (import "aeon" "ae_ui_locale_set" (func $locale_set (param i32 i32)))
            (import "aeon" "ae_ui_locale_get" (func $locale_get (param i32 i32) (result i32)))
            (import "aeon" "ae_ui_widget_set_float" (func $w_set_f (param i64 i32 i32 i32 i32 f32)))
            (import "aeon" "ae_ui_widget_get_float" (func $w_get_f (param i64 i32 i32 i32) (result i32)))
            (import "aeon" "ae_ui_layer_push" (func $layer_push (param i64 i32 i32)))
            (memory (export "memory") 1)
            (global $update_pass (mut i32) (i32.const 0))
            (data (i32.const 64) "hud")
            (data (i32.const 72) "hp")
            (data (i32.const 80) "muted")
            (data (i32.const 96) "title")
            (data (i32.const 112) "Ready")
            (data (i32.const 128) "items")
            (data (i32.const 144) "potion")
            (data (i32.const 160) "Health Potion")
            (data (i32.const 192) "PauseMenu")
            (data (i32.const 208) "high_contrast")
            (data (i32.const 232) "tr")
            (data (i32.const 240) "Slider")
            (data (i32.const 256) "value")
            ;; Invalid UTF-8 [0xFF, 0xFE, 0x80] at offset 288.
            (data (i32.const 288) "\ff\fe\80")
            ;; Output scratch region starting at 512 (i64@512, f32@520, buf@544).
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_start") (param $ent i64)
                ;; Negative/boundary OOB check: length > memory size returns -2.
                (if (i32.ne (call $vm_get_int (i32.const 999999) (i32.const 4) (i32.const 72) (i32.const 2) (i32.const 512)) (i32.const -2))
                    (then (unreachable)))
                ;; Negative/boundary invalid UTF-8 check: returns -2.
                (if (i32.ne (call $vm_get_bool (i32.const 288) (i32.const 3) (i32.const 80) (i32.const 5)) (i32.const -2))
                    (then (unreachable)))

                ;; Mutate UI state and verify immediate same-tick read-through via UiWriteShadow.
                (call $vm_set_int (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i64.const 75))
                (if (i32.ne (call $vm_get_int (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i32.const 512)) (i32.const 1))
                    (then (unreachable)))
                (if (i64.ne (i64.load (i32.const 512)) (i64.const 75))
                    (then (unreachable)))

                (call $vm_set_bool (i32.const 64) (i32.const 3) (i32.const 80) (i32.const 5) (i32.const 1))
                (if (i32.ne (call $vm_get_bool (i32.const 64) (i32.const 3) (i32.const 80) (i32.const 5)) (i32.const 1))
                    (then (unreachable)))

                (call $vm_set_str (i32.const 64) (i32.const 3) (i32.const 96) (i32.const 5) (i32.const 112) (i32.const 5))
                (if (i32.ne (call $vm_get_str (i32.const 64) (i32.const 3) (i32.const 96) (i32.const 5) (i32.const 544) (i32.const 64)) (i32.const 5))
                    (then (unreachable)))

                (call $col_push (i32.const 64) (i32.const 3) (i32.const 128) (i32.const 5) (i32.const 144) (i32.const 6) (i32.const 160) (i32.const 13) (f32.const 1.5))
                (if (i32.ne (call $col_len (i32.const 64) (i32.const 3) (i32.const 128) (i32.const 5)) (i32.const 1))
                    (then (unreachable)))

                (call $flow_push (i32.const 192) (i32.const 9))
                (if (i32.ne (call $flow_depth) (i32.const 2))
                    (then (unreachable)))
                (if (i32.ne (call $flow_top (i32.const 544) (i32.const 64)) (i32.const 9))
                    (then (unreachable)))

                (call $theme_set (i32.const 208) (i32.const 13))
                (if (i32.ne (call $theme_get (i32.const 544) (i32.const 64)) (i32.const 13))
                    (then (unreachable)))

                (call $locale_set (i32.const 232) (i32.const 2))
                (if (i32.ne (call $locale_get (i32.const 544) (i32.const 64)) (i32.const 2))
                    (then (unreachable)))

                (call $w_set_f (local.get $ent) (i32.const 240) (i32.const 6) (i32.const 256) (i32.const 5) (f32.const 0.85))
                (if (i32.ne (call $w_get_f (local.get $ent) (i32.const 256) (i32.const 5) (i32.const 520)) (i32.const 1))
                    (then (unreachable)))
                (if (f32.ne (f32.load (i32.const 520)) (f32.const 0.85))
                    (then (unreachable)))

                (call $layer_push (local.get $ent) (i32.const 4) (i32.const 1))
            )
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                ;; Frame 1 Update keeps intra-tick shadow (hp=75); Frame 2 Update after clear_frame_shadows reverts to ReadCache (hp=100).
                (global.set $update_pass (i32.add (global.get $update_pass) (i32.const 1)))
                (if (i32.ne (call $vm_get_int (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i32.const 512)) (i32.const 1))
                    (then (unreachable)))
                (if (i32.eq (global.get $update_pass) (i32.const 1))
                    (then
                        (if (i64.ne (i64.load (i32.const 512)) (i64.const 75))
                            (then (unreachable)))
                    )
                    (else
                        (if (i64.ne (i64.load (i32.const 512)) (i64.const 100))
                            (then (unreachable)))
                    )
                )
            )
            (func (export "ae_on_ui_click") (param $ent i64) (param $target i64)
                (if (i64.ne (local.get $ent) (local.get $target))
                    (then (unreachable)))
                (call $vm_set_int (i32.const 64) (i32.const 3) (i32.const 72) (i32.const 2) (i64.const 42))
            )
            (func (export "ae_on_ui_value_changed") (param $ent i64) (param $target i64) (param $prop_p i32) (param $prop_l i32) (param $text_p i32) (param $text_l i32) (param $val f32)
                (if (i32.ne (local.get $prop_l) (i32.const 5))
                    (then (unreachable)))
                (if (i32.ne (local.get $text_l) (i32.const 0))
                    (then (unreachable)))
                (call $vm_set_float (i32.const 64) (i32.const 3) (i32.const 256) (i32.const 5) (local.get $val))
            )
        )
        "#,
    )
    .expect("valid WAT module")
}

fn run_ui_roundtrip_suite(backend: Box<dyn ScriptBackend>) {
    let mut manager = ScriptManager::new();
    manager.register_backend(backend);

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/ui_test.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let widget = world.spawn((stack,));
    let widget_bits = widget.to_bits().get();

    manager
        .extensions_mut()
        .insert(seeded_ui_cache(widget_bits));

    let wat_bytes = build_ui_roundtrip_wat();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "Scripts/ui_test.wasm").then(|| wat_bytes.clone())
    };
    let mut bus = DynamicEventBus::new();

    // Frame 1 executes ae_on_start (write-through shadow + negative OOB/UTF-8 checks + commands).
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let emitted = manager.drain_extension_commands::<UiScriptCommand>();
    assert_eq!(
        emitted,
        vec![
            UiScriptCommand::SetViewModelProp {
                vm_name: "hud".to_string(),
                prop_path: "hp".to_string(),
                value: UiScriptValue::Int(75),
            },
            UiScriptCommand::SetViewModelProp {
                vm_name: "hud".to_string(),
                prop_path: "muted".to_string(),
                value: UiScriptValue::Bool(true),
            },
            UiScriptCommand::SetViewModelProp {
                vm_name: "hud".to_string(),
                prop_path: "title".to_string(),
                value: UiScriptValue::Text("Ready".to_string()),
            },
            UiScriptCommand::PushCollectionItem {
                vm_name: "hud".to_string(),
                collection: "items".to_string(),
                item_key: "potion".to_string(),
                label: "Health Potion".to_string(),
                value: 1.5,
            },
            UiScriptCommand::PushScreen {
                route: "PauseMenu".to_string(),
            },
            UiScriptCommand::SetTheme {
                theme_name: "high_contrast".to_string(),
            },
            UiScriptCommand::SetLocale {
                locale_code: "tr".to_string(),
            },
            UiScriptCommand::SetWidgetProp {
                entity_bits: widget_bits,
                widget_type: "Slider".to_string(),
                prop_name: "value".to_string(),
                value: UiScriptValue::Float(0.85),
            },
            UiScriptCommand::PushLayer {
                entity_bits: widget_bits,
                layer: UiScriptLayerKind::Modal,
                dismiss_outside: true,
            },
        ]
    );

    // Clear per-frame shadow after draining commands (matching SimulationHost frame end),
    // then Frame 2 verifies ae_on_update reads ReadCache hp=100.
    manager.clear_frame_shadows();
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    let f2_logs = manager.drain_logs();
    assert!(f2_logs.is_empty(), "Unexpected Frame 2 logs: {f2_logs:?}");
    assert!(
        manager
            .drain_extension_commands::<UiScriptCommand>()
            .is_empty()
    );

    // Dispatch UI extension hooks cleanly and confirm callbacks queue reactions.
    let ui_events = vec![
        UiScriptEvent::Click {
            entity_bits: widget_bits,
        },
        UiScriptEvent::ValueChanged {
            entity_bits: widget_bits,
            widget_type: "UiSlider".to_string(),
            property: "value".to_string(),
            value: UiScriptValue::Float(0.75),
        },
    ];
    let mut inputs = make_inputs(&mut world, &mut bus);
    manager.dispatch_extension_hooks(
        &mut inputs,
        &ui_events,
        UiScriptEvent::target_entity_bits,
        1.0 / 60.0,
    );
    let logs = manager.drain_logs();
    let hook_cmds = manager.drain_extension_commands::<UiScriptCommand>();
    assert_eq!(
        hook_cmds,
        vec![
            UiScriptCommand::SetViewModelProp {
                vm_name: "hud".to_string(),
                prop_path: "hp".to_string(),
                value: UiScriptValue::Int(42),
            },
            UiScriptCommand::SetViewModelProp {
                vm_name: "hud".to_string(),
                prop_path: "value".to_string(),
                value: UiScriptValue::Float(0.75),
            },
        ],
        "logs={logs:?}"
    );
}

#[cfg(feature = "backend-wasmi")]
#[test]
fn test_wasmi_ui_roundtrip_oob_shadow_and_hooks() {
    run_ui_roundtrip_suite(Box::new(crate::WasmiBackend::new()));
}

#[cfg(feature = "backend-wasmtime")]
#[test]
fn test_wasmtime_ui_roundtrip_oob_shadow_and_hooks() {
    run_ui_roundtrip_suite(Box::new(crate::WasmtimeBackend::new()));
}
