// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! World construction, dynamic ECS reflection mutation, binary archive persistence,
//! mode control, gameplay input injection, and export RPC handlers for [`crate::McpHost`].

use crate::host::{
    McpExportRequestSpec, McpGameInputCommand, McpHost, McpMouseButton, McpSpawnEntitySpec,
    McpSpawnResult,
};
use crate::input::parse_winit_key_code;
use crate::protocol::{InspectResponse, parse_u64_json_value};
use serde_json::{Map, Value, json};

/// Upper bound on entities spawned inside a single `scene.batch_spawn` call to guard frame memory.
pub const MAX_BATCH_SPAWN: usize = 2048;

/// Spawns one entity from JSON `params` (`name`, `[x, y, z]` `position`, `components`, `select`).
pub fn handle_spawn_entity<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let spec = match parse_spawn_spec(params, true) {
        Ok(spec) => spec,
        Err(err) => return InspectResponse::err(err),
    };
    match host.spawn_entity(&spec) {
        Ok(created) => InspectResponse::ok(spawn_result_json(&created)),
        Err(err) => InspectResponse::err(err),
    }
}

/// Batch-spawns multiple entities inside one atomic undo record from `params.entities`.
pub fn handle_batch_spawn<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let Some(items) = params.get("entities").and_then(Value::as_array) else {
        return InspectResponse::err("Missing array param 'entities'");
    };
    if items.is_empty() {
        return InspectResponse::err("'entities' array cannot be empty");
    }
    if items.len() > MAX_BATCH_SPAWN {
        return InspectResponse::err(format!(
            "Batch spawn count {} exceeds limit {MAX_BATCH_SPAWN}",
            items.len()
        ));
    }

    let mut specs = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        match parse_spawn_spec(item, false) {
            Ok(spec) => specs.push(spec),
            Err(err) => return InspectResponse::err(format!("entities[{idx}]: {err}")),
        }
    }

    match host.batch_spawn_entities(&specs) {
        Ok(created) => {
            let entries: Vec<Value> = created.iter().map(spawn_result_json).collect();
            InspectResponse::ok(json!({
                "spawned_count": entries.len(),
                "entities": entries,
            }))
        }
        Err(err) => InspectResponse::err(err),
    }
}

/// Attaches or merges JSON component `fields` onto a target or currently selected entity.
pub fn handle_set_component<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let Some(component_type) = params
        .get("component")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return InspectResponse::err("Missing non-empty string param 'component'");
    };

    let id_bits = params.get("id_bits").and_then(parse_u64_json_value);
    let name = params.get("name").and_then(Value::as_str);
    let fields = params.get("fields").cloned().unwrap_or_else(|| json!({}));
    if !fields.is_object() && !fields.is_null() {
        return InspectResponse::err("'fields' param must be a JSON object");
    }
    let merge = params.get("merge").and_then(Value::as_bool).unwrap_or(true);

    match host.set_entity_component(id_bits, name, component_type, &fields, merge) {
        Ok((resolved_bits, applied_json)) => InspectResponse::ok(json!({
            "entity_id_bits": resolved_bits,
            "component": component_type,
            "value": applied_json,
        })),
        Err(err) => InspectResponse::err(err),
    }
}

/// Removes a registered component `params.component` from a target (or selected) entity.
pub fn handle_remove_component<H: McpHost + ?Sized>(
    host: &mut H,
    params: &Value,
) -> InspectResponse {
    let Some(component_type) = params
        .get("component")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return InspectResponse::err("Missing non-empty string param 'component'");
    };
    let id_bits = params.get("id_bits").and_then(parse_u64_json_value);
    let name = params.get("name").and_then(Value::as_str);

    match host.remove_entity_component(id_bits, name, component_type) {
        Ok((resolved_bits, removed)) => InspectResponse::ok(json!({
            "entity_id_bits": resolved_bits,
            "component": component_type,
            "removed": removed,
        })),
        Err(err) => InspectResponse::err(err),
    }
}

