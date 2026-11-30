// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live camera manipulation, hierarchy reparenting, viewport gizmo/overlay control,
//! and project asset discovery/spawning RPC handlers for [`crate::McpHost`].

use crate::host::{McpCameraState, McpCameraUpdate, McpGizmoSpec, McpHost};
use crate::protocol::{InspectResponse, parse_u64_json_value};
use crate::world_ops::{parse_vec3_finite, spawn_result_json};
use serde_json::{Value, json};

/// Converts [`McpCameraState`] into a standardized JSON object payload.
#[must_use]
pub fn camera_state_json(cam: &McpCameraState) -> Value {
    json!({
        "position": cam.position,
        "target": cam.target,
        "yaw_deg": cam.yaw_deg,
        "pitch_deg": cam.pitch_deg,
        "mode": cam.mode,
        "fov_y": cam.fov_y,
        "ortho_scale": cam.ortho_scale,
        "look_active": cam.look_active,
    })
}

/// Returns live viewport camera transform, projection mode, and Edit look state.
pub fn handle_camera_get<H: McpHost + ?Sized>(host: &H) -> InspectResponse {
    InspectResponse::ok(camera_state_json(&host.camera_state()))
}

/// Applies explicit position, target, yaw/pitch, delta look, or projection updates onto the camera.
pub fn handle_camera_set<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let position = match parse_vec3_opt(params.get("position"), "position") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let target = match parse_vec3_opt(params.get("target"), "target") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let yaw_deg = match parse_finite_f32_opt(params.get("yaw_deg"), "yaw_deg") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let pitch_deg = match parse_finite_f32_opt(params.get("pitch_deg"), "pitch_deg") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let delta_yaw_deg = match parse_finite_f32_opt(params.get("delta_yaw_deg"), "delta_yaw_deg") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let delta_pitch_deg =
        match parse_finite_f32_opt(params.get("delta_pitch_deg"), "delta_pitch_deg") {
            Ok(v) => v,
            Err(err) => return InspectResponse::err(err),
        };
    let fov_y = match parse_finite_f32_opt(params.get("fov_y"), "fov_y") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let ortho_scale = match parse_finite_f32_opt(params.get("ortho_scale"), "ortho_scale") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let mode = params
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let update = McpCameraUpdate {
        position,
        target,
        yaw_deg,
        pitch_deg,
        delta_yaw_deg,
        delta_pitch_deg,
        mode,
        fov_y,
        ortho_scale,
    };

    match host.set_camera_state(&update) {
        Ok(state) => InspectResponse::ok(camera_state_json(&state)),
        Err(err) => InspectResponse::err(err),
    }
}

/// Frames the viewport camera onto an entity (`id_bits`/`name`/selected) or world `point`.
pub fn handle_camera_focus<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let id_bits = params.get("id_bits").and_then(parse_u64_json_value);
    let name = params.get("name").and_then(Value::as_str);
    let point = match parse_vec3_opt(params.get("point"), "point") {
        Ok(v) => v,
        Err(err) => return InspectResponse::err(err),
    };
    let distance = match parse_finite_f32_opt(params.get("distance"), "distance") {
        Ok(Some(d)) if d > 0.05 => d,
        Ok(Some(d)) => {
            return InspectResponse::err(format!("'distance' must be > 0.05, got {d}"));
        }
        Ok(None) => 5.0,
        Err(err) => return InspectResponse::err(err),
    };

    match host.focus_camera(id_bits, name, point, distance) {
        Ok(state) => InspectResponse::ok(camera_state_json(&state)),
        Err(err) => InspectResponse::err(err),
    }
}

/// Attaches a child entity to a parent entity (or detaches when `clear_parent: true`).
pub fn handle_reparent_entity<H: McpHost + ?Sized>(
    host: &mut H,
    params: &Value,
) -> InspectResponse {
    let child_bits = params.get("child_id_bits").and_then(parse_u64_json_value);
    let child_name = params.get("child_name").and_then(Value::as_str);
    let parent_bits = params.get("parent_id_bits").and_then(parse_u64_json_value);
    let parent_name = params.get("parent_name").and_then(Value::as_str);
    let clear_parent = params
        .get("clear_parent")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if child_bits.is_none() && child_name.is_none() {
        return InspectResponse::err("Requires 'child_id_bits' or 'child_name'");
    }
    if !clear_parent && parent_bits.is_none() && parent_name.is_none() {
        return InspectResponse::err(
            "Requires 'parent_id_bits'/'parent_name' or 'clear_parent': true",
        );
    }

    match host.reparent_entity(
        child_bits,
        child_name,
        parent_bits,
        parent_name,
        clear_parent,
    ) {
        Ok(payload) => InspectResponse::ok(payload),
        Err(err) => InspectResponse::err(err),
    }
}

