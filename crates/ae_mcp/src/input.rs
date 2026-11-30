// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pointer, scroll, and key/target resolution helpers for live [`crate::McpHost`] control.

use crate::host::McpHost;
use crate::overlay::InspectVisualOverlay;
use crate::protocol::{InspectResponse, parse_u64_json_value};
use irisui::core::{KeyCode, MouseButton, Point, UiEvent};
use serde_json::{Value, json};
use winit::keyboard::KeyCode as WinitKeyCode;

/// Injects click (`left`/`right`/`middle`, single or double) events through `host`.
pub fn handle_ui_click<H: McpHost + ?Sized>(
    host: &mut H,
    overlay: &mut InspectVisualOverlay,
    params: &Value,
) -> InspectResponse {
    let point = match resolve_click_target(host, params) {
        Ok(pt) => pt,
        Err(msg) => return InspectResponse::err(msg),
    };

    let button = parse_mouse_button(params.get("button").and_then(Value::as_str));
    let double_click = params
        .get("double_click")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let moved = host.dispatch_ui_event(&UiEvent::MouseMove { point });
    let mut down = host.dispatch_ui_event(&UiEvent::MouseDown { point, button });
    let mut up = host.dispatch_ui_event(&UiEvent::MouseUp { point, button });

    if double_click {
        down |= host.dispatch_ui_event(&UiEvent::MouseDown { point, button });
        up |= host.dispatch_ui_event(&UiEvent::MouseUp { point, button });
    }

    overlay.record_click(point, button, double_click);
    host.invalidate_ui(true);

    let ui_summary = host.ui_inspection_summary();
    InspectResponse::ok(json!({
        "clicked_point": [point.x, point.y],
        "double_click": double_click,
        "consumed": { "move": moved, "down": down, "up": up },
        "active_combobox_tag": ui_summary.active_combobox_tag.map(|t| format!("0x{t:016x}")),
        "active_popup_tags": ui_summary.active_popup_tags.iter().map(|t| format!("0x{t:016x}")).collect::<Vec<_>>(),
    }))
}

/// Injects a pointer movement event through `host` and updates `overlay`.
pub fn handle_ui_mouse_move<H: McpHost + ?Sized>(
    host: &mut H,
    overlay: &mut InspectVisualOverlay,
    params: &Value,
) -> InspectResponse {
    let Some(x) = params.get("x").and_then(Value::as_f64) else {
        return InspectResponse::err("Missing float param 'x'");
    };
    let Some(y) = params.get("y").and_then(Value::as_f64) else {
        return InspectResponse::err("Missing float param 'y'");
    };
    let point = Point::new(x as f32, y as f32);
    let consumed = host.dispatch_ui_event(&UiEvent::MouseMove { point });
    overlay.record_move(point);
    host.request_redraw();
    InspectResponse::ok(json!({ "point": [x, y], "consumed": consumed }))
}

/// Injects a vertical mouse scroll delta at `(x, y)` with ripple visual feedback.
pub fn handle_ui_scroll<H: McpHost + ?Sized>(
    host: &mut H,
    overlay: &mut InspectVisualOverlay,
    params: &Value,
) -> InspectResponse {
    let x = params.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let y = params.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let delta_y = params.get("delta_y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let point = Point::new(x, y);
    let _ = host.dispatch_ui_event(&UiEvent::MouseMove { point });
    let consumed = host.dispatch_ui_event(&UiEvent::MouseScroll {
        delta_x: 0.0,
        delta_y,
        point,
    });
    overlay.record_scroll(point);
    host.request_redraw();
    InspectResponse::ok(json!({ "point": [x, y], "delta_y": delta_y, "consumed": consumed }))
}

/// Parses an optional mouse button string (`"left"`, `"right"`, `"middle"`).
#[must_use]
pub fn parse_mouse_button(raw: Option<&str>) -> MouseButton {
    match raw {
        Some("right") => MouseButton::Right,
        Some("middle") => MouseButton::Middle,
        _ => MouseButton::Left,
    }
}

/// Resolves a coordinate target from `[x, y]`, a widget name string, or `{point, tag, name}` object.
///
/// # Errors
/// Returns a descriptive error string when the target descriptor is malformed or missing.
pub fn resolve_point_value<H: McpHost + ?Sized>(host: &H, val: &Value) -> Result<Point, String> {
    if let Some(arr) = val.as_array()
        && arr.len() >= 2
        && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64())
    {
        return Ok(Point::new(x as f32, y as f32));
    }
    if val.is_object() {
        return resolve_click_target(host, val);
    }
    if let Some(name) = val.as_str() {
        if let Some(tag) = parse_u64_json_value(val)
            && name.starts_with("0x")
        {
            return resolve_tag_center(host, tag);
        }
        return resolve_name_center(host, name, 0);
    }
    Err("Expected [x, y], widget name string, or {point/tag/name} object".to_string())
}