/// Despawns a target (or currently selected) entity from the live world cleanly.
pub fn handle_despawn_entity<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let id_bits = params.get("id_bits").and_then(parse_u64_json_value);
    let name = params.get("name").and_then(Value::as_str);
    match host.despawn_entity(id_bits, name) {
        Ok(despawned_bits) => InspectResponse::ok(json!({
            "despawned_entity_bits": despawned_bits,
        })),
        Err(err) => InspectResponse::err(err),
    }
}

/// Saves the live world as a partitioned binary `.aeworld` archive at `params.path` (or active scene path).
pub fn handle_save_world<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let path = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match host.save_world_to_path(path) {
        Ok(payload) => InspectResponse::ok(payload),
        Err(err) => InspectResponse::err(err),
    }
}

/// Loads an `.aeworld` archive at required `params.path` into the live session and physics world.
pub fn handle_load_world<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let Some(path) = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return InspectResponse::err("Missing non-empty string param 'path'");
    };
    match host.load_world_from_path(path) {
        Ok(payload) => InspectResponse::ok(payload),
        Err(err) => InspectResponse::err(err),
    }
}

/// Executes an atomic `.aesave` capture, disk write, and reload verification cycle on `slot_index`.
pub fn handle_test_save_slot<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let raw_slot = params
        .get("slot_index")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let Ok(slot_index) = u16::try_from(raw_slot) else {
        return InspectResponse::err(format!(
            "'slot_index' {raw_slot} exceeds u16 range (0..=65535)"
        ));
    };
    let label = params
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("MCP Verification Save");

    match host.test_save_slot_roundtrip(slot_index, label) {
        Ok(report) => InspectResponse::ok(json!({
            "slot_index": report.slot_index,
            "saved_path": report.saved_path,
            "entities_captured": report.entities_captured,
            "entities_after_reload": report.entities_after_reload,
            "verified": report.verified,
        })),
        Err(err) => InspectResponse::err(err),
    }
}

/// Transitions live engine mode between `"Edit"` and `"Play"`.
pub fn handle_set_mode<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let Some(raw_mode) = params.get("mode").and_then(Value::as_str) else {
        return InspectResponse::err("Missing string param 'mode' (expected 'Edit' or 'Play')");
    };
    let canonical = if raw_mode.eq_ignore_ascii_case("edit") {
        "Edit"
    } else if raw_mode.eq_ignore_ascii_case("play") {
        "Play"
    } else {
        return InspectResponse::err(format!(
            "Unsupported mode '{raw_mode}' (expected 'Edit' or 'Play')"
        ));
    };

    match host.set_engine_mode(canonical) {
        Ok(active) => InspectResponse::ok(json!({ "mode": active })),
        Err(err) => InspectResponse::err(err),
    }
}

/// Injects gameplay key state transitions and relative look/scroll deltas onto `InputManager`.
pub fn handle_game_input<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let keys_pressed = match parse_key_array(params.get("keys_pressed"), "keys_pressed") {
        Ok(keys) => keys,
        Err(err) => return InspectResponse::err(err),
    };
    let keys_released = match parse_key_array(params.get("keys_released"), "keys_released") {
        Ok(keys) => keys,
        Err(err) => return InspectResponse::err(err),
    };
    let mouse_buttons_pressed = match parse_mouse_button_array(
        params.get("mouse_buttons_pressed"),
        "mouse_buttons_pressed",
    ) {
        Ok(buttons) => buttons,
        Err(err) => return InspectResponse::err(err),
    };
    let mouse_buttons_released = match parse_mouse_button_array(
        params.get("mouse_buttons_released"),
        "mouse_buttons_released",
    ) {
        Ok(buttons) => buttons,
        Err(err) => return InspectResponse::err(err),
    };
    let mouse_delta = match parse_vec2_opt(params.get("mouse_delta"), "mouse_delta") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let scroll_delta = match parse_vec2_opt(params.get("scroll_delta"), "scroll_delta") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let clear = params
        .get("clear")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let cmd = McpGameInputCommand {
        keys_pressed,
        keys_released,
        mouse_buttons_pressed,
        mouse_buttons_released,
        mouse_delta,
        scroll_delta,
        clear,
    };
    match host.inject_game_input(&cmd) {
        Ok(payload) => InspectResponse::ok(payload),
        Err(err) => InspectResponse::err(err),
    }
}

