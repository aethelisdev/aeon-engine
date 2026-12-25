// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! MCP tool schema catalog and tool-to-RPC method routing table.

use serde_json::{Value, json};

/// Maps every remote HTTP-bridged MCP tool name onto its underlying JSON-RPC method.
const REMOTE_TOOL_ROUTES: &[(&str, &str)] = &[
    ("aeon_ui_dump", "ui.tree_dump"),
    ("aeon_ui_click", "ui.click"),
    ("aeon_ui_drag", "ui.drag"),
    ("aeon_ui_move", "ui.mouse_move"),
    ("aeon_ui_scroll", "ui.scroll"),
    ("aeon_ui_key", "ui.key"),
    ("aeon_ui_type", "ui.type_text"),
    ("aeon_list_entities", "scene.list_entities"),
    ("aeon_select_entity", "scene.select_entity"),
    ("aeon_inspect_entity", "scene.inspect_entity"),
    ("aeon_spawn_entity", "scene.spawn_entity"),
    ("aeon_set_component", "scene.set_component"),
    ("aeon_remove_component", "scene.remove_component"),
    ("aeon_despawn_entity", "scene.despawn_entity"),
    ("aeon_reparent_entity", "scene.reparent"),
    ("aeon_spawn_asset", "scene.spawn_asset"),
    ("aeon_batch_spawn", "scene.batch_spawn"),
    ("aeon_save_world", "scene.save_world"),
    ("aeon_load_world", "scene.load_world"),
    ("aeon_test_save_slot", "scene.test_save_slot"),
    ("aeon_camera_get", "camera.get"),
    ("aeon_camera_set", "camera.set"),
    ("aeon_camera_focus", "camera.focus"),
    ("aeon_viewport_configure", "viewport.configure"),
    ("aeon_list_assets", "assets.list"),
    ("aeon_set_mode", "engine.set_mode"),
    ("aeon_game_input", "input.game"),
    ("aeon_export_project", "project.export"),
    ("aeon_engine_logs", "engine.logs"),
    ("aeon_screenshot", "render.screenshot"),
];

/// Resolves an MCP tool identifier onto its HTTP `/rpc` method name, if remotely bridged.
#[must_use]
pub fn map_tool_to_rpc(name: &str) -> Option<&'static str> {
    REMOTE_TOOL_ROUTES
        .iter()
        .find_map(|&(tool, rpc)| (tool == name).then_some(rpc))
}