/// Resolves a target center point from `point`, `tag`, or `name`/`index` JSON fields.
///
/// # Errors
/// Returns an error string when no valid matching node or coordinate exists.
pub fn resolve_click_target<H: McpHost + ?Sized>(
    host: &H,
    params: &Value,
) -> Result<Point, String> {
    if let Some(target_val) = params.get("target") {
        let index = params.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        match target_val {
            Value::Array(arr) => {
                if arr.len() >= 2
                    && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64())
                {
                    return Ok(Point::new(x as f32, y as f32));
                }
            }
            Value::String(name) => {
                return resolve_name_center(host, name, index);
            }
            Value::Object(_) => {
                return resolve_click_target(host, target_val);
            }
            _ => {}
        }
    }

    if let Some(arr) = params.get("point").and_then(Value::as_array)
        && arr.len() >= 2
        && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64())
    {
        return Ok(Point::new(x as f32, y as f32));
    }

    if let Some(tag) = params.get("tag").and_then(parse_u64_json_value) {
        return resolve_tag_center(host, tag);
    }

    if let Some(name) = params.get("name").and_then(Value::as_str) {
        let idx = params.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        return resolve_name_center(host, name, idx);
    }

    Err("Target requires 'point': [x, y], 'tag', 'name', or 'target'".to_string())
}

fn resolve_tag_center<H: McpHost + ?Sized>(host: &H, tag: u64) -> Result<Point, String> {
    let rect = host
        .resolve_tag_rect(tag)
        .ok_or_else(|| format!("Tag 0x{tag:016x} has no resolved bounding rect"))?;
    Ok(Point::new(
        rect.x + rect.width * 0.5,
        rect.y + rect.height * 0.5,
    ))
}

fn resolve_name_center<H: McpHost + ?Sized>(
    host: &H,
    name: &str,
    idx: usize,
) -> Result<Point, String> {
    let rect = host
        .resolve_widget_rect(name, idx)
        .ok_or_else(|| format!("Widget '{name}' (index {idx}) not found with non-zero rect"))?;
    Ok(Point::new(
        rect.x + rect.width * 0.5,
        rect.y + rect.height * 0.5,
    ))
}

/// Resolves a key name or single character string directly to [`WinitKeyCode`] for gameplay/shortcut injection.
#[must_use]
pub fn parse_winit_key_code(raw: &str) -> Option<WinitKeyCode> {
    if let Some((_, _, Some(winit_code))) = parse_key_spec(raw) {
        return Some(winit_code);
    }
    if let Some(suffix) = raw.strip_prefix("Key")
        && suffix.len() == 1
        && let Some(ch) = suffix.chars().next()
        && ch.is_ascii_alphabetic()
    {
        return char_to_winit_key(ch);
    }
    if let Some(suffix) = raw.strip_prefix("Digit")
        && suffix.len() == 1
        && let Some(ch) = suffix.chars().next()
        && ch.is_ascii_digit()
    {
        return char_to_winit_key(ch);
    }
    match raw {
        "Shift" | "ShiftLeft" => Some(WinitKeyCode::ShiftLeft),
        "ShiftRight" => Some(WinitKeyCode::ShiftRight),
        "Ctrl" | "Control" | "ControlLeft" => Some(WinitKeyCode::ControlLeft),
        "ControlRight" => Some(WinitKeyCode::ControlRight),
        "Alt" | "AltLeft" => Some(WinitKeyCode::AltLeft),
        "AltRight" => Some(WinitKeyCode::AltRight),
        _ => None,
    }
}

