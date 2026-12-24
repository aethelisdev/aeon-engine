// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Registry host owning sandboxed [`WasmWidgetHost`] instances, per-widget ECS node bindings,
//! throttled file-mtime hot-reload polling, and event-to-patch dispatch.

use super::patch_apply::{
    WasmPatchContext, WasmWidgetInstanceNodes, apply_template_patch_to_world,
};
use ae_ecs::Entity;
use ae_scripting_wasm::{WasmSandboxLimits, WasmWidgetError, WasmWidgetHost};
use ae_ui::core::template_patch::UiTemplatePatch;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Default primitive allow-list granted to sandboxed WASM UI widgets.
pub const DEFAULT_WASM_WIDGET_PRIMITIVES: &[&str] = &["UiPanel", "UiText", "UiButton", "UiImage"];

/// Default interval in seconds between disk mtime checks for watched WASM widgets.
pub const DEFAULT_WASM_POLL_INTERVAL_SEC: f32 = 0.25;

/// Outcome emitted for each watched WASM widget checked during a hot-reload poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmWidgetReloadReport {
    /// Logical widget identifier inside [`WasmWidgetRegistryHost`].
    pub widget_id: String,
    /// Active module revision after the reload attempt (unchanged on failure).
    pub revision: Option<u32>,
    /// Number of ECS patch operations applied on success.
    pub applied_ops: usize,
    /// Diagnostic error string when reading, compiling, restoring, or applying failed.
    pub error: Option<String>,
}

struct WatchedWasmSource {
    path: PathBuf,
    last_modified: Option<SystemTime>,
}

/// Lifecycle host owning named [`WasmWidgetHost`] instances for live Play/runtime execution.
pub struct WasmWidgetRegistryHost {
    widgets: BTreeMap<String, WasmWidgetHost>,
    instance_nodes: BTreeMap<String, WasmWidgetInstanceNodes>,
    watched_sources: BTreeMap<String, WatchedWasmSource>,
    poll_accum_sec: f32,
    poll_interval_sec: f32,
}