/// Returns the complete MCP `tools/list` schema catalog parameterized by `default_port`.
#[must_use]
pub fn tool_definitions(default_port: u16) -> Value {
    let target_schema = json!({
        "description": "Target as [x, y] array, widget name string, or {point, tag, name} object."
    });
    json!([
        {
            "name": "aeon_launch",
            "description": "Builds (optional) and launches Aeon Engine with live MCP inspection enabled.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "mode": { "type": "string", "enum": ["3D", "2D"], "default": "3D" },
                    "project_path": { "type": "string" },
                    "build": { "type": "boolean", "default": true },
                    "timeout_secs": { "type": "number", "default": 25.0 }
                }
            }
        },
        {
            "name": "aeon_stop",
            "description": "Terminates the running Aeon Engine inspection instance.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "aeon_health",
            "description": "Returns live window size, DPI scale factor, active mode, selected entity, and popup state.",
            "inputSchema": {
                "type": "object",
                "properties": { "port": { "type": "integer", "default": default_port } }
            }
        },
        {
            "name": "aeon_ui_dump",
            "description": "Inspects live UiTree nodes and popups. Supports max_depth, interactive_only, summary, max_nodes, and tag/name filtering.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "name_filter": { "type": "string" },
                    "only_popups": { "type": "boolean", "default": false },
                    "interactive_only": { "type": "boolean", "default": false },
                    "max_depth": { "type": "integer", "minimum": 0, "description": "Maximum hierarchy depth relative to UiTree root (0 = root only)" },
                    "max_nodes": { "type": "integer", "minimum": 1, "description": "Maximum nodes returned before truncation (default 120 unless full=true)" },
                    "summary": { "type": "boolean", "default": false, "description": "When true, returns only counts, popups, and floating windows without node arrays" },
                    "include_tag_rects": { "type": "boolean", "description": "Include cached semantic tag_rects array (defaults true when tag or full is set; always false when summary=true)" },
                    "full": { "type": "boolean", "default": false, "description": "Disable default node cap and include tag_rects" },
                    "tag": { "type": "string", "description": "Decimal or 0x hex tag filter" }
                }
            }
        },
        {
            "name": "aeon_ui_click",
            "description": "Injects real MouseMove + MouseDown + MouseUp UI events (single or double click) with visual ripple.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "target": target_schema,
                    "point": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "tag": { "type": "string" },
                    "name": { "type": "string" },
                    "index": { "type": "integer", "default": 0 },
                    "button": { "type": "string", "enum": ["left", "right", "middle"], "default": "left" },
                    "double_click": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "aeon_ui_drag",
            "description": "Performs a smooth multi-frame interpolated pointer drag from 'from' to 'to' visible live on screen.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "from": target_schema,
                    "to": target_schema,
                    "steps": { "type": "integer", "default": 12, "minimum": 1, "maximum": 120 },
                    "button": { "type": "string", "enum": ["left", "right", "middle"], "default": "left" }
                },
                "required": ["from", "to"]
            }
        },
        {
            "name": "aeon_ui_move",
            "description": "Injects a live MouseMove event to trigger hover states and updates the visual cursor marker.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "x": { "type": "number" },
                    "y": { "type": "number" }
                },
                "required": ["x", "y"]
            }
        },
        {
            "name": "aeon_ui_scroll",
            "description": "Injects a live MouseScroll event at (x, y) with a visual scroll ripple.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "delta_y": { "type": "number" }
                },
                "required": ["x", "y", "delta_y"]
            }
        },
        {
            "name": "aeon_ui_key",
            "description": "Injects a keyboard key press/release (Escape, Enter, Tab, Delete, F5, or key \"z\" with ctrl=true).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "key": { "type": "string" },
                    "ctrl": { "type": "boolean", "default": false },
                    "shift": { "type": "boolean", "default": false }
                },
                "required": ["key"]
            }
        },
        {
            "name": "aeon_ui_type",
            "description": "Types UTF-8 text into the currently focused UI input widget, optionally submitting with Enter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "text": { "type": "string" },
                    "submit": { "type": "boolean", "default": false }
                },
                "required": ["text"]
            }
        },
        {
            "name": "aeon_list_entities",
            "description": "Lists entities in the active ECS world and shows the current selection.",
            "inputSchema": {
                "type": "object",
                "properties": { "port": { "type": "integer", "default": default_port } }
            }
        },
        {
            "name": "aeon_select_entity",
            "description": "Selects an entity by name or id_bits and marks Inspector/Hierarchy dirty.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "name": { "type": "string" },
                    "id_bits": { "type": "integer" }
                }
            }
        },
        {
            "name": "aeon_inspect_entity",
            "description": "Reads all dynamic ECS components on the target or currently selected entity as JSON.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "name": { "type": "string" },
                    "id_bits": { "type": "integer" }
                }
            }
        },
        {
            "name": "aeon_spawn_entity",
            "description": "Spawns a new entity at 'position' with optional Name and arbitrary dynamic ECS components.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "name": { "type": "string" },
                    "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 0.0] },
                    "components": { "type": "object", "additionalProperties": true },
                    "select": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "aeon_set_component",
            "description": "Attaches or merges JSON component fields onto an entity using dynamic engine reflection.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "id_bits": { "type": "integer" },
                    "name": { "type": "string" },
                    "component": { "type": "string" },
                    "fields": { "type": "object", "additionalProperties": true },
                    "merge": { "type": "boolean", "default": true }
                },
                "required": ["component"]
            }
        },
        {
            "name": "aeon_remove_component",
            "description": "Removes a registered component by type name from a target or selected entity.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "id_bits": { "type": "integer" },
                    "name": { "type": "string" },
                    "component": { "type": "string" }
                },
                "required": ["component"]
            }
        },
        {
            "name": "aeon_despawn_entity",
            "description": "Despawns a target or currently selected entity from the live world and resyncs physics/UI.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "id_bits": { "type": "integer" },
                    "name": { "type": "string" }
                }
            }
        },
        {
            "name": "aeon_reparent_entity",
            "description": "Reparents a child entity under a parent entity or clears its parent while preserving world transform.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "child_id_bits": { "type": "integer" },
                    "child_name": { "type": "string" },
                    "parent_id_bits": { "type": "integer" },
                    "parent_name": { "type": "string" },
                    "clear_parent": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "aeon_spawn_asset",
            "description": "Loads and spawns a project asset (.glb, .gltf, .png, .aeprefab) into the scene at position.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "path": { "type": "string" },
                    "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "name": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "aeon_batch_spawn",
            "description": "Spawns up to 2048 entities with Position, Name, and dynamic components (atomic rollback on error; one undo entry per entity).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "entities": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string" },
                                "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                                "components": { "type": "object", "additionalProperties": true },
                                "select": { "type": "boolean", "default": false }
                            }
                        }
                    }
                },
                "required": ["entities"]
            }
        },
        {
            "name": "aeon_save_world",
            "description": "Saves the live world into a partitioned binary .aeworld archive directory.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "path": { "type": "string" }
                }
            }
        },
        {
            "name": "aeon_load_world",
            "description": "Loads a binary .aeworld archive (monolithic or partitioned) into the live session and resyncs physics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "aeon_test_save_slot",
            "description": "Captures a runtime .aesave delta snapshot, writes atomically to slot_N.aesave, reloads it, and verifies entity counts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "slot_index": { "type": "integer", "minimum": 0, "maximum": 65535, "default": 0 },
                    "label": { "type": "string", "default": "MCP Verification Save" }
                }
            }
        },
        {
            "name": "aeon_camera_get",
            "description": "Reads live viewport camera position, target, yaw/pitch angles, projection mode, and look status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port }
                }
            }
        },
        {
            "name": "aeon_camera_set",
            "description": "Moves, rotates, orbits, or changes projection on the active viewport camera visibly live.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "target": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "yaw_deg": { "type": "number" },
                    "pitch_deg": { "type": "number" },
                    "delta_yaw_deg": { "type": "number" },
                    "delta_pitch_deg": { "type": "number" },
                    "mode": { "type": "string", "enum": ["Perspective", "Orthographic"] },
                    "fov_y": { "type": "number" },
                    "ortho_scale": { "type": "number" }
                }
            }
        },
        {
            "name": "aeon_camera_focus",
            "description": "Frames the viewport camera smoothly onto an entity or world-space point.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "id_bits": { "type": "integer" },
                    "name": { "type": "string" },
                    "point": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "distance": { "type": "number", "default": 5.0 }
                }
            }
        },
        {
            "name": "aeon_viewport_configure",
            "description": "Sets Edit gizmo tool/space and toggles viewport grid, wireframe, and collider overlays.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "mode": { "type": "string", "enum": ["Select", "Translate", "Rotate", "Scale", "Pan", "Hand"] },
                    "space": { "type": "string", "enum": ["World", "Local"] },
                    "show_grid": { "type": "boolean" },
                    "wireframe": { "type": "boolean" },
                    "show_colliders": { "type": "boolean" }
                }
            }
        },
        {
            "name": "aeon_list_assets",
            "description": "Lists indexed project assets from Content/Worlds or assets/ optionally filtered by kind/folder.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "kind": { "type": "string" },
                    "folder": { "type": "string" }
                }
            }
        },
        {
            "name": "aeon_set_mode",
            "description": "Switches live engine execution state between Edit and Play modes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "mode": { "type": "string", "enum": ["Edit", "Play"] }
                },
                "required": ["mode"]
            }
        },
        {
            "name": "aeon_game_input",
            "description": "Injects gameplay/free-fly key & mouse button states, raw look mouse_delta, and scroll_delta into InputManager.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "keys_pressed": { "type": "array", "items": { "type": "string" } },
                    "keys_released": { "type": "array", "items": { "type": "string" } },
                    "mouse_buttons_pressed": { "type": "array", "items": { "type": "string", "enum": ["left", "right", "middle"] } },
                    "mouse_buttons_released": { "type": "array", "items": { "type": "string", "enum": ["left", "right", "middle"] } },
                    "mouse_delta": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "scroll_delta": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "clear": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "aeon_export_project",
            "description": "Runs ae_export to cook assets and build/stage a standalone Linux, Windows, or Android package.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "project_root": { "type": "string", "default": "." },
                    "output_dir": { "type": "string", "default": "dist_export/mcp" },
                    "target": { "type": "string", "enum": ["linux", "windows-gnu", "windows-msvc", "android"], "default": "linux" },
                    "compression": { "type": "string", "enum": ["lz4", "raw"], "default": "lz4" },
                    "build_binary": { "type": "boolean", "default": false },
                    "selected_worlds": { "type": "array", "items": { "type": "string" } }
                }
            }
        },
        {
            "name": "aeon_engine_logs",
            "description": "Fetches recent entries from the live editor logger ring buffer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "limit": { "type": "integer", "default": 50 },
                    "level": { "type": "string", "enum": ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"] }
                }
            }
        },
        {
            "name": "aeon_screenshot",
            "description": "Captures live WGPU UI + 3D viewport (+ agent visual marker), optionally downscaled, and returns it inline in memory or saves to disk.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "port": { "type": "integer", "default": default_port },
                    "path": { "type": "string" },
                    "inline": { "type": "boolean", "default": true },
                    "max_width": { "type": "integer", "minimum": 1, "description": "Optional width cap preserving aspect ratio (defaults to 1280 for inline captures)" },
                    "format": { "type": "string", "enum": ["png", "jpeg", "jpg"], "default": "png" },
                    "quality": { "type": "integer", "minimum": 1, "maximum": 100, "default": 85 }
                }
            }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_remote_tools_have_schemas_and_routes() {
        let defs = tool_definitions(7878);
        let list = defs.as_array().expect("tools array");
        assert_eq!(list.len(), 33);
        for &(tool_name, rpc_name) in REMOTE_TOOL_ROUTES {
            assert_eq!(map_tool_to_rpc(tool_name), Some(rpc_name));
            assert!(
                list.iter()
                    .any(|entry| entry.get("name").and_then(Value::as_str) == Some(tool_name)),
                "Missing tool schema for {tool_name}"
            );
        }
        assert!(map_tool_to_rpc("nonexistent_tool").is_none());
    }
}