/// Executes standalone `ae_export` packaging from JSON specification params.
pub fn handle_export_project<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let project_root = params
        .get("project_root")
        .and_then(Value::as_str)
        .unwrap_or(".")
        .to_string();
    let output_dir = params
        .get("output_dir")
        .and_then(Value::as_str)
        .unwrap_or("dist_export/mcp")
        .to_string();
    let target = params
        .get("target")
        .and_then(Value::as_str)
        .unwrap_or("linux")
        .to_ascii_lowercase();
    let compression = params
        .get("compression")
        .and_then(Value::as_str)
        .unwrap_or("lz4")
        .to_ascii_lowercase();
    let build_binary = params
        .get("build_binary")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let selected_worlds = params
        .get("selected_worlds")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let spec = McpExportRequestSpec {
        project_root,
        output_dir,
        target,
        compression,
        build_binary,
        selected_worlds,
    };
    match host.run_project_export(&spec) {
        Ok(payload) => InspectResponse::ok(payload),
        Err(err) => InspectResponse::err(err),
    }
}

fn parse_spawn_spec(val: &Value, default_select: bool) -> Result<McpSpawnEntitySpec, String> {
    if !val.is_object() {
        return Err("Spawn descriptor must be a JSON object".to_string());
    }
    let name = val
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let position = match val.get("position") {
        Some(pos_val) => parse_vec3_finite(pos_val)?,
        None => [0.0, 0.0, 0.0],
    };
    let components: Map<String, Value> = match val.get("components") {
        Some(comp_val) => comp_val
            .as_object()
            .cloned()
            .ok_or_else(|| "'components' must be a JSON object".to_string())?,
        None => Map::new(),
    };
    let select = val
        .get("select")
        .and_then(Value::as_bool)
        .unwrap_or(default_select);

    Ok(McpSpawnEntitySpec {
        name,
        position,
        components,
        select,
    })
}

pub(crate) fn parse_vec3_finite(val: &Value) -> Result<[f32; 3], String> {
    let arr = val
        .as_array()
        .ok_or_else(|| "'position' must be a [x, y, z] array".to_string())?;
    if arr.len() != 3 {
        return Err(format!("'position' expected 3 numbers, got {}", arr.len()));
    }
    let mut out = [0.0f32; 3];
    for (idx, item) in arr.iter().enumerate() {
        let num = item
            .as_f64()
            .ok_or_else(|| format!("'position[{idx}]' must be numeric"))?;
        let f = num as f32;
        if !f.is_finite() {
            return Err(format!("'position[{idx}]' must be finite"));
        }
        out[idx] = f;
    }
    Ok(out)
}

fn parse_vec2_opt(val: Option<&Value>, field: &str) -> Result<Option<[f32; 2]>, String> {
    let Some(raw) = val else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let arr = raw
        .as_array()
        .ok_or_else(|| format!("'{field}' must be a [dx, dy] array"))?;
    if arr.len() != 2 {
        return Err(format!("'{field}' expected 2 numbers, got {}", arr.len()));
    }
    let x = arr[0]
        .as_f64()
        .ok_or_else(|| format!("'{field}[0]' must be numeric"))? as f32;
    let y = arr[1]
        .as_f64()
        .ok_or_else(|| format!("'{field}[1]' must be numeric"))? as f32;
    if !x.is_finite() || !y.is_finite() {
        return Err(format!("'{field}' coordinates must be finite"));
    }
    Ok(Some([x, y]))
}

