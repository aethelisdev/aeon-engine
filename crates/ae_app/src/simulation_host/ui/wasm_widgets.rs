// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Named registry host managing sandboxed [`WasmWidgetHost`] instances with atomic hot-reload
//! and schema-versioned state preservation inside [`UiRuntimeState`](super::UiRuntimeState).

use ae_scripting_wasm::{WasmSandboxLimits, WasmWidgetError, WasmWidgetHost};
use ae_ui::core::template_patch::UiTemplatePatch;
use std::collections::BTreeMap;

/// Default primitive allow-list granted to sandboxed WASM UI widgets.
pub const DEFAULT_WASM_WIDGET_PRIMITIVES: &[&str] = &["UiPanel", "UiText", "UiButton", "UiImage"];

/// Lifecycle host owning named [`WasmWidgetHost`] instances for live Play/runtime hot-reload.
#[derive(Default)]
pub struct WasmWidgetRegistryHost {
    widgets: BTreeMap<String, WasmWidgetHost>,
}

impl WasmWidgetRegistryHost {
    /// Creates an empty WASM widget registry host.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            widgets: BTreeMap::new(),
        }
    }

    /// Returns the number of currently loaded sandboxed WASM widgets.
    #[must_use]
    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    /// Returns `true` when zero WASM widgets are loaded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }

    /// Compiles and registers a sandboxed WASM widget under `widget_id`.
    pub fn load_widget(
        &mut self,
        widget_id: impl Into<String>,
        wasm_bytes: &[u8],
        limits: WasmSandboxLimits,
    ) -> Result<UiTemplatePatch, WasmWidgetError> {
        let mut host =
            WasmWidgetHost::load(wasm_bytes, DEFAULT_WASM_WIDGET_PRIMITIVES.to_vec(), limits)?;
        let initial_patch = host.render_patch()?;
        self.widgets.insert(widget_id.into(), host);
        Ok(initial_patch)
    }

    /// Atomically reloads `widget_id` while preserving its schema-versioned state envelope.
    ///
    /// Keeps the existing live widget instance unmodified on compilation, export, restore, or
    /// schema-mismatch errors.
    pub fn reload_widget(
        &mut self,
        widget_id: &str,
        new_wasm_bytes: &[u8],
    ) -> Result<UiTemplatePatch, WasmWidgetError> {
        let Some(host) = self.widgets.get_mut(widget_id) else {
            return Err(WasmWidgetError::MissingExport("widget_id_not_loaded"));
        };
        host.reload_module(new_wasm_bytes)
    }

    /// Forwards an interaction event to `widget_id` and returns its validated patch update.
    pub fn dispatch_event(
        &mut self,
        widget_id: &str,
        event_code: u32,
        payload: &str,
    ) -> Result<UiTemplatePatch, WasmWidgetError> {
        let Some(host) = self.widgets.get_mut(widget_id) else {
            return Err(WasmWidgetError::MissingExport("widget_id_not_loaded"));
        };
        host.on_event(event_code, payload)
    }

    /// Queries the active module revision of `widget_id`, if loaded.
    #[must_use]
    pub fn module_revision(&self, widget_id: &str) -> Option<u32> {
        self.widgets
            .get(widget_id)
            .map(WasmWidgetHost::module_revision)
    }

    /// Unloads and drops `widget_id`, returning `true` when an entry was removed.
    pub fn unload_widget(&mut self, widget_id: &str) -> bool {
        self.widgets.remove(widget_id).is_some()
    }

    /// Clears all loaded WASM widgets (e.g. during Play -> Edit teardown).
    pub fn clear(&mut self) {
        self.widgets.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_counter_widget_wat(prefix: &str) -> String {
        let patch = format!(
            r#"{{"schema_version":1,"root_key":"root","ops":[{{"SpawnPrimitive":{{"parent_key":"root","child_key":"lbl","widget_type":"UiText"}}}},{{"SetText":{{"target_key":"lbl","text":"{prefix}"}}}}]}}"#
        );
        let state = r#"{"schema_version":1,"widget_type":"Badge","payload_json":"0"}"#;
        let patch_escaped = patch.replace('\\', "\\\\").replace('"', "\\\"");
        let state_escaped = state.replace('\\', "\\\\").replace('"', "\\\"");
        let patch_len = patch.len();
        let state_len = state.len();
        format!(
            r#"(module
                (memory (export "memory") 1)
                (global $count (mut i32) (i32.const 0))
                (data (i32.const 32768) "{patch_escaped}")
                (data (i32.const 40960) "{state_escaped}")
                (func (export "ae_ui_widget_render_patch") (param $out i32) (param $cap i32) (result i32)
                    (memory.copy (local.get $out) (i32.const 32768) (i32.const {patch_len}))
                    (i32.const {patch_len})
                )
                (func (export "ae_ui_widget_on_event") (param i32 i32 i32 i32 i32) (result i32)
                    (global.set $count (i32.add (global.get $count) (i32.const 1)))
                    (memory.copy (local.get 3) (i32.const 32768) (i32.const {patch_len}))
                    (i32.const {patch_len})
                )
                (func (export "ae_ui_widget_save_state") (param $out i32) (param $cap i32) (result i32)
                    (memory.copy (local.get $out) (i32.const 40960) (i32.const {state_len}))
                    (i32.const {state_len})
                )
                (func (export "ae_ui_widget_restore_state") (param i32 i32) (result i32)
                    (i32.const 0)
                )
            )"#
        )
    }

    #[test]
    fn test_wasm_widget_registry_load_reload_and_reject_invalid_module() {
        let mut reg = WasmWidgetRegistryHost::new();
        let v1 = wat::parse_str(minimal_counter_widget_wat("v1")).expect("wat v1");
        let v2 = wat::parse_str(minimal_counter_widget_wat("v2")).expect("wat v2");

        let p1 = reg
            .load_widget("badge", &v1, WasmSandboxLimits::default())
            .expect("load v1");
        assert_eq!(p1.root_key, "root");
        assert_eq!(reg.module_revision("badge"), Some(1));
        assert!(reg.dispatch_event("badge", 1, "").is_ok());

        // Atomic hot-reload bumps revision cleanly.
        let p2 = reg.reload_widget("badge", &v2).expect("reload v2");
        assert_eq!(p2.ops.len(), 2);
        assert_eq!(reg.module_revision("badge"), Some(2));

        // Negative case: invalid WASM bytes fail without removing or corrupting live widget.
        assert!(reg.reload_widget("badge", b"not wasm").is_err());
        assert_eq!(reg.module_revision("badge"), Some(2));
        assert!(reg.unload_widget("badge"));
        assert!(reg.is_empty());
    }
}
