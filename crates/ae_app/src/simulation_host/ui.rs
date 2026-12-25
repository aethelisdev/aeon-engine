// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cohesive runtime UI subsystem state (`UiRuntimeState`) and scripting host bridge
//! (`UiScriptBridge`) connecting ECS/ViewModel/ScreenFlow/Theme/Localization state cleanly
//! to Rhai and WebAssembly scripts via [`ae_scripting::UiReadCache`] and
//! [`ae_scripting::UiScriptCommand`].

/// Headless `UiReadCache` population and FIFO `UiScriptCommand` execution bridge.
#[cfg(all(feature = "scripting", feature = "ui"))]
pub mod apply;
/// Stateful per-frame UI scripting coordinator bridging ECS runtime state and `ScriptManager`.
#[cfg(all(feature = "scripting", feature = "ui"))]
pub mod bridge;
/// Cohesive runtime interaction host (action router, hold, virtual cursor, gestures, drag-drop,
/// device glyphs/cursor policy, IME, and clipboard).
#[cfg(feature = "ui")]
pub mod interaction;
/// Runtime motion FX state (`UiStateMachine`, springs, morphs, stagger, text animators) and
/// `.aeuitemplate` instance resolution helpers.
#[cfg(feature = "ui")]
pub mod lifecycle;
#[cfg(test)]
mod lifecycle_tests;
/// Live pointer drag updates (`UiSlider`, `UiScrollBar`, `UiSplitter`, `UiVirtualJoystick`),
/// menu/toast/action-bar activations, keybind capture, and virtual list nav host helpers.
#[cfg(feature = "ui")]
pub mod pointer_controls;
/// Authoritative Play-session runtime UI subsystem state (`UiRuntimeState`).
#[cfg(feature = "ui")]
pub mod runtime;
mod runtime_steps;
#[cfg(all(feature = "ui", test))]
mod runtime_tests;
/// Headless read-cache extraction syncing runtime UI state into [`ae_scripting::UiReadCache`].
#[cfg(all(feature = "scripting", feature = "ui"))]
pub mod snapshot;
#[cfg(feature = "ui")]
pub(crate) mod virtual_list_nav;
/// Sandboxed composable WASM widget registry host with atomic hot-reload.
#[cfg(all(feature = "ui", feature = "script-wasmi"))]
pub mod wasm_widgets;
/// Live DOM pointer/hover routing, atomic & composite widget activation, wheel scrolling,
/// `UiActionRouter` + `HoldToConfirm` stepping, preload VRAM, and `UiScriptEvent` emission.
#[cfg(feature = "ui")]
pub mod widget_dispatch;
/// Application-level `#[derive(UiWidget)]` widget registrations.
#[cfg(feature = "ui")]
pub mod widgets;

#[cfg(all(
    test,
    feature = "scripting",
    feature = "ui",
    feature = "script-wasmi",
    feature = "script-rhai"
))]
mod parity_tests;

#[cfg(feature = "scripting")]
pub use apply::apply_ui_commands;
pub use apply::{
    apply_locale_asset_overrides_to_world, sync_all_players_focus, sync_layer_stack_bidirectional,
};
#[cfg(all(feature = "scripting", feature = "ui"))]
pub use bridge::UiScriptBridge;
#[cfg(feature = "ui")]
pub use interaction::{
    UiInteractionHost, input_device_kind_to_ui_family, map_key_to_text_command,
    shortcut_modifiers_from_input,
};
#[cfg(feature = "ui")]
pub use lifecycle::{
    TemplateSyncContext, UiMotionFxState, apply_stale_world_template_instances,
    bind_template_instance_slot, compute_instance_link_digest, instantiate_template_into_world,
    record_template_override_diff, resolve_world_template_instances,
};
#[cfg(feature = "ui")]
pub use nav_router::{
    step_navigation_and_action_router, sync_action_router_and_holds,
    sync_multiplayer_device_bindings,
};
#[cfg(feature = "ui")]
pub use pointer_controls::{
    apply_mouse_wheel_to_scrollviews, capture_listening_keybinds, emit_drag_script_events,
    emit_virtual_list_bind_script_events, handle_live_pointer_drag_controls,
    handle_pointer_drag_and_drop,
};
/// Directional navigation, `UiActionRouter` contexts, `HoldToConfirmTracker`, and multi-player bindings.
#[cfg(feature = "ui")]
pub mod nav_router;
#[cfg(feature = "ui")]
pub use runtime::UiRuntimeState;
#[cfg(all(feature = "scripting", feature = "ui"))]
pub use snapshot::populate_ui_read_cache;
#[cfg(all(feature = "ui", feature = "script-wasmi"))]
pub use wasm_widgets::{
    DEFAULT_WASM_POLL_INTERVAL_SEC, DEFAULT_WASM_WIDGET_PRIMITIVES, WASM_WIDGETS_MANIFEST_PATH,
    WasmPatchContext, WasmWidgetInstanceNodes, WasmWidgetManifestEntry, WasmWidgetManifestReport,
    WasmWidgetRegistryHost, WasmWidgetReloadReport, apply_template_patch_to_world,
    load_wasm_widgets_from_vfs,
};
#[cfg(feature = "ui")]
pub use widget_dispatch::{
    activate_widget_entity, adjust_widget_step, dispatch_ui_pointer_action,
    dispatch_ui_trigger_event, process_pass_ui_events, step_tooltip_hover_all,
};
#[cfg(feature = "ui")]
pub use widgets::{HudBadgeWidget, app_ui_widget_registry, register_app_widgets};