fn parse_key_array(
    val: Option<&Value>,
    field: &str,
) -> Result<Vec<winit::keyboard::KeyCode>, String> {
    let Some(raw) = val else {
        return Ok(Vec::new());
    };
    let arr = raw
        .as_array()
        .ok_or_else(|| format!("'{field}' must be an array of key names"))?;
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let key_str = entry
            .as_str()
            .ok_or_else(|| format!("'{field}' entries must be strings"))?;
        let key_code = parse_winit_key_code(key_str)
            .ok_or_else(|| format!("Unknown key '{key_str}' in '{field}'"))?;
        out.push(key_code);
    }
    Ok(out)
}

fn parse_mouse_button_array(
    val: Option<&Value>,
    field: &str,
) -> Result<Vec<McpMouseButton>, String> {
    let Some(raw) = val else {
        return Ok(Vec::new());
    };
    let arr = raw
        .as_array()
        .ok_or_else(|| format!("'{field}' must be an array of mouse button names"))?;
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let name = entry
            .as_str()
            .ok_or_else(|| format!("'{field}' entries must be strings"))?;
        let btn = match name.to_ascii_lowercase().as_str() {
            "left" | "mouseleft" => McpMouseButton::Left,
            "right" | "mouseright" => McpMouseButton::Right,
            "middle" | "mousemiddle" => McpMouseButton::Middle,
            _ => return Err(format!("Unknown mouse button '{name}' in '{field}'")),
        };
        out.push(btn);
    }
    Ok(out)
}

