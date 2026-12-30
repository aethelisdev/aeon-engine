// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::editor_state::EditorState;
use ae_core::modules::EngineMode;
use ae_input::{InputManager, KeyCode, MouseButton};

/// Output signals produced by editor keyboard shortcut evaluation.
#[derive(Debug, Default)]
pub struct ShortcutResult {
    /// Signal to trigger undo.
    pub trigger_undo: bool,
    /// Signal to trigger redo.
    pub trigger_redo: bool,
    /// Signal to open the scene load file dialog (Ctrl+O).
    pub trigger_open_scene_dialog: bool,
    /// Signal to save the scene (Ctrl+S).
    pub trigger_save_scene: bool,
    /// Signal to save the scene as a new file (Ctrl+Shift+S).
    pub trigger_save_scene_as: bool,
    /// Signal to focus the camera on the selected entity (F).
    pub trigger_focus_selected: bool,
    /// Updated gizmo mode if Q/W/E/R keys were pressed in Edit mode.
    pub new_gizmo_mode: Option<ae_gizmos::GizmoMode>,
}

/// Evaluates all keyboard shortcuts (Ctrl+C, Ctrl+V, Ctrl+O, Ctrl+S, Ctrl+Shift+S, F2, Ctrl+Z, Ctrl+Y, Ctrl+D, Delete, Q/W/E/R/F).
///
/// Directly dispatches ECS & editor actions (copy/paste, delete, duplicate, rename)
/// and returns a `ShortcutResult` for engine-level signals (undo/redo, open scene, save scene, camera focus).
pub fn process_shortcuts(
    input: &InputManager,
    world: &mut ae_ecs::World,
    editor: &mut EditorState,
    engine_mode: EngineMode,
) -> ShortcutResult {
    let mut result = ShortcutResult::default();
    editor.focus_rename = false;

    let ctrl = input.is_ctrl_pressed();
    let shift = input.is_shift_pressed();

    // --- CTRL SHORTCUTS ---
    if ctrl {
        // Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y
        if input.is_key_just_pressed(KeyCode::KeyZ) {
            if shift {
                result.trigger_redo = true;
            } else {
                result.trigger_undo = true;
            }
        }
        if input.is_key_just_pressed(KeyCode::KeyY) {
            result.trigger_redo = true;
        }

        // Ctrl+S (Save Scene) / Ctrl+Shift+S (Save Scene As)
        if input.is_key_just_pressed(KeyCode::KeyS) {
            if shift {
                result.trigger_save_scene_as = true;
            } else {
                result.trigger_save_scene = true;
            }
        }

        // Ctrl+C (Copy Selected)
        if input.is_key_just_pressed(KeyCode::KeyC) {
            crate::clipboard::copy_selected(world, editor);
        }

        // Ctrl+V (Paste Clipboard)
        if input.is_key_just_pressed(KeyCode::KeyV) {
            crate::clipboard::paste_clipboard(world, editor);
        }

        // Ctrl+D (Duplicate Selected)
        if input.is_key_just_pressed(KeyCode::KeyD) {
            crate::actions::duplicate_selected(world, editor);
        }

        // Ctrl+O (Open Scene Dialog)
        if input.is_key_just_pressed(KeyCode::KeyO) {
            result.trigger_open_scene_dialog = true;
        }
    }

    // --- F2 SHORTCUT (Rename Selected) ---
    if input.is_key_just_pressed(KeyCode::F2) {
        crate::clipboard::rename_selected(editor);
    }

    // --- DELETE SHORTCUT ---
    if !editor.line_edit_active && input.is_key_just_pressed(KeyCode::Delete) {
        crate::actions::delete_selected(world, editor);
    }

    // --- EDIT MODE TRANSFORM SHORTCUTS (H, Q, W, E, R, F) ---
    // Suppress gizmo mode shortcuts while dragging camera look/pan or active gizmos.
    if engine_mode == EngineMode::Edit
        && !input.is_mouse_button_pressed(MouseButton::Right)
        && !input.is_mouse_button_pressed(MouseButton::Middle)
        && !editor.gizmo_dragging
    {
        if input.is_key_just_pressed(KeyCode::KeyH) {
            result.new_gizmo_mode = Some(ae_gizmos::GizmoMode::Pan);
        }
        if input.is_key_just_pressed(KeyCode::KeyQ) {
            result.new_gizmo_mode = Some(if editor.is_2d {
                ae_gizmos::GizmoMode::Pan
            } else {
                ae_gizmos::GizmoMode::Select
            });
        }
        if input.is_key_just_pressed(KeyCode::KeyW) {
            result.new_gizmo_mode = Some(ae_gizmos::GizmoMode::Translate);
        }
        if input.is_key_just_pressed(KeyCode::KeyE) {
            result.new_gizmo_mode = Some(ae_gizmos::GizmoMode::Rotate);
        }
        if input.is_key_just_pressed(KeyCode::KeyR) {
            result.new_gizmo_mode = Some(ae_gizmos::GizmoMode::Scale);
        }
        if input.is_key_just_pressed(KeyCode::KeyF) {
            result.trigger_focus_selected = true;
        }
    }

    // Snapping state sync across all snap activation modes
    editor.snapping.current_enabled = match editor.snapping.mode {
        crate::snapping::SnapMode::Toggle => !ctrl,
        crate::snapping::SnapMode::Hold | crate::snapping::SnapMode::Off => ctrl,
    };

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shortcuts_map_hand_pan_in_2d_and_suppress_during_middle_drag() {
        let mut world = ae_ecs::World::new();
        let mut editor = EditorState {
            is_2d: true,
            ..EditorState::default()
        };
        let mut input = InputManager::new();
        input.process_key_event(KeyCode::KeyQ, ae_input::ElementState::Pressed);
        let res_2d = process_shortcuts(&input, &mut world, &mut editor, EngineMode::Edit);
        assert_eq!(res_2d.new_gizmo_mode, Some(ae_gizmos::GizmoMode::Pan));

        editor.is_2d = false;
        let mut input_3d = InputManager::new();
        input_3d.process_key_event(KeyCode::KeyQ, ae_input::ElementState::Pressed);
        assert_eq!(
            process_shortcuts(&input_3d, &mut world, &mut editor, EngineMode::Edit).new_gizmo_mode,
            Some(ae_gizmos::GizmoMode::Select)
        );

        let mut input_h = InputManager::new();
        input_h.process_key_event(KeyCode::KeyH, ae_input::ElementState::Pressed);
        assert_eq!(
            process_shortcuts(&input_h, &mut world, &mut editor, EngineMode::Edit).new_gizmo_mode,
            Some(ae_gizmos::GizmoMode::Pan)
        );

        // Middle mouse drag suppresses gizmo tool switches.
        input_h.process_mouse_button_event(MouseButton::Middle, ae_input::ElementState::Pressed);
        assert_eq!(
            process_shortcuts(&input_h, &mut world, &mut editor, EngineMode::Edit).new_gizmo_mode,
            None
        );
    }
}