/// Parses named keys (`"Escape"`, `"Enter"`, `"F5"`, etc.) or single characters into Iris/Winit codes.
#[must_use]
pub fn parse_key_spec(raw: &str) -> Option<(KeyCode, Option<char>, Option<WinitKeyCode>)> {
    match raw {
        "Escape" | "Esc" => Some((KeyCode::Escape, None, Some(WinitKeyCode::Escape))),
        "Enter" | "Return" => Some((KeyCode::Enter, None, Some(WinitKeyCode::Enter))),
        "Tab" => Some((KeyCode::Tab, None, Some(WinitKeyCode::Tab))),
        "Backspace" => Some((KeyCode::Backspace, None, Some(WinitKeyCode::Backspace))),
        "Delete" | "Del" => Some((KeyCode::Delete, None, Some(WinitKeyCode::Delete))),
        "Space" | " " => Some((KeyCode::Space, Some(' '), Some(WinitKeyCode::Space))),
        "ArrowLeft" | "Left" => Some((KeyCode::ArrowLeft, None, Some(WinitKeyCode::ArrowLeft))),
        "ArrowRight" | "Right" => Some((KeyCode::ArrowRight, None, Some(WinitKeyCode::ArrowRight))),
        "ArrowUp" | "Up" => Some((KeyCode::ArrowUp, None, Some(WinitKeyCode::ArrowUp))),
        "ArrowDown" | "Down" => Some((KeyCode::ArrowDown, None, Some(WinitKeyCode::ArrowDown))),
        "Home" => Some((KeyCode::Home, None, Some(WinitKeyCode::Home))),
        "End" => Some((KeyCode::End, None, Some(WinitKeyCode::End))),
        "F5" => Some((KeyCode::Other, None, Some(WinitKeyCode::F5))),
        "F2" => Some((KeyCode::Other, None, Some(WinitKeyCode::F2))),
        other => {
            let mut chars = other.chars();
            let ch = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            Some((KeyCode::Character(ch), Some(ch), char_to_winit_key(ch)))
        }
    }
}