pub(crate) fn spawn_result_json(res: &McpSpawnResult) -> Value {
    json!({
        "id_bits": res.id_bits,
        "name": res.name,
        "attached_components": res.attached_components,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{
        McpCameraState, McpCameraUpdate, McpEntityInfo, McpFloatingWindow, McpGizmoSpec,
        McpGpuHandles, McpHealthSnapshot, McpLogEntry, McpSaveSlotReport,
    };
    use irisui::core::{Rect, UiEvent};
    use irisui::workbench::{UiInspectionSummary, UiTreeDump};
    use winit::keyboard::KeyCode as WinitKeyCode;

    struct StubWorldHost {
        spawned: Vec<McpSpawnEntitySpec>,
        mode: String,
    }

    impl Default for StubWorldHost {
        fn default() -> Self {
            Self {
                spawned: Vec::new(),
                mode: "Edit".to_string(),
            }
        }
    }

    impl McpHost for StubWorldHost {
        fn health_snapshot(&self) -> McpHealthSnapshot {
            McpHealthSnapshot {
                physical_size: (1280, 720),
                scale_factor: 1.0,
                mode: self.mode.clone(),
                selected_entity_bits: None,
                wants_keyboard_input: false,
                camera: McpCameraState::default(),
            }
        }
        fn ui_inspection_summary(&self) -> UiInspectionSummary {
            unreachable!()
        }
        fn inspect_ui_nodes(&self, _: Option<u64>, _: Option<&str>, _: bool) -> UiTreeDump {
            unreachable!()
        }
        fn resolve_tag_rect(&self, _: u64) -> Option<Rect> {
            None
        }
        fn resolve_widget_rect(&self, _: &str, _: usize) -> Option<Rect> {
            None
        }
        fn floating_windows(&self) -> Vec<McpFloatingWindow> {
            Vec::new()
        }
        fn logical_screen_size(&self) -> Option<[f32; 2]> {
            Some([1280.0, 720.0])
        }
        fn dispatch_ui_event(&mut self, _: &UiEvent) -> bool {
            false
        }
        fn inject_shortcut_key(&mut self, _: WinitKeyCode, _: bool) {}
        fn invalidate_ui(&mut self, _: bool) {}
        fn request_redraw(&self) {}
        fn gpu_handles(&self) -> McpGpuHandles<'_> {
            unreachable!()
        }
        fn render_ui_to_view(
            &mut self,
            _: &mut wgpu::CommandEncoder,
            _: &wgpu::TextureView,
            _: (u32, u32),
            _: f32,
        ) {
        }
        fn list_entities(&self) -> (Option<u64>, Vec<McpEntityInfo>) {
            (None, Vec::new())
        }
        fn select_entity(&mut self, _: Option<u64>, _: Option<&str>) -> Result<u64, String> {
            Ok(1)
        }
        fn inspect_entity(
            &self,
            _: Option<u64>,
            _: Option<&str>,
        ) -> Result<(u64, Map<String, Value>), String> {
            Ok((1, Map::new()))
        }
        fn recent_logs(
            &self,
            _: usize,
            _: Option<&str>,
        ) -> Result<(u64, Vec<McpLogEntry>), String> {
            Ok((0, Vec::new()))
        }
        fn spawn_entity(&mut self, spec: &McpSpawnEntitySpec) -> Result<McpSpawnResult, String> {
            let idx = (self.spawned.len() + 1) as u64;
            self.spawned.push(spec.clone());
            Ok(McpSpawnResult {
                id_bits: idx,
                name: spec.name.clone(),
                attached_components: spec.components.keys().cloned().collect(),
            })
        }
        fn batch_spawn_entities(
            &mut self,
            specs: &[McpSpawnEntitySpec],
        ) -> Result<Vec<McpSpawnResult>, String> {
            specs.iter().map(|s| self.spawn_entity(s)).collect()
        }
        fn set_entity_component(
            &mut self,
            id_bits: Option<u64>,
            _: Option<&str>,
            _: &str,
            fields: &Value,
            _: bool,
        ) -> Result<(u64, Value), String> {
            Ok((id_bits.unwrap_or(1), fields.clone()))
        }
        fn remove_entity_component(
            &mut self,
            id_bits: Option<u64>,
            _: Option<&str>,
            _: &str,
        ) -> Result<(u64, bool), String> {
            Ok((id_bits.unwrap_or(1), true))
        }
        fn despawn_entity(&mut self, id_bits: Option<u64>, _: Option<&str>) -> Result<u64, String> {
            Ok(id_bits.unwrap_or(1))
        }
        fn save_world_to_path(&mut self, path: Option<&str>) -> Result<Value, String> {
            Ok(json!({ "path": path.unwrap_or("Worlds/MainWorld/world.aeworld") }))
        }
        fn load_world_from_path(&mut self, path: &str) -> Result<Value, String> {
            Ok(json!({ "loaded": path }))
        }
        fn test_save_slot_roundtrip(
            &mut self,
            slot_index: u16,
            _: &str,
        ) -> Result<McpSaveSlotReport, String> {
            Ok(McpSaveSlotReport {
                slot_index,
                saved_path: format!("Saved/SaveGames/slot_{slot_index}.aesave"),
                entities_captured: 3,
                entities_after_reload: 3,
                verified: true,
            })
        }
        fn set_engine_mode(&mut self, mode: &str) -> Result<String, String> {
            self.mode = mode.to_string();
            Ok(self.mode.clone())
        }
        fn inject_game_input(&mut self, cmd: &McpGameInputCommand) -> Result<Value, String> {
            Ok(json!({
                "pressed_count": cmd.keys_pressed.len(),
                "released_count": cmd.keys_released.len(),
            }))
        }
        fn run_project_export(&mut self, spec: &McpExportRequestSpec) -> Result<Value, String> {
            Ok(json!({ "target": spec.target, "output_dir": spec.output_dir }))
        }
        fn camera_state(&self) -> McpCameraState {
            McpCameraState::default()
        }
        fn set_camera_state(&mut self, _: &McpCameraUpdate) -> Result<McpCameraState, String> {
            Ok(McpCameraState::default())
        }
        fn focus_camera(
            &mut self,
            _: Option<u64>,
            _: Option<&str>,
            _: Option<[f32; 3]>,
            _: f32,
        ) -> Result<McpCameraState, String> {
            Ok(McpCameraState::default())
        }
        fn reparent_entity(
            &mut self,
            _: Option<u64>,
            _: Option<&str>,
            _: Option<u64>,
            _: Option<&str>,
            _: bool,
        ) -> Result<Value, String> {
            Ok(json!({}))
        }
        fn configure_viewport(&mut self, _: &McpGizmoSpec) -> Result<Value, String> {
            Ok(json!({}))
        }
        fn list_project_assets(&self, _: Option<&str>, _: Option<&str>) -> Result<Value, String> {
            Ok(json!({ "assets": [] }))
        }
        fn spawn_asset_at(
            &mut self,
            _: &str,
            _: [f32; 3],
            _: Option<&str>,
        ) -> Result<McpSpawnResult, String> {
            Ok(McpSpawnResult {
                id_bits: 1,
                name: None,
                attached_components: Vec::new(),
            })
        }
    }

    #[test]
    fn test_world_ops_handlers_validate_inputs_and_route_host_calls() {
        let mut host = StubWorldHost::default();

        let spawned = handle_spawn_entity(
            &mut host,
            &json!({ "name": "Hero", "position": [1.0, 2.0, 3.0], "components": { "Velocity": { "x": 1.0 } } }),
        );
        assert!(spawned.ok);
        assert_eq!(host.spawned.len(), 1);

        let batch = handle_batch_spawn(
            &mut host,
            &json!({
                "entities": [
                    { "name": "BoxA", "position": [2.0, 0.0, 0.0] },
                    { "name": "BoxB", "position": [4.0, 0.0, 0.0] }
                ]
            }),
        );
        assert!(batch.ok);
        assert_eq!(batch.result.expect("result")["spawned_count"], 2);

        let mode_res = handle_set_mode(&mut host, &json!({ "mode": "play" }));
        assert!(mode_res.ok);
        assert_eq!(host.mode, "Play");

        let input_res = handle_game_input(
            &mut host,
            &json!({ "keys_pressed": ["w", "Shift", "1"], "mouse_delta": [5.0, -2.5] }),
        );
        assert!(input_res.ok);
        assert_eq!(input_res.result.expect("input")["pressed_count"], 3);

        let slot_res = handle_test_save_slot(&mut host, &json!({ "slot_index": 2 }));
        assert!(slot_res.ok);
        assert_eq!(slot_res.result.expect("slot")["verified"], true);
    }

    #[test]
    fn test_world_ops_reject_invalid_negative_and_boundary_payloads() {
        let mut host = StubWorldHost::default();

        assert!(!handle_spawn_entity(&mut host, &json!({ "position": [1.0, 2.0] })).ok);
        assert!(!handle_batch_spawn(&mut host, &json!({ "entities": [] })).ok);
        assert!(!handle_set_component(&mut host, &json!({ "component": "   " })).ok);
        assert!(
            !handle_set_component(&mut host, &json!({ "component": "Position", "fields": 42 })).ok
        );
        assert!(!handle_load_world(&mut host, &json!({ "path": "" })).ok);
        assert!(!handle_test_save_slot(&mut host, &json!({ "slot_index": 70000 })).ok);
        assert!(!handle_set_mode(&mut host, &json!({ "mode": "TurboMode" })).ok);
        assert!(!handle_game_input(&mut host, &json!({ "keys_pressed": ["NonExistentKey"] })).ok);
        assert!(
            !handle_game_input(
                &mut host,
                &json!({ "mouse_buttons_pressed": ["ThumbExtra"] })
            )
            .ok
        );
        assert!(!handle_game_input(&mut host, &json!({ "mouse_delta": [1.0] })).ok);
    }
}