// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Read-only inspection and scene/log query handlers operating against [`crate::McpHost`].

use crate::host::McpHost;
use crate::overlay::InspectVisualOverlay;
use crate::protocol::{InspectResponse, parse_u64_json_value};
use crate::screenshot::{ScreenshotFormat, ScreenshotOptions, capture_ui_screenshot_with_options};
use crate::stdio_rpc::encode_base64;
use crate::viewport_ops::camera_state_json;
use irisui::core::Rect;
use irisui::workbench::{UiDumpFilter, UiNodeDump};
use serde_json::{Map, Value, json};
use std::path::Path;

const DEFAULT_UI_DUMP_MAX_NODES: usize = 120;

fn parse_optional_usize(
    params: &Value,
    field: &str,
    min_value: usize,
) -> Result<Option<usize>, String> {
    match params.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_u64().and_then(|n| usize::try_from(n).ok()) {
            Some(n) if n >= min_value => Ok(Some(n)),
            _ => Err(format!("Field '{field}' must be an integer >= {min_value}")),
        },
    }
}

fn compact_node_json(node: UiNodeDump) -> Value {
    let mut obj = Map::new();
    obj.insert("id".to_string(), Value::String(node.id));
    obj.insert("depth".to_string(), json!(node.depth));
    if let Some(name) = node.name {
        obj.insert("name".to_string(), Value::String(name));
    }
    if let Some(parent_name) = node.parent_name {
        obj.insert("parent_name".to_string(), Value::String(parent_name));
    }
    if node.tag != 0 {
        obj.insert("tag".to_string(), json!(node.tag));
        obj.insert(
            "tag_hex".to_string(),
            Value::String(format!("0x{:016x}", node.tag)),
        );
    }
    obj.insert("role".to_string(), Value::String(node.role));
    obj.insert("layer".to_string(), Value::String(node.layer));
    obj.insert("computed_rect".to_string(), rect_json(node.computed_rect));
    obj.insert("position".to_string(), Value::String(node.position));
    if let Some(left) = node.inset_left {
        obj.insert("inset_left".to_string(), json!(left));
    }
    if let Some(top) = node.inset_top {
        obj.insert("inset_top".to_string(), json!(top));
    }
    obj.insert("interactive".to_string(), Value::Bool(node.interactive));
    if let Some(text) = node.text {
        obj.insert("text".to_string(), Value::String(text));
    }
    Value::Object(obj)
}

fn rect_json(r: Rect) -> Value {
    json!({
        "x": r.x,
        "y": r.y,
        "width": r.width,
        "height": r.height,
        "right": r.right(),
        "bottom": r.bottom(),
    })
}

/// Builds the live health telemetry JSON response.
pub fn handle_health<H: McpHost + ?Sized>(host: &H, drag_in_progress: bool) -> InspectResponse {
    let snap = host.health_snapshot();
    let zoom = if snap.scale_factor > 0.0 {
        snap.scale_factor
    } else {
        1.0
    };
    let ui_summary = host.ui_inspection_summary();
    InspectResponse::ok(json!({
        "status": "running",
        "physical_size": [snap.physical_size.0, snap.physical_size.1],
        "logical_size": [
            snap.physical_size.0 as f32 / zoom,
            snap.physical_size.1 as f32 / zoom,
        ],
        "scale_factor": snap.scale_factor,
        "mode": snap.mode,
        "selected_entity_bits": snap.selected_entity_bits,
        "node_count": ui_summary.node_count,
        "popup_active": ui_summary.popup_active,
        "active_combobox_tag": ui_summary.active_combobox_tag.map(|t| format!("0x{t:016x}")),
        "wants_keyboard_input": snap.wants_keyboard_input,
        "drag_in_progress": drag_in_progress,
        "camera": camera_state_json(&snap.camera),
    }))
}

/// Serializes filtered retained UI nodes, summary telemetry, popups, and floating dock windows.
///
/// Enforces optional `max_depth`, `interactive_only`, `max_nodes`, `summary`, and
/// `include_tag_rects` parameters while omitting null node properties for compact payloads.
pub fn handle_ui_tree_dump<H: McpHost + ?Sized>(host: &H, params: &Value) -> InspectResponse {
    let name_filter = params.get("name_filter").and_then(Value::as_str);
    let only_popups = params
        .get("only_popups")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let interactive_only = params
        .get("interactive_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let summary = params
        .get("summary")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let full = params.get("full").and_then(Value::as_bool).unwrap_or(false);
    let tag_filter = params.get("tag").and_then(parse_u64_json_value);

    let max_depth = match parse_optional_usize(params, "max_depth", 0) {
        Ok(v) => v,
        Err(e) => return InspectResponse::err(e),
    };
    let explicit_max_nodes = match parse_optional_usize(params, "max_nodes", 1) {
        Ok(v) => v,
        Err(e) => return InspectResponse::err(e),
    };
    let include_tag_rects = !summary
        && params
            .get("include_tag_rects")
            .and_then(Value::as_bool)
            .unwrap_or(full || tag_filter.is_some());

    let max_nodes = if summary {
        Some(0)
    } else if full {
        explicit_max_nodes
    } else {
        Some(explicit_max_nodes.unwrap_or(DEFAULT_UI_DUMP_MAX_NODES))
    };

    let filter = UiDumpFilter {
        tag: tag_filter,
        name_filter,
        only_popups,
        interactive_only,
        max_depth,
        max_nodes,
        include_tag_rects,
    };

    let dump = host.inspect_ui_nodes(&filter);
    let active_popup_tags: Vec<String> = dump
        .active_popup_tags
        .into_iter()
        .map(|t| format!("0x{t:016x}"))
        .collect();

    let floating_windows: Vec<Value> = host
        .floating_windows()
        .into_iter()
        .map(|w| {
            json!({
                "id": w.id,
                "title": w.title,
                "rect": rect_json(w.rect),
                "content_rect": rect_json(w.content_rect),
            })
        })
        .collect();

    let mut payload = json!({
        "screen_size": host.logical_screen_size(),
        "active_popup_tags": active_popup_tags,
        "active_combobox_tag": dump.active_combobox_tag.map(|t| format!("0x{t:016x}")),
        "floating_windows": floating_windows,
        "total_tree_nodes": dump.total_tree_nodes,
        "total_matching_nodes": dump.total_matching_nodes,
        "max_tree_depth": dump.max_tree_depth,
        "node_count": dump.nodes.len(),
        "truncated": dump.truncated,
    });

    if !summary {
        let nodes: Vec<Value> = dump.nodes.into_iter().map(compact_node_json).collect();
        payload["nodes"] = Value::Array(nodes);
        if include_tag_rects {
            let tag_rects: Vec<Value> = dump
                .tag_rects
                .into_iter()
                .map(|(tag, rect)| {
                    json!({
                        "tag": tag,
                        "tag_hex": format!("0x{tag:016x}"),
                        "rect": rect_json(rect),
                    })
                })
                .collect();
            payload["tag_rects"] = Value::Array(tag_rects);
        }
    }

    InspectResponse::ok(payload)
}

/// Lists all entities reported by `host`.
pub fn handle_list_entities<H: McpHost + ?Sized>(host: &H) -> InspectResponse {
    let (selected, list) = host.list_entities();
    let entities: Vec<Value> = list
        .into_iter()
        .map(|e| json!({ "id_bits": e.id_bits, "name": e.name }))
        .collect();
    InspectResponse::ok(json!({
        "selected_entity_bits": selected,
        "entities": entities,
    }))
}

/// Selects a target entity via `host` and notifies UI panels.
pub fn handle_select_entity<H: McpHost + ?Sized>(host: &mut H, params: &Value) -> InspectResponse {
    let id_bits = params.get("id_bits").and_then(Value::as_u64);
    let name = params.get("name").and_then(Value::as_str);
    match host.select_entity(id_bits, name) {
        Ok(selected) => InspectResponse::ok(json!({ "selected_entity_bits": selected })),
        Err(msg) => InspectResponse::err(msg),
    }
}

/// Returns serialized components for an entity via `host`.
pub fn handle_inspect_entity<H: McpHost + ?Sized>(host: &H, params: &Value) -> InspectResponse {
    let id_bits = params.get("id_bits").and_then(Value::as_u64);
    let name = params.get("name").and_then(Value::as_str);
    match host.inspect_entity(id_bits, name) {
        Ok((bits, components)) => InspectResponse::ok(json!({
            "id_bits": bits,
            "component_count": components.len(),
            "components": components,
        })),
        Err(msg) => InspectResponse::err(msg),
    }
}

/// Returns recent filtered log entries via `host`.
pub fn handle_engine_logs<H: McpHost + ?Sized>(host: &H, params: &Value) -> InspectResponse {
    let limit = params
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, 200) as usize;
    let level = params.get("level").and_then(Value::as_str);

    match host.recent_logs(limit, level) {
        Ok((total_count, entries)) => {
            let logs: Vec<Value> = entries
                .into_iter()
                .map(|e| {
                    json!({
                        "timestamp": e.timestamp,
                        "level": e.level,
                        "target": e.target,
                        "message": e.message,
                    })
                })
                .collect();
            InspectResponse::ok(json!({
                "total_log_count": total_count,
                "returned": logs.len(),
                "logs": logs,
            }))
        }
        Err(msg) => InspectResponse::err(msg),
    }
}

/// Captures a live WGPU screenshot with optional scaling, format selection, disk write, and inline base64.
///
/// Accepts optional `path` (string), `max_width` (u32 > 0), `format` (`"png"` | `"jpeg"`),
/// `quality` (JPEG 1..=100, default 85), and `return_base64` (bool). When `return_base64` is `true`
/// and `path` is omitted, encoding remains strictly in memory without disk I/O.
pub fn handle_screenshot<H: McpHost + ?Sized>(
    host: &mut H,
    overlay: &mut InspectVisualOverlay,
    params: &Value,
) -> InspectResponse {
    let return_base64 = params
        .get("return_base64")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let explicit_path = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resolved_path = match (explicit_path, return_base64) {
        (Some(p), _) => Some(p),
        (None, true) => None,
        (None, false) => Some("target/aeon_inspect_shot.png"),
    };

    let format = match params.get("format").and_then(Value::as_str) {
        Some(raw) => match ScreenshotFormat::parse(raw) {
            Ok(fmt) => fmt,
            Err(e) => return InspectResponse::err(e),
        },
        None => ScreenshotFormat::Png,
    };

    let max_width = match params.get("max_width") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(mw) if mw > 0 => Some(mw),
            _ => return InspectResponse::err("Field 'max_width' must be a positive integer"),
        },
    };

    let jpeg_quality = params
        .get("quality")
        .and_then(Value::as_u64)
        .and_then(|n| u8::try_from(n).ok())
        .unwrap_or(85)
        .clamp(1, 100);

    let options = ScreenshotOptions {
        path: resolved_path.map(Path::new),
        max_width,
        format,
        jpeg_quality,
    };

    match capture_ui_screenshot_with_options(host, overlay, &options) {
        Ok(shot) => {
            let mut body = json!({
                "width": shot.width,
                "height": shot.height,
                "mime_type": shot.mime_type,
                "byte_len": shot.bytes.len(),
            });
            if let Some(p) = resolved_path {
                body["path"] = Value::String(p.to_string());
            }
            if return_base64 {
                body["data_base64"] = Value::String(encode_base64(&shot.bytes));
            }
            InspectResponse::ok(body)
        }
        Err(e) => InspectResponse::err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{
        McpCameraState, McpCameraUpdate, McpFloatingWindow, McpGizmoSpec, McpHealthSnapshot,
    };
    use irisui::core::UiEvent;
    use irisui::workbench::{UiInspectionSummary, UiNodeDump, UiTreeDump};
    use winit::keyboard::KeyCode as WinitKeyCode;

    struct DumpMockHost {
        dump: UiTreeDump,
    }

    impl DumpMockHost {
        fn sample() -> Self {
            let make_node =
                |id: &str, depth: usize, name: &str, interactive: bool, rect: Rect| UiNodeDump {
                    id: id.to_string(),
                    depth,
                    name: Some(name.to_string()),
                    parent_name: None,
                    tag: 0,
                    role: "Container".to_string(),
                    layer: "Base".to_string(),
                    computed_rect: rect,
                    position: "Relative".to_string(),
                    inset_left: None,
                    inset_top: None,
                    interactive,
                    text: None,
                };
            Self {
                dump: UiTreeDump {
                    nodes: vec![
                        make_node("0", 0, "Root", false, Rect::new(0.0, 0.0, 800.0, 600.0)),
                        make_node(
                            "1",
                            1,
                            "PlayButton",
                            true,
                            Rect::new(10.0, 10.0, 60.0, 24.0),
                        ),
                        make_node(
                            "2",
                            2,
                            "NestedLabel",
                            false,
                            Rect::new(14.0, 12.0, 40.0, 16.0),
                        ),
                    ],
                    total_tree_nodes: 3,
                    total_matching_nodes: 3,
                    max_tree_depth: 2,
                    truncated: false,
                    tag_rects: vec![(0x42, Rect::new(10.0, 10.0, 60.0, 24.0))],
                    active_popup_tags: Vec::new(),
                    active_combobox_tag: None,
                },
            }
        }
    }

    impl McpHost for DumpMockHost {
        fn health_snapshot(&self) -> McpHealthSnapshot {
            unreachable!()
        }
        fn ui_inspection_summary(&self) -> UiInspectionSummary {
            unreachable!()
        }
        fn inspect_ui_nodes(&self, filter: &UiDumpFilter<'_>) -> UiTreeDump {
            let mut nodes: Vec<UiNodeDump> = self
                .dump
                .nodes
                .iter()
                .filter(|n| filter.max_depth.is_none_or(|md| n.depth <= md))
                .filter(|n| !filter.interactive_only || n.interactive)
                .cloned()
                .collect();
            let total_matching_nodes = nodes.len();
            if let Some(limit) = filter.max_nodes {
                nodes.truncate(limit);
            }
            UiTreeDump {
                truncated: total_matching_nodes > nodes.len(),
                total_matching_nodes,
                nodes,
                tag_rects: if filter.include_tag_rects {
                    self.dump.tag_rects.clone()
                } else {
                    Vec::new()
                },
                ..self.dump.clone()
            }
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
            Some([800.0, 600.0])
        }
        fn dispatch_ui_event(&mut self, _: &UiEvent) -> bool {
            false
        }
        fn inject_shortcut_key(&mut self, _: WinitKeyCode, _: bool) {}
        fn invalidate_ui(&mut self, _: bool) {}
        fn request_redraw(&self) {}
        fn gpu_handles(&self) -> crate::McpGpuHandles<'_> {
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
        fn list_entities(&self) -> (Option<u64>, Vec<crate::McpEntityInfo>) {
            (None, Vec::new())
        }
        fn select_entity(&mut self, _: Option<u64>, _: Option<&str>) -> Result<u64, String> {
            Ok(0)
        }
        fn inspect_entity(
            &self,
            _: Option<u64>,
            _: Option<&str>,
        ) -> Result<(u64, serde_json::Map<String, Value>), String> {
            Ok((0, serde_json::Map::new()))
        }
        fn recent_logs(
            &self,
            _: usize,
            _: Option<&str>,
        ) -> Result<(u64, Vec<crate::McpLogEntry>), String> {
            Ok((0, Vec::new()))
        }
        fn spawn_entity(
            &mut self,
            _: &crate::McpSpawnEntitySpec,
        ) -> Result<crate::McpSpawnResult, String> {
            unreachable!()
        }
        fn batch_spawn_entities(
            &mut self,
            _: &[crate::McpSpawnEntitySpec],
        ) -> Result<Vec<crate::McpSpawnResult>, String> {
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
        ) -> Result<crate::McpSaveSlotReport, String> {
            unreachable!()
        }
        fn set_engine_mode(&mut self, _: &str) -> Result<String, String> {
            unreachable!()
        }
        fn inject_game_input(&mut self, _: &crate::McpGameInputCommand) -> Result<Value, String> {
            unreachable!()
        }
        fn run_project_export(&mut self, _: &crate::McpExportRequestSpec) -> Result<Value, String> {
            unreachable!()
        }
        fn camera_state(&self) -> McpCameraState {
            McpCameraState::default()
        }
        fn set_camera_state(&mut self, _: &McpCameraUpdate) -> Result<McpCameraState, String> {
            unreachable!()
        }
        fn focus_camera(
            &mut self,
            _: Option<u64>,
            _: Option<&str>,
            _: Option<[f32; 3]>,
            _: f32,
        ) -> Result<McpCameraState, String> {
            unreachable!()
        }
        fn reparent_entity(
            &mut self,
            _: Option<u64>,
            _: Option<&str>,
            _: Option<u64>,
            _: Option<&str>,
            _: bool,
        ) -> Result<Value, String> {
            unreachable!()
        }
        fn configure_viewport(&mut self, _: &McpGizmoSpec) -> Result<Value, String> {
            unreachable!()
        }
        fn list_project_assets(&self, _: Option<&str>, _: Option<&str>) -> Result<Value, String> {
            unreachable!()
        }
        fn spawn_asset_at(
            &mut self,
            _: &str,
            _: [f32; 3],
            _: Option<&str>,
        ) -> Result<crate::McpSpawnResult, String> {
            unreachable!()
        }
    }

    #[test]
    fn test_handle_ui_tree_dump_summary_compact_output_and_validation() {
        let host = DumpMockHost::sample();

        // Summary mode must omit large nodes and tag_rects arrays.
        let summary_resp = handle_ui_tree_dump(&host, &json!({ "summary": true }));
        assert!(summary_resp.ok);
        let summary_data = summary_resp.result.expect("summary result");
        assert!(
            summary_data.get("nodes").is_none(),
            "Summary mode must omit nodes array"
        );
        assert!(
            summary_data.get("tag_rects").is_none(),
            "Summary mode must omit tag_rects array"
        );

        // Default dump must omit null fields and omit tag_rects unless requested.
        let default_resp = handle_ui_tree_dump(&host, &json!({}));
        assert!(default_resp.ok);
        let default_data = default_resp.result.expect("default result");
        assert!(
            default_data.get("tag_rects").is_none(),
            "Default dump must omit tag_rects unless include_tag_rects=true"
        );
        let first_node = default_data["nodes"][0].as_object().expect("node object");
        assert!(
            !first_node.contains_key("inset_left"),
            "Null optional fields must be omitted from node JSON"
        );

        // Negative max_depth and zero max_nodes must fail deterministically.
        let invalid_resp = handle_ui_tree_dump(&host, &json!({ "max_depth": -1 }));
        assert!(!invalid_resp.ok, "Negative max_depth must return error");
        let zero_limit_resp = handle_ui_tree_dump(&host, &json!({ "max_nodes": 0 }));
        assert!(!zero_limit_resp.ok, "Zero max_nodes must return error");

        // Depth and interactive filters must prune node payload accordingly.
        let depth_resp = handle_ui_tree_dump(
            &host,
            &json!({ "max_depth": 1, "interactive_only": true, "include_tag_rects": true }),
        );
        assert!(depth_resp.ok);
        let depth_data = depth_resp.result.expect("depth result");
        assert_eq!(depth_data["node_count"], 1);
        assert_eq!(depth_data["nodes"][0]["name"], "PlayButton");
        assert_eq!(depth_data["nodes"][0]["depth"], 1);
        assert_eq!(depth_data["tag_rects"].as_array().map(Vec::len), Some(1));
    }
}