const fn char_to_winit_key(ch: char) -> Option<WinitKeyCode> {
    match ch.to_ascii_lowercase() {
        'a' => Some(WinitKeyCode::KeyA),
        'b' => Some(WinitKeyCode::KeyB),
        'c' => Some(WinitKeyCode::KeyC),
        'd' => Some(WinitKeyCode::KeyD),
        'e' => Some(WinitKeyCode::KeyE),
        'f' => Some(WinitKeyCode::KeyF),
        'g' => Some(WinitKeyCode::KeyG),
        'h' => Some(WinitKeyCode::KeyH),
        'i' => Some(WinitKeyCode::KeyI),
        'j' => Some(WinitKeyCode::KeyJ),
        'k' => Some(WinitKeyCode::KeyK),
        'l' => Some(WinitKeyCode::KeyL),
        'm' => Some(WinitKeyCode::KeyM),
        'n' => Some(WinitKeyCode::KeyN),
        'o' => Some(WinitKeyCode::KeyO),
        'p' => Some(WinitKeyCode::KeyP),
        'q' => Some(WinitKeyCode::KeyQ),
        'r' => Some(WinitKeyCode::KeyR),
        's' => Some(WinitKeyCode::KeyS),
        't' => Some(WinitKeyCode::KeyT),
        'u' => Some(WinitKeyCode::KeyU),
        'v' => Some(WinitKeyCode::KeyV),
        'w' => Some(WinitKeyCode::KeyW),
        'x' => Some(WinitKeyCode::KeyX),
        'y' => Some(WinitKeyCode::KeyY),
        'z' => Some(WinitKeyCode::KeyZ),
        '0' => Some(WinitKeyCode::Digit0),
        '1' => Some(WinitKeyCode::Digit1),
        '2' => Some(WinitKeyCode::Digit2),
        '3' => Some(WinitKeyCode::Digit3),
        '4' => Some(WinitKeyCode::Digit4),
        '5' => Some(WinitKeyCode::Digit5),
        '6' => Some(WinitKeyCode::Digit6),
        '7' => Some(WinitKeyCode::Digit7),
        '8' => Some(WinitKeyCode::Digit8),
        '9' => Some(WinitKeyCode::Digit9),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mouse_button_variants() {
        assert_eq!(parse_mouse_button(None), MouseButton::Left);
        assert_eq!(parse_mouse_button(Some("left")), MouseButton::Left);
        assert_eq!(parse_mouse_button(Some("right")), MouseButton::Right);
        assert_eq!(parse_mouse_button(Some("middle")), MouseButton::Middle);
        assert_eq!(parse_mouse_button(Some("unknown")), MouseButton::Left);
    }

    #[test]
    fn test_parse_key_spec_named_and_char() {
        let (esc, txt, wk) = parse_key_spec("Escape").expect("Escape valid");
        assert_eq!(esc, KeyCode::Escape);
        assert_eq!(txt, None);
        assert_eq!(wk, Some(WinitKeyCode::Escape));

        let (ch, c_txt, c_wk) = parse_key_spec("z").expect("char z valid");
        assert_eq!(ch, KeyCode::Character('z'));
        assert_eq!(c_txt, Some('z'));
        assert_eq!(c_wk, Some(WinitKeyCode::KeyZ));

        assert!(parse_key_spec("").is_none());
        assert!(parse_key_spec("InvalidMultiCharKey").is_none());
    }

    #[test]
    fn test_parse_winit_key_code_dom_and_short_forms() {
        assert_eq!(parse_winit_key_code("KeyF"), Some(WinitKeyCode::KeyF));
        assert_eq!(parse_winit_key_code("f"), Some(WinitKeyCode::KeyF));
        assert_eq!(parse_winit_key_code("Digit7"), Some(WinitKeyCode::Digit7));
        assert_eq!(
            parse_winit_key_code("ShiftLeft"),
            Some(WinitKeyCode::ShiftLeft)
        );
        assert_eq!(parse_winit_key_code("Key123"), None);
        assert_eq!(parse_winit_key_code("DigitX"), None);
    }

    #[test]
    fn test_resolve_click_target_supports_top_level_and_wrapped_target() {
        use crate::host::*;
        use irisui::workbench::{UiInspectionSummary, UiTreeDump};

        struct ClickStub;
        impl McpHost for ClickStub {
            fn health_snapshot(&self) -> McpHealthSnapshot {
                unreachable!()
            }
            fn ui_inspection_summary(&self) -> UiInspectionSummary {
                unreachable!()
            }
            fn inspect_ui_nodes(&self, _: Option<u64>, _: Option<&str>, _: bool) -> UiTreeDump {
                unreachable!()
            }
            fn resolve_tag_rect(&self, _: u64) -> Option<irisui::core::Rect> {
                Some(irisui::core::Rect::new(10.0, 20.0, 40.0, 10.0))
            }
            fn resolve_widget_rect(&self, name: &str, _: usize) -> Option<irisui::core::Rect> {
                (name == "Hierarchy").then(|| irisui::core::Rect::new(100.0, 200.0, 80.0, 20.0))
            }
            fn floating_windows(&self) -> Vec<crate::McpFloatingWindow> {
                Vec::new()
            }
            fn logical_screen_size(&self) -> Option<[f32; 2]> {
                None
            }
            fn dispatch_ui_event(&mut self, _: &irisui::core::UiEvent) -> bool {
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
            fn inject_game_input(
                &mut self,
                _: &crate::McpGameInputCommand,
            ) -> Result<Value, String> {
                unreachable!()
            }
            fn run_project_export(
                &mut self,
                _: &crate::McpExportRequestSpec,
            ) -> Result<Value, String> {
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
            fn list_project_assets(
                &self,
                _: Option<&str>,
                _: Option<&str>,
            ) -> Result<Value, String> {
                unreachable!()
            }
            fn spawn_asset_at(
                &mut self,
                _: &str,
                _: [f32; 3],
                _: Option<&str>,
            ) -> Result<McpSpawnResult, String> {
                unreachable!()
            }
        }

        let host = ClickStub;
        assert_eq!(
            resolve_click_target(&host, &serde_json::json!({ "point": [12.0, 34.0] })),
            Ok(Point::new(12.0, 34.0))
        );
        assert_eq!(
            resolve_click_target(&host, &serde_json::json!({ "target": [12.0, 34.0] })),
            Ok(Point::new(12.0, 34.0))
        );
        assert_eq!(
            resolve_click_target(&host, &serde_json::json!({ "target": "Hierarchy" })),
            Ok(Point::new(140.0, 210.0))
        );
        assert_eq!(
            resolve_click_target(
                &host,
                &serde_json::json!({ "target": { "point": [5.0, 6.0] } })
            ),
            Ok(Point::new(5.0, 6.0))
        );
        assert!(resolve_click_target(&host, &serde_json::json!({})).is_err());
    }
}