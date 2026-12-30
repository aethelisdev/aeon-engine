// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Keymap Preferences Tab
//!
//! Renders categorized hotkey cheat-sheets and keyboard shortcuts for viewport navigation,
//! transform gizmos, and scene operations declaratively using [`UiScope`].

use crate::ui::iris_bridge::icons::{ICON_GAMEPAD, ICON_SET_SQUARE, ICON_SPARKLE, ICON_WINDOW};
use irisui::prelude::*;

struct KeymapGroup {
    icon: [f32; 4],
    title: &'static str,
    shortcuts: &'static [(&'static str, &'static str, &'static str)],
}

const KEYMAP_GROUPS: [KeymapGroup; 4] = [
    KeymapGroup {
        icon: ICON_GAMEPAD,
        title: "Viewport Navigation",
        shortcuts: &[
            (
                "Fly Navigation",
                "RMB + WASD",
                "Fly through 3D viewport (Q/E for vertical descent/ascent).",
            ),
            (
                "Camera Boost",
                "Shift",
                "Accelerate fly camera translation speed.",
            ),
            (
                "Orbit View",
                "Alt + LMB",
                "Orbit around cursor target or selected entity.",
            ),
            (
                "Pan View",
                "MMB",
                "Translate camera horizontally/vertically in viewport plane.",
            ),
            (
                "Focus Selected",
                "F",
                "Frame and center camera view on selected entity.",
            ),
        ],
    },
    KeymapGroup {
        icon: ICON_SET_SQUARE,
        title: "Transform Gizmos",
        shortcuts: &[
            (
                "Hand / Pan Tool",
                "H",
                "Activate Hand pan mode (LMB drags viewport parallel to camera plane).",
            ),
            (
                "Select Mode",
                "Q",
                "Activate entity box selection cursor mode.",
            ),
            ("Translate Mode", "W", "Activate 3D axis translation gizmo."),
            ("Rotate Mode", "E", "Activate 3D rotation ring gizmo."),
            (
                "Scale Mode",
                "R",
                "Activate 3D uniform and per-axis scale gizmo.",
            ),
        ],
    },
    KeymapGroup {
        icon: ICON_SPARKLE,
        title: "Scene Editing & History",
        shortcuts: &[
            ("Undo", "Ctrl + Z", "Revert last scene or transform action."),
            (
                "Redo",
                "Ctrl + Y / Ctrl + Shift + Z",
                "Re-apply previously reverted action.",
            ),
            (
                "Save Scene",
                "Ctrl + S",
                "Save active scene hierarchy to disk.",
            ),
            (
                "Delete Entity",
                "Delete",
                "Remove selected entity from active ECS world.",
            ),
            (
                "Rename Entity",
                "F2",
                "Focus inline name text edit in Hierarchy panel.",
            ),
            (
                "Duplicate Entity",
                "Ctrl + D",
                "Clone selected entity with its components and transforms.",
            ),
        ],
    },
    KeymapGroup {
        icon: ICON_WINDOW,
        title: "Workspace & View Toggles",
        shortcuts: &[
            (
                "Toggle Preferences",
                "Ctrl + ,",
                "Open or dismiss the Preferences dialog.",
            ),
            (
                "2D / 3D Mode",
                "2 / 3",
                "Switch viewport between 2D ortho and 3D perspective.",
            ),
            (
                "Toggle Wireframe",
                "Shift + W",
                "Overlay geometric wireframe lines on 3D meshes.",
            ),
            (
                "Toggle Grid",
                "Shift + G",
                "Show or hide viewport coordinate ground plane grid.",
            ),
        ],
    },
];

const KEYMAP_GROUPS_2D: [KeymapGroup; 4] = [
    KeymapGroup {
        icon: ICON_GAMEPAD,
        title: "2D Viewport Navigation",
        shortcuts: &[
            (
                "Pan View",
                "Q / H + LMB, MMB, or RMB Drag",
                "Translate 2D orthographic camera horizontally and vertically.",
            ),
            (
                "Zoom View",
                "Scroll Wheel",
                "Zoom 2D orthographic viewport scale in or out.",
            ),
            (
                "Focus Selected",
                "F",
                "Center 2D viewport camera on the selected entity.",
            ),
        ],
    },
    KeymapGroup {
        icon: ICON_SET_SQUARE,
        title: "2D Transform Gizmos",
        shortcuts: &[
            (
                "Hand / Pan Tool",
                "Q / H",
                "Switch to Hand pan tool (LMB drag pans the 2D camera).",
            ),
            (
                "Translate Mode",
                "W",
                "Activate 2D X/Y axis and XY plane translation gizmo.",
            ),
            ("Rotate Mode", "E", "Activate 2D Z-ring rotation gizmo."),
            (
                "Scale Mode",
                "R",
                "Activate 2D X/Y per-axis and uniform scale gizmo.",
            ),
        ],
    },
    KeymapGroup {
        icon: ICON_SPARKLE,
        title: "Scene Editing & History",
        shortcuts: &[
            ("Undo", "Ctrl + Z", "Revert last scene or transform action."),
            (
                "Redo",
                "Ctrl + Y / Ctrl + Shift + Z",
                "Re-apply previously reverted action.",
            ),
            (
                "Save Scene",
                "Ctrl + S",
                "Save active scene hierarchy to disk.",
            ),
            (
                "Delete Entity",
                "Delete",
                "Remove selected entity from active ECS world.",
            ),
            (
                "Rename Entity",
                "F2",
                "Focus inline name text edit in Hierarchy panel.",
            ),
            (
                "Duplicate Entity",
                "Ctrl + D",
                "Clone selected entity with its components and transforms.",
            ),
        ],
    },
    KeymapGroup {
        icon: ICON_WINDOW,
        title: "Workspace & View Toggles",
        shortcuts: &[
            (
                "Toggle Preferences",
                "Ctrl + ,",
                "Open or dismiss the Preferences dialog.",
            ),
            (
                "Toggle Grid",
                "Shift + G",
                "Show or hide the 2D XY viewport grid.",
            ),
        ],
    },
];

/// Builds the Keymap preferences tab content declaratively for either 2D or 3D editor mode.
pub fn build_keymap_tab_for_mode(scope: &mut UiScope<'_>, is_2d_mode: bool) {
    scope.section_heading(
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_KEYBOARD)),
        "Keymap & Shortcuts",
        if is_2d_mode {
            "Essential keyboard shortcuts, 2D gizmo hotkeys, and viewport navigation gestures."
        } else {
            "Essential keyboard shortcuts, transform hotkeys, and viewport navigation gestures."
        },
    );

    for group in if is_2d_mode {
        &KEYMAP_GROUPS_2D[..]
    } else {
        &KEYMAP_GROUPS[..]
    } {
        render_keymap_group(scope, group);
    }
}

/// Builds the Keymap preferences tab content declaratively using [`UiScope`].
pub fn build_keymap_tab(scope: &mut UiScope<'_>) {
    build_keymap_tab_for_mode(scope, false);
}

fn render_keymap_group(scope: &mut UiScope<'_>, group: &KeymapGroup) {
    scope.container_named(
        "KeymapGroupCard",
        Style::new()
            .flex_col()
            .background(scope.theme().card_bg)
            .border(1.0, scope.theme().card_border)
            .border_radius(6.0)
            .padding_insets(Insets::new(10.0, 12.0, 10.0, 12.0))
            .margin_insets(Insets::new(0.0, 0.0, 10.0, 0.0)),
        |card| {
            card.container(
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .gap(6.0)
                    .margin_insets(Insets::new(0.0, 0.0, 6.0, 0.0)),
                |hdr| {
                    hdr.icon(group.icon, Color::rgba(0.82, 0.86, 0.94, 1.0), 14.0);
                    hdr.label_styled_passive(
                        "KeymapGroupTitle",
                        group.title,
                        12.5,
                        Color::rgba(1.0, 1.0, 1.0, 1.0),
                        TextAlign::Left,
                        Style::new(),
                    );
                },
            );
            for &(name, hotkey, note) in group.shortcuts {
                card.titled_badge_row(name, note, hotkey, Color::rgba(0.0, 0.90, 1.0, 1.0));
            }
        },
    );
}