/// Configures active gizmo tool mode, transform space, grid, wireframe, and collider overlays.
pub fn handle_viewport_config<H: McpHost + ?Sized>(
    host: &mut H,
    params: &Value,
) -> InspectResponse {
    let spec = McpGizmoSpec {
        mode: params
            .get("mode")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        space: params
            .get("space")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        show_grid: params.get("show_grid").and_then(Value::as_bool),
        wireframe: params.get("wireframe").and_then(Value::as_bool),
        show_colliders: params.get("show_colliders").and_then(Value::as_bool),
    };

    match host.configure_viewport(&spec) {
        Ok(payload) => InspectResponse::ok(payload),
        Err(err) => InspectResponse::err(err),
    }
}

/// Lists indexed project assets filtered optionally by `kind` or `folder`.
pub fn handle_list_assets<H: McpHost + ?Sized>(host: &H, params: &Value) -> InspectResponse {
    let kind_filter = params
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let folder = params
        .get("folder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match host.list_project_assets(kind_filter, folder) {
        Ok(payload) => InspectResponse::ok(payload),
        Err(err) => InspectResponse::err(err),
    }
}

/// Spawns a disk asset (`.glb`, `.gltf`, `.png`, `.aeprefab`, etc.) into the scene at `position`.
pub fn handle_spawn_asset<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let Some(path) = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return InspectResponse::err("Missing non-empty string param 'path'");
    };
    let position = match params.get("position") {
        Some(v) if !v.is_null() => match parse_vec3_finite(v) {
            Ok(pos) => pos,
            Err(err) => return InspectResponse::err(err),
        },
        _ => [0.0, 0.0, 0.0],
    };
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match host.spawn_asset_at(path, position, name) {
        Ok(res) => InspectResponse::ok(spawn_result_json(&res)),
        Err(err) => InspectResponse::err(err),
    }
}

fn parse_vec3_opt(val: Option<&Value>, field: &str) -> Result<Option<[f32; 3]>, String> {
    let Some(raw) = val else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    parse_vec3_finite(raw)
        .map(Some)
        .map_err(|e| format!("{field}: {e}"))
}

