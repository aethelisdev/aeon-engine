// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit, lane-isolation, and fault-injection tests for [`UiReadCache`], [`UiWriteShadow`],
//! [`UiScriptCommand`], [`UiScriptLayerKind`], and [`sanitize_ui_color`].

use super::cache::{
    UiReadCache, UiVirtualListSnapshot, resolve_ui_collection_len, resolve_ui_focus,
    resolve_ui_is_screen_open, resolve_ui_locale, resolve_ui_screen_depth, resolve_ui_theme,
    resolve_ui_top_screen, resolve_ui_virtual_list_count, resolve_ui_vm_prop,
    resolve_ui_widget_prop,
};
use super::commands::UiScriptCommand;
use super::shadow::UiWriteShadow;
use super::types::{
    UiScriptDragKind, UiScriptEvent, UiScriptLayerKind, UiScriptValue, sanitize_ui_color,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
use crate::symbols::SymbolInterner;

#[test]
fn ui_write_shadow_isolates_lanes_and_layers_cleanly_over_read_cache() {
    let mut cache = UiReadCache::new();
    cache.push_vm_prop_unsorted("hud", "hp", UiScriptValue::Float(100.0));
    cache.push_collection_len_unsorted("hud", "items", 2);
    cache.push_widget_prop_unsorted(42, "value", UiScriptValue::Float(0.25));
    cache.push_virtual_list_unsorted(
        99,
        UiVirtualListSnapshot {
            total_count: 10,
            visible_start: 0,
            visible_end: 5,
        },
    );
    cache.set_screen_stack(["Title".to_string(), "Hud".to_string()]);
    cache.set_active_theme("dark");
    cache.set_active_locale("en-US");
    cache.set_focused_entity(0, 777);
    cache.finish_populate();

    let mut lane_a = UiWriteShadow::default();
    let lane_b = UiWriteShadow::default();

    lane_a.record_command(&UiScriptCommand::SetViewModelProp {
        vm_name: "hud".to_string(),
        prop_path: "hp".to_string(),
        value: UiScriptValue::Float(55.0),
    });
    lane_a.record_command(&UiScriptCommand::PushCollectionItem {
        vm_name: "hud".to_string(),
        collection: "items".to_string(),
        item_key: "potion".to_string(),
        label: "Potion".to_string(),
        value: 1.0,
    });
    lane_a.record_command(&UiScriptCommand::PushScreen {
        route: "Pause".to_string(),
    });
    lane_a.record_command(&UiScriptCommand::SetTheme {
        theme_name: "high_contrast".to_string(),
    });
    lane_a.record_command(&UiScriptCommand::SetLocale {
        locale_code: "tr-TR".to_string(),
    });
    lane_a.record_command(&UiScriptCommand::SetFocus {
        player_index: 0,
        entity_bits: 888,
    });
    lane_a.record_command(&UiScriptCommand::SetWidgetProp {
        entity_bits: 42,
        widget_type: "UiSlider".to_string(),
        prop_name: "value".to_string(),
        value: UiScriptValue::Float(0.9),
    });
    lane_a.record_command(&UiScriptCommand::SetVirtualListCount {
        entity_bits: 99,
        count: 24,
    });

    assert_eq!(
        resolve_ui_vm_prop("hud", "hp", Some(&cache), Some(&lane_a)),
        Some(UiScriptValue::Float(55.0))
    );
    assert_eq!(
        resolve_ui_vm_prop("hud", "hp", Some(&cache), Some(&lane_b)),
        Some(UiScriptValue::Float(100.0))
    );
    assert_eq!(
        resolve_ui_collection_len("hud", "items", Some(&cache), Some(&lane_a)),
        3
    );
    assert_eq!(
        resolve_ui_collection_len("hud", "items", Some(&cache), Some(&lane_b)),
        2
    );
    assert_eq!(
        resolve_ui_top_screen(Some(&cache), Some(&lane_a)).as_deref(),
        Some("Pause")
    );
    assert_eq!(resolve_ui_screen_depth(Some(&cache), Some(&lane_a)), 3);
    assert!(resolve_ui_is_screen_open(
        "Hud",
        Some(&cache),
        Some(&lane_a)
    ));
    assert_eq!(
        resolve_ui_top_screen(Some(&cache), Some(&lane_b)).as_deref(),
        Some("Hud")
    );
    assert_eq!(
        resolve_ui_theme(Some(&cache), Some(&lane_a)),
        "high_contrast"
    );
    assert_eq!(resolve_ui_locale(Some(&cache), Some(&lane_a)), "tr-TR");
    assert_eq!(resolve_ui_focus(0, Some(&cache), Some(&lane_a)), 888);
    assert_eq!(resolve_ui_focus(0, Some(&cache), Some(&lane_b)), 777);
    assert_eq!(
        resolve_ui_widget_prop(42, "value", Some(&cache), Some(&lane_a)),
        Some(UiScriptValue::Float(0.9))
    );
    assert_eq!(
        resolve_ui_virtual_list_count(99, Some(&cache), Some(&lane_a)),
        24
    );

    lane_a.clear();
    assert_eq!(
        resolve_ui_vm_prop("hud", "hp", Some(&cache), Some(&lane_a)),
        Some(UiScriptValue::Float(100.0))
    );
}

#[test]
fn extension_registry_command_queue_and_negative_validation() {
    let mut reg = ExtensionReadRegistry::new();
    let mut cache = UiReadCache::new();
    cache.set_active_theme("studio");
    reg.insert(cache);
    assert_eq!(
        reg.get::<UiReadCache>().map(UiReadCache::active_theme),
        Some("studio")
    );

    let symbols = SymbolInterner::new();
    let mut queue = ExtensionCommandQueue::new();
    let cmd: Box<dyn ExtensionCommand> = Box::new(UiScriptCommand::PopScreen);
    cmd.push_resolved(&symbols, &mut queue);
    assert_eq!(
        queue.drain::<UiScriptCommand>(),
        vec![UiScriptCommand::PopScreen]
    );

    // Negative / boundary guards
    assert_eq!(UiScriptLayerKind::from_abi(99), None);
    assert_eq!(sanitize_ui_color([f32::NAN, 0.5, 0.5, 1.0]), None);
    assert_eq!(
        sanitize_ui_color([-1.0, 2.5, 0.25, 0.5]),
        Some([0.0, 1.0, 0.25, 0.5])
    );

    let drag_ev = UiScriptEvent::DragEvent {
        source_bits: 10,
        target_bits: 20,
        kind: UiScriptDragKind::Drop,
        payload_key: "slot_a".to_string(),
    };
    assert_eq!(drag_ev.target_entity_bits(), 20);
    assert_eq!(
        UiScriptLayerKind::from_abi(2),
        Some(UiScriptLayerKind::Overlay)
    );
    assert_eq!(
        UiScriptLayerKind::from_abi(6),
        Some(UiScriptLayerKind::Tooltip)
    );
}

#[test]
fn write_shadow_enforces_keyed_collection_removals_root_screen_and_visible_guards() {
    let mut cache = UiReadCache::new();
    cache.push_collection_keys_unsorted("hud", "inv", vec!["sword".to_string()]);
    cache.push_widget_prop_unsorted(10, "visible", UiScriptValue::Bool(true));
    cache.set_screen_stack(["Main".to_string()]);
    cache.set_screen_flow_meta(true, false, ["Main".to_string(), "Pause".to_string()]);
    cache.finish_populate();

    let mut shadow = UiWriteShadow::default();
    // Removing nonexistent key does not falsely decrement baseline len.
    shadow.record_command(&UiScriptCommand::RemoveCollectionItem {
        vm_name: "hud".to_string(),
        collection: "inv".to_string(),
        item_key: "missing".to_string(),
    });
    assert_eq!(
        resolve_ui_collection_len("hud", "inv", Some(&cache), Some(&shadow)),
        1
    );

    // Removing existing baseline key drops len cleanly to 0.
    shadow.record_command(&UiScriptCommand::RemoveCollectionItem {
        vm_name: "hud".to_string(),
        collection: "inv".to_string(),
        item_key: "sword".to_string(),
    });
    assert_eq!(
        resolve_ui_collection_len("hud", "inv", Some(&cache), Some(&shadow)),
        0
    );

    // Root screen cannot be popped below depth 1, and unknown route cannot be pushed.
    shadow.record_command(&UiScriptCommand::PopScreen);
    shadow.record_command(&UiScriptCommand::PushScreen {
        route: "UnknownScreen".to_string(),
    });
    assert_eq!(resolve_ui_screen_depth(Some(&cache), Some(&shadow)), 1);
    assert_eq!(
        resolve_ui_top_screen(Some(&cache), Some(&shadow)).as_deref(),
        Some("Main")
    );

    // SetWidgetProp("visible") never shadows UiElement::visible (SetVisible).
    shadow.record_command(&UiScriptCommand::SetWidgetProp {
        entity_bits: 10,
        widget_type: "UiPanel".to_string(),
        prop_name: "visible".to_string(),
        value: UiScriptValue::Bool(false),
    });
    assert_eq!(
        resolve_ui_widget_prop(10, "visible", Some(&cache), Some(&shadow)),
        Some(UiScriptValue::Bool(true))
    );
}