impl Default for WasmWidgetRegistryHost {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmWidgetRegistryHost {
    /// Creates an empty WASM widget registry host.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            widgets: BTreeMap::new(),
            instance_nodes: BTreeMap::new(),
            watched_sources: BTreeMap::new(),
            poll_accum_sec: 0.0,
            poll_interval_sec: DEFAULT_WASM_POLL_INTERVAL_SEC,
        }
    }

    /// Configures the minimum interval in seconds between file-mtime hot-reload checks.
    pub fn set_poll_interval(&mut self, interval_sec: f32) {
        if interval_sec.is_finite() && interval_sec >= 0.0 {
            self.poll_interval_sec = interval_sec;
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

    /// Associates a live ECS root entity and root key with `widget_id` for patch application.
    pub fn bind_root_entity(
        &mut self,
        widget_id: &str,
        root_key: impl Into<String>,
        root_entity: Entity,
    ) {
        self.instance_nodes.insert(
            widget_id.to_owned(),
            WasmWidgetInstanceNodes::with_root(root_key, root_entity),
        );
    }

    /// Registers a disk `.wasm` file path to poll for modification-time hot reloads.
    pub fn watch_file(&mut self, widget_id: impl Into<String>, path: impl Into<PathBuf>) {
        let path_buf = path.into();
        let last_modified = read_file_mtime(&path_buf);
        self.watched_sources.insert(
            widget_id.into(),
            WatchedWasmSource {
                path: path_buf,
                last_modified,
            },
        );
    }

    /// Returns the tracked node map for `widget_id`, if bound.
    #[must_use]
    pub fn instance_nodes(&self, widget_id: &str) -> Option<&WasmWidgetInstanceNodes> {
        self.instance_nodes.get(widget_id)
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

    /// Loads `wasm_bytes`, binds `root_entity`, and applies the initial [`UiTemplatePatch`] onto `ctx`.
    pub fn load_widget_and_apply(
        &mut self,
        ctx: &mut WasmPatchContext<'_>,
        widget_id: impl Into<String>,
        wasm_bytes: &[u8],
        root_entity: Entity,
        limits: WasmSandboxLimits,
    ) -> Result<usize, String> {
        let id = widget_id.into();
        let patch = self
            .load_widget(id.clone(), wasm_bytes, limits)
            .map_err(|e| e.to_string())?;
        let mut nodes = WasmWidgetInstanceNodes::with_root(patch.root_key.clone(), root_entity);
        let applied = apply_template_patch_to_world(ctx, &mut nodes, &patch)?;
        self.instance_nodes.insert(id, nodes);
        Ok(applied)
    }

    /// Reads a `.wasm` file, loads it, watches its mtime, and applies its initial patch onto `ctx`.
    pub fn load_widget_from_file(
        &mut self,
        ctx: &mut WasmPatchContext<'_>,
        widget_id: impl Into<String>,
        path: &Path,
        root_entity: Entity,
        limits: WasmSandboxLimits,
    ) -> Result<usize, String> {
        let id = widget_id.into();
        let bytes = std::fs::read(path)
            .map_err(|err| format!("Failed to read WASM widget '{}': {err}", path.display()))?;
        let applied = self.load_widget_and_apply(ctx, id.clone(), &bytes, root_entity, limits)?;
        self.watch_file(id, path.to_path_buf());
        Ok(applied)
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

    /// Atomically reloads `widget_id` and applies the returned patch onto its bound ECS nodes.
    pub fn reload_widget_and_apply(
        &mut self,
        ctx: &mut WasmPatchContext<'_>,
        widget_id: &str,
        new_wasm_bytes: &[u8],
    ) -> Result<usize, String> {
        let patch = self
            .reload_widget(widget_id, new_wasm_bytes)
            .map_err(|e| e.to_string())?;
        self.apply_patch_for_widget(ctx, widget_id, &patch)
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

    /// Forwards an interaction event to `widget_id` and applies the returned patch onto `ctx`.
    pub fn dispatch_event_and_apply(
        &mut self,
        ctx: &mut WasmPatchContext<'_>,
        widget_id: &str,
        event_code: u32,
        payload: &str,
    ) -> Result<usize, String> {
        let patch = self
            .dispatch_event(widget_id, event_code, payload)
            .map_err(|e| e.to_string())?;
        self.apply_patch_for_widget(ctx, widget_id, &patch)
    }

    /// Finds the widget owning `entity`, dispatches `event_code`/`payload`, and applies the patch.
    ///
    /// Returns `None` when `entity` does not belong to any registered WASM widget.
    pub fn dispatch_event_for_entity(
        &mut self,
        ctx: &mut WasmPatchContext<'_>,
        entity: Entity,
        event_code: u32,
        payload: &str,
    ) -> Option<Result<usize, String>> {
        let widget_id = self
            .instance_nodes
            .iter()
            .find(|(_, nodes)| nodes.owns_entity(entity))
            .map(|(id, _)| id.clone())?;
        Some(self.dispatch_event_and_apply(ctx, &widget_id, event_code, payload))
    }

    /// Polls watched `.wasm` files when `dt_sec` advances past [`Self::poll_interval_sec`] and
    /// atomically reloads modified modules, preserving live instances on error.
    pub fn poll_hot_reloads(
        &mut self,
        ctx: &mut WasmPatchContext<'_>,
        dt_sec: f32,
    ) -> Vec<WasmWidgetReloadReport> {
        if self.watched_sources.is_empty() {
            return Vec::new();
        }
        if dt_sec.is_finite() && dt_sec > 0.0 {
            self.poll_accum_sec += dt_sec;
        }
        if self.poll_accum_sec < self.poll_interval_sec {
            return Vec::new();
        }
        self.poll_accum_sec = 0.0;

        let changed: Vec<(String, PathBuf, Option<SystemTime>)> = self
            .watched_sources
            .iter()
            .filter_map(|(id, src)| {
                let mtime = read_file_mtime(&src.path);
                if mtime.is_some() && mtime != src.last_modified {
                    Some((id.clone(), src.path.clone(), mtime))
                } else {
                    None
                }
            })
            .collect();

        let mut reports = Vec::with_capacity(changed.len());
        for (widget_id, path, mtime) in changed {
            if let Some(src) = self.watched_sources.get_mut(&widget_id) {
                src.last_modified = mtime;
            }
            let report = match std::fs::read(&path) {
                Ok(bytes) => match self.reload_widget_and_apply(ctx, &widget_id, &bytes) {
                    Ok(applied_ops) => WasmWidgetReloadReport {
                        revision: self.module_revision(&widget_id),
                        widget_id,
                        applied_ops,
                        error: None,
                    },
                    Err(err) => WasmWidgetReloadReport {
                        revision: self.module_revision(&widget_id),
                        widget_id,
                        applied_ops: 0,
                        error: Some(err),
                    },
                },
                Err(err) => WasmWidgetReloadReport {
                    revision: self.module_revision(&widget_id),
                    widget_id,
                    applied_ops: 0,
                    error: Some(err.to_string()),
                },
            };
            reports.push(report);
        }
        reports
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
        self.instance_nodes.remove(widget_id);
        self.watched_sources.remove(widget_id);
        self.widgets.remove(widget_id).is_some()
    }

    /// Clears all loaded WASM widgets, node maps, and watched file sources.
    pub fn clear(&mut self) {
        self.widgets.clear();
        self.instance_nodes.clear();
        self.watched_sources.clear();
        self.poll_accum_sec = 0.0;
    }

    fn apply_patch_for_widget(
        &mut self,
        ctx: &mut WasmPatchContext<'_>,
        widget_id: &str,
        patch: &UiTemplatePatch,
    ) -> Result<usize, String> {
        let Some(nodes) = self.instance_nodes.get_mut(widget_id) else {
            return Ok(0);
        };
        apply_template_patch_to_world(ctx, nodes, patch)
    }
}

fn read_file_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::World;
    use ae_plugin_api::{UiElement, UiText};
    use ae_ui::core::reflection::UiWidgetRegistry;
    use ae_ui::prelude::register_atomic_widgets;

    fn minimal_counter_widget_wat(prefix: &str, event_prefix: &str) -> String {
        let patch = format!(
            r#"{{"schema_version":1,"root_key":"root","ops":[{{"SpawnPrimitive":{{"parent_key":"root","child_key":"lbl","widget_type":"UiText"}}}},{{"SetText":{{"target_key":"lbl","text":"{prefix}"}}}}]}}"#
        );
        let ev_patch = format!(
            r#"{{"schema_version":1,"root_key":"root","ops":[{{"SetText":{{"target_key":"lbl","text":"{event_prefix}"}}}}]}}"#
        );
        let state = r#"{"schema_version":1,"widget_type":"Badge","payload_json":"0"}"#;
        let patch_escaped = patch.replace('\\', "\\\\").replace('"', "\\\"");
        let ev_escaped = ev_patch.replace('\\', "\\\\").replace('"', "\\\"");
        let state_escaped = state.replace('\\', "\\\\").replace('"', "\\\"");
        let patch_len = patch.len();
        let ev_len = ev_patch.len();
        let state_len = state.len();
        format!(
            r#"(module
                (memory (export "memory") 1)
                (global $count (mut i32) (i32.const 0))
                (data (i32.const 32768) "{patch_escaped}")
                (data (i32.const 36864) "{ev_escaped}")
                (data (i32.const 40960) "{state_escaped}")
                (func (export "ae_ui_widget_render_patch") (param $out i32) (param $cap i32) (result i32)
                    (memory.copy (local.get $out) (i32.const 32768) (i32.const {patch_len}))
                    (i32.const {patch_len})
                )
                (func (export "ae_ui_widget_on_event") (param i32 i32 i32 i32 i32) (result i32)
                    (global.set $count (i32.add (global.get $count) (i32.const 1)))
                    (memory.copy (local.get 3) (i32.const 36864) (i32.const {ev_len}))
                    (i32.const {ev_len})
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
        let v1 = wat::parse_str(minimal_counter_widget_wat("v1", "ev1")).expect("wat v1");
        let v2 = wat::parse_str(minimal_counter_widget_wat("v2", "ev2")).expect("wat v2");

        let p1 = reg
            .load_widget("badge", &v1, WasmSandboxLimits::default())
            .expect("load v1");
        assert_eq!(p1.root_key, "root");
        assert_eq!(reg.module_revision("badge"), Some(1));
        assert!(reg.dispatch_event("badge", 1, "").is_ok());

        let p2 = reg.reload_widget("badge", &v2).expect("reload v2");
        assert_eq!(p2.ops.len(), 2);
        assert_eq!(reg.module_revision("badge"), Some(2));

        // Negative case: invalid WASM bytes fail without removing or corrupting live widget.
        assert!(reg.reload_widget("badge", b"not wasm").is_err());
        assert_eq!(reg.module_revision("badge"), Some(2));
        assert!(reg.unload_widget("badge"));
        assert!(reg.is_empty());
    }

    #[test]
    fn test_wasm_widget_patch_apply_event_routing_and_file_hot_reload() {
        let dir = std::env::temp_dir().join("aeon_wasm_widget_hot_reload_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let wasm_path = dir.join("badge.wasm");

        let v1 = wat::parse_str(minimal_counter_widget_wat("hello", "clicked")).expect("wat v1");
        let v2 = wat::parse_str(minimal_counter_widget_wat("reloaded", "after")).expect("wat v2");
        std::fs::write(&wasm_path, &v1).expect("write v1");

        let mut world = World::new();
        let root = world.spawn((UiElement::default(),));
        let mut widget_reg = UiWidgetRegistry::new();
        register_atomic_widgets(&mut widget_reg);
        let mut dirty = ae_ui::core::dirty::UiDirtyTracker::new();

        let mut host = WasmWidgetRegistryHost::new();
        host.set_poll_interval(0.0);
        let mut ctx = WasmPatchContext {
            world: &mut world,
            widget_registry: &widget_reg,
            dirty_tracker: Some(&mut dirty),
        };
        let spawned_ops = host
            .load_widget_from_file(
                &mut ctx,
                "badge",
                &wasm_path,
                root,
                WasmSandboxLimits::default(),
            )
            .expect("load from file");
        assert_eq!(spawned_ops, 2);

        let lbl = *host
            .instance_nodes("badge")
            .expect("nodes")
            .nodes
            .get("lbl")
            .expect("lbl");
        let initial_text = ctx.world.get_cloned::<UiText>(lbl).expect("UiText").text;
        assert_eq!(initial_text, "hello");

        // Entity-routed interaction event applies patch directly to ECS.
        let ev_res = host
            .dispatch_event_for_entity(&mut ctx, lbl, 1, "")
            .expect("owned entity")
            .expect("event ok");
        assert_eq!(ev_res, 1);
        assert_eq!(
            ctx.world.get_cloned::<UiText>(lbl).expect("UiText").text,
            "clicked"
        );

        // Overwrite with invalid bytes: reload reports error while preserving live revision & text.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&wasm_path, b"broken_wasm").expect("write broken");
        let bad_reports = host.poll_hot_reloads(&mut ctx, 0.1);
        assert_eq!(bad_reports.len(), 1);
        assert!(bad_reports[0].error.is_some());
        assert_eq!(host.module_revision("badge"), Some(1));
        assert_eq!(
            ctx.world.get_cloned::<UiText>(lbl).expect("UiText").text,
            "clicked"
        );

        // Overwrite with valid v2 bytes: atomic reload bumps revision and updates ECS text.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&wasm_path, &v2).expect("write v2");
        let ok_reports = host.poll_hot_reloads(&mut ctx, 0.1);
        assert_eq!(ok_reports.len(), 1);
        assert!(ok_reports[0].error.is_none());
        assert_eq!(host.module_revision("badge"), Some(2));
        assert_eq!(
            ctx.world.get_cloned::<UiText>(lbl).expect("UiText").text,
            "reloaded"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