fn parse_finite_f32_opt(val: Option<&Value>, field: &str) -> Result<Option<f32>, String> {
    let Some(raw) = val else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let num = raw
        .as_f64()
        .ok_or_else(|| format!("'{field}' must be numeric"))?;
    let f = num as f32;
    if !f.is_finite() {
        return Err(format!("'{field}' must be finite"));
    }
    Ok(Some(f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::*;
    use irisui::core::{Rect, UiEvent};
    use irisui::workbench::{UiInspectionSummary, UiTreeDump};
    use serde_json::Map;
    use winit::keyboard::KeyCode as WinitKeyCode;

    struct ViewportStub {
        cam: McpCameraState,
    }

    impl Default for ViewportStub {
        fn default() -> Self {
            Self {
                cam: McpCameraState {
                    position: [0.0, 5.0, -10.0],
                    target: [0.0, 0.0, 0.0],
                    yaw_deg: 90.0,
                    pitch_deg: -26.5,
                    mode: "Perspective".to_string(),
                    fov_y: 45.0,
                    ortho_scale: 15.0,
                    look_active: false,
                },
            }
        }
    }

    impl McpHost for ViewportStub {
        fn health_snapshot(&self) -> McpHealthSnapshot {
            unreachable!()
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
            None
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
            Ok(0)
        }
        fn inspect_entity(
            &self,
            _: Option<u64>,
            _: Option<&str>,
        ) -> Result<(u64, Map<String, Value>), String> {
            Ok((0, Map::new()))
        }
        fn recent_logs(
            &self,
            _: usize,
            _: Option<&str>,
        ) -> Result<(u64, Vec<McpLogEntry>), String> {
            Ok((0, Vec::new()))
        }
        fn spawn_entity(&mut self, _: &McpSpawnEntitySpec) -> Result<McpSpawnResult, String> {
            unreachable!()
        }
        fn batch_spawn_entities(
            &mut self,
            _: &[McpSpawnEntitySpec],
        ) -> Result<Vec<McpSpawnResult>, String> {
            unreachable!()
        }
        fn set_entity_component(
            &mut self,
            _: Option<u64>,
            _: Option<&str>,
            _: &str,
            _: &Value,
            _: bool,
        ) -> Result<(u64, Value), String> {
            unreachable!()
        }
        fn remove_entity_component(
            &mut self,
            _: Option<u64>,
            _: Option<&str>,
            _: &str,
        ) -> Result<(u64, bool), String> {
            unreachable!()
        }
        fn despawn_entity(&mut self, _: Option<u64>, _: Option<&str>) -> Result<u64, String> {
            unreachable!()
        }
        fn save_world_to_path(&mut self, _: Option<&str>) -> Result<Value, String> {
            unreachable!()
        }
        fn load_world_from_path(&mut self, _: &str) -> Result<Value, String> {
            unreachable!()
        }
        fn test_save_slot_roundtrip(
            &mut self,
            _: u16,
            _: &str,
        ) -> Result<McpSaveSlotReport, String> {
            unreachable!()
        }
        fn set_engine_mode(&mut self, _: &str) -> Result<String, String> {
            unreachable!()
        }
        fn inject_game_input(&mut self, _: &McpGameInputCommand) -> Result<Value, String> {
            unreachable!()
        }
        fn run_project_export(&mut self, _: &McpExportRequestSpec) -> Result<Value, String> {
            unreachable!()
        }
        fn camera_state(&self) -> McpCameraState {
            self.cam.clone()
        }
        fn set_camera_state(&mut self, spec: &McpCameraUpdate) -> Result<McpCameraState, String> {
            if let Some(p) = spec.position {
                self.cam.position = p;
            }
            if let Some(y) = spec.yaw_deg {
                self.cam.yaw_deg = y;
            }
            Ok(self.cam.clone())
        }
        fn focus_camera(
            &mut self,
            _: Option<u64>,
            _: Option<&str>,
            point: Option<[f32; 3]>,
            _: f32,
        ) -> Result<McpCameraState, String> {
            self.cam.target = point.unwrap_or([0.0, 0.0, 0.0]);
            Ok(self.cam.clone())
        }
        fn reparent_entity(
            &mut self,
            _: Option<u64>,
            child_name: Option<&str>,
            _: Option<u64>,
            parent_name: Option<&str>,
            clear_parent: bool,
        ) -> Result<Value, String> {
            Ok(json!({
                "child": child_name,
                "parent": parent_name,
                "cleared": clear_parent,
            }))
        }
        fn configure_viewport(&mut self, spec: &McpGizmoSpec) -> Result<Value, String> {
            Ok(json!({ "mode": spec.mode, "space": spec.space }))
        }
        fn list_project_assets(
            &self,
            kind_filter: Option<&str>,
            _: Option<&str>,
        ) -> Result<Value, String> {
            Ok(json!({ "kind": kind_filter, "assets": [] }))
        }
        fn spawn_asset_at(
            &mut self,
            path: &str,
            _: [f32; 3],
            name: Option<&str>,
        ) -> Result<McpSpawnResult, String> {
            Ok(McpSpawnResult {
                id_bits: 77,
                name: name.map(str::to_string).or_else(|| Some(path.to_string())),
                attached_components: vec!["Position".to_string(), "ModelId".to_string()],
            })
        }
    }

    #[test]
    fn test_viewport_ops_handlers_and_validation_guards() {
        let mut host = ViewportStub::default();

        let get = handle_camera_get(&host);
        assert!(get.ok);
        assert_eq!(get.result.expect("cam")["yaw_deg"], 90.0);

        let set = handle_camera_set(
            &mut host,
            &json!({ "position": [1.0, 3.0, -4.0], "yaw_deg": -90.0 }),
        );
        assert!(set.ok);
        assert_eq!(
            set.result.expect("set")["position"],
            json!([1.0, 3.0, -4.0])
        );

        assert!(!handle_camera_set(&mut host, &json!({ "position": [1.0, 2.0] })).ok);
        assert!(!handle_camera_set(&mut host, &json!({ "yaw_deg": "north" })).ok);
        assert!(!handle_camera_focus(&mut host, &json!({ "distance": -2.0 })).ok);
        assert!(!handle_reparent_entity(&mut host, &json!({})).ok);
        assert!(!handle_reparent_entity(&mut host, &json!({ "child_name": "BoxA" })).ok);
        assert!(!handle_spawn_asset(&mut host, &json!({ "path": "   " })).ok);

        let reparent = handle_reparent_entity(
            &mut host,
            &json!({ "child_name": "Turret", "parent_name": "Hull" }),
        );
        assert!(reparent.ok);

        let spawned = handle_spawn_asset(
            &mut host,
            &json!({ "path": "assets/models/ship.glb", "position": [2.0, 0.0, 1.0] }),
        );
        assert!(spawned.ok);
        assert_eq!(spawned.result.expect("asset")["id_bits"], 77);
    }
}