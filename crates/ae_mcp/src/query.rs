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
use serde_json::{Value, json};
use std::path::Path;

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

/// Serializes active retained UI nodes, tag bounding caches, popups, and floating dock windows.
pub fn handle_ui_tree_dump<H: McpHost + ?Sized>(host: &H, params: &Value) -> InspectResponse {
    let name_filter = params.get("name_filter").and_then(Value::as_str);
    let only_popups = params
        .get("only_popups")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let tag_filter = params.get("tag").and_then(parse_u64_json_value);

    let dump = host.inspect_ui_nodes(tag_filter, name_filter, only_popups);
    let nodes: Vec<Value> = dump
        .nodes
        .into_iter()
        .map(|node| {
            json!({
                "id": node.id,
                "name": node.name,
                "parent_name": node.parent_name,
                "tag": node.tag,
                "tag_hex": format!("0x{:016x}", node.tag),
                "role": node.role,
                "layer": node.layer,
                "computed_rect": rect_json(node.computed_rect),
                "position": node.position,
                "inset_left": node.inset_left,
                "inset_top": node.inset_top,
                "interactive": node.interactive,
                "text": node.text,
            })
        })
        .collect();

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

    InspectResponse::ok(json!({
        "screen_size": host.logical_screen_size(),
        "active_popup_tags": active_popup_tags,
        "active_combobox_tag": dump.active_combobox_tag.map(|t| format!("0x{t:016x}")),
        "floating_windows": floating_windows,
        "node_count": nodes.len(),
        "nodes": nodes,
        "tag_rects": tag_rects,
    }))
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