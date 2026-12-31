// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Top Menubar Section Builders
//!
//! Constructs the six top-level dropdown menus (`File`, `Edit`, `View`, `Entity`,
//! `Window`, `Help`) using pure declarative [`MenuSectionDescriptor`] chains with
//! atlas SVG icons and strongly-typed [`EngineUiAction`] commands.

use super::bar::{ABOUT_MODAL_TAG, TopMenuBarState};
use crate::ui::UiElementType;
use crate::ui::iris_bridge::export_modal::EXPORT_MODAL_TAG;
use crate::ui::iris_bridge::icons::{
    ICON_BLOCK, ICON_BROOM, ICON_BUTTON, ICON_CAPSULE, ICON_CUBE, ICON_FILE_NEW, ICON_FLASK,
    ICON_FOLDER, ICON_FOLDER_OPEN, ICON_HELP, ICON_IMAGE, ICON_INFO_PANEL, ICON_KEYBOARD,
    ICON_LINK, ICON_PACKAGE, ICON_POWER, ICON_REDO, ICON_REFRESH, ICON_RUNNER, ICON_SAVE,
    ICON_SET_SQUARE, ICON_SLIDERS, ICON_SPHERE, ICON_TEXT, ICON_TORUS, ICON_TRASH, ICON_UNDO,
    ICON_WARNING,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_editor::recent_scenes::RecentSceneEntry;
use ae_plugin_api::Shape;
use ae_renderer::graphics_settings::PbrDebugView;
use irisui::prelude::{UiIcon, UiTag};
use irisui::workbench::{MenuItemDescriptor, MenuSectionDescriptor};

/// Sidebar tab index for the `Keymap` section in both 2D and 3D Preferences layouts.
const PREFERENCES_KEYMAP_TAB: u8 = 4;

/// Minimum supported editor UI scale percentage.
const MIN_UI_SCALE_PCT: u32 = 60;

/// Maximum supported editor UI scale percentage.
const MAX_UI_SCALE_PCT: u32 = 200;

/// Discrete UI scale step in percentage points for menubar zoom commands.
const UI_SCALE_STEP_PCT: u32 = 10;

/// Public repository README URL launched by `Help -> Documentation`.
const DOCUMENTATION_URL: &str = "https://github.com/AethelisDEV/aeon-engine#readme";

/// Public issue tracker URL launched by `Help -> Report Issue`.
const ISSUE_TRACKER_URL: &str = "https://github.com/AethelisDEV/aeon-engine/issues";

/// Semantic panel entries paired with their menu labels (matches [`super::bar::VIEW_PANEL_IDS`]).
const VIEW_PANELS: [(PanelId, &str); 9] = [
    (PanelId::Hierarchy, "Hierarchy"),
    (PanelId::Inspector, "Inspector"),
    (PanelId::Assets, "Asset Browser"),
    (PanelId::Console, "Console"),
    (PanelId::MaterialEditor, "Material Editor"),
    (PanelId::AnimationTimeline, "Timeline"),
    (PanelId::Animator, "Animator"),
    (PanelId::Stats, "Statistics"),
    (PanelId::UiDesigner, "UI Designer"),
];

fn recent_scene_submenu_items(
    recent_scenes: &[RecentSceneEntry],
) -> Vec<MenuItemDescriptor<EngineUiAction>> {
    if recent_scenes.is_empty() {
        return vec![MenuItemDescriptor::disabled(
            None,
            "No Recent Scenes",
            None::<&str>,
        )];
    }
    recent_scenes
        .iter()
        .map(|entry| {
            if entry.exists {
                MenuItemDescriptor::command_full(
                    UiIcon::Atlas(ICON_FOLDER_OPEN),
                    &entry.menu_label,
                    None::<&str>,
                    EngineUiAction::LoadSceneFromPath(entry.path.clone()),
                )
            } else {
                MenuItemDescriptor::disabled(
                    Some(UiIcon::Atlas(ICON_WARNING)),
                    &entry.menu_label,
                    None::<&str>,
                )
            }
        })
        .chain([
            MenuItemDescriptor::separator(),
            MenuItemDescriptor::command_full(
                UiIcon::Atlas(ICON_TRASH),
                "Clear Recent Scenes",
                None::<&str>,
                EngineUiAction::ClearRecentScenes,
            ),
        ])
        .collect()
}

/// Constructs the declarative `File` menu section descriptor.
pub(super) fn file_menu_descriptor(
    recent_scenes: &[RecentSceneEntry],
) -> MenuSectionDescriptor<EngineUiAction> {
    MenuSectionDescriptor::titled("File")
        .with_disabled(
            Some(UiIcon::Atlas(ICON_FILE_NEW)),
            "New Project",
            Some("Ctrl N"),
        )
        .with_command_full(
            UiIcon::Atlas(ICON_FOLDER_OPEN),
            "Load Scene",
            Some("Ctrl O"),
            EngineUiAction::OpenLoadSceneDialog,
        )
        .with_item(MenuItemDescriptor::submenu_with_icon(
            Some(UiIcon::Atlas(ICON_FOLDER)),
            "Open Recent Scene",
            UiTag::from_str("File").child("Open Recent Scene"),
            recent_scene_submenu_items(recent_scenes),
        ))
        .with_command_with_icon(
            UiIcon::Atlas(ICON_CUBE),
            "Import Model...",
            EngineUiAction::OpenModelDialog,
        )
        .with_command_with_icon(
            UiIcon::Atlas(ICON_FOLDER),
            "Load Prefab...",
            EngineUiAction::OpenLoadPrefabDialog,
        )
        .with_separator()
        .with_command_full(
            UiIcon::Atlas(ICON_SAVE),
            "Save Scene",
            Some("Ctrl S"),
            EngineUiAction::SaveScene,
        )
        .with_command_full(
            UiIcon::Atlas(ICON_SAVE),
            "Save Scene As",
            Some("Ctrl Shift S"),
            EngineUiAction::OpenSaveSceneDialog,
        )
        .with_separator()
        .with_modal_trigger(
            Some(UiIcon::Atlas(ICON_PACKAGE)),
            "Export Project...",
            None::<&str>,
            EXPORT_MODAL_TAG,
        )
        .with_separator()
        .with_command_full(
            UiIcon::Atlas(ICON_POWER),
            "Exit",
            Some("Alt F4"),
            EngineUiAction::Exit,
        )
}

/// Constructs the declarative `Edit` menu section descriptor.
pub(super) fn edit_menu_descriptor(
    can_undo: bool,
    can_redo: bool,
    has_selection: bool,
) -> MenuSectionDescriptor<EngineUiAction> {
    attach_delete_action(
        attach_redo_action(
            attach_undo_action(MenuSectionDescriptor::titled("Edit"), can_undo),
            can_redo,
        )
        .with_separator(),
        has_selection,
    )
    .with_separator()
    .with_command_with_icon(
        UiIcon::Atlas(ICON_BROOM),
        "Garbage Collect",
        EngineUiAction::GarbageCollect,
    )
    .with_separator()
    .with_command_full(
        UiIcon::Atlas(ICON_SLIDERS),
        "Preferences...",
        Some("Ctrl ,"),
        EngineUiAction::OpenPreferences,
    )
}

/// Constructs the declarative `View` menu containing viewport overlays, camera/gizmo toggles,
/// and UI zoom controls (panel visibility toggles live exclusively under `Window`).
pub(super) fn view_menu_descriptor(
    state: TopMenuBarState<'_>,
) -> MenuSectionDescriptor<EngineUiAction> {
    attach_ui_scale_items(
        attach_mode_view_items(
            MenuSectionDescriptor::titled("View")
                .with_toggle_check(
                    "Show Grid",
                    state.grid_enabled,
                    EngineUiAction::SetGridEnabled(!state.grid_enabled),
                )
                .with_toggle_check(
                    "Wireframe",
                    state.wireframe_enabled,
                    EngineUiAction::SetWireframe(!state.wireframe_enabled),
                )
                .with_toggle_check(
                    "Show All Colliders",
                    state.show_all_colliders,
                    EngineUiAction::SetShowAllColliders(!state.show_all_colliders),
                )
                .with_toggle_check(
                    "Live Editor Updates",
                    state.live_updates_enabled,
                    EngineUiAction::SetLiveEditorUpdates(!state.live_updates_enabled),
                )
                .with_separator(),
            state,
        )
        .with_separator(),
        state.ui_scale_percent,
    )
}

/// Constructs the mode-aware declarative `Entity` menu for spawning primitives and UI widgets.
pub(super) fn entity_menu_descriptor(is_2d_mode: bool) -> MenuSectionDescriptor<EngineUiAction> {
    attach_ui_element_items(
        if is_2d_mode {
            MenuSectionDescriptor::titled("Entity")
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_IMAGE),
                    "Sprite",
                    EngineUiAction::SpawnDefaultSprite,
                )
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_RUNNER),
                    "Player Sprite",
                    EngineUiAction::SpawnPlayerSprite,
                )
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_PACKAGE),
                    "Empty 2D Object",
                    EngineUiAction::SpawnEmpty2D,
                )
        } else {
            MenuSectionDescriptor::titled("Entity")
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_CUBE),
                    "Cube",
                    EngineUiAction::SpawnShape(Shape::Cube),
                )
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_SPHERE),
                    "Sphere",
                    EngineUiAction::SpawnShape(Shape::Sphere),
                )
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_FLASK),
                    "Cylinder",
                    EngineUiAction::SpawnShape(Shape::Cylinder),
                )
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_CAPSULE),
                    "Capsule",
                    EngineUiAction::SpawnShape(Shape::Capsule),
                )
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_TORUS),
                    "Torus",
                    EngineUiAction::SpawnShape(Shape::Torus),
                )
                .with_command_with_icon(
                    UiIcon::Atlas(ICON_SET_SQUARE),
                    "Triangle",
                    EngineUiAction::SpawnShape(Shape::Triangle),
                )
        }
        .with_separator(),
    )
}

/// Constructs the declarative `Window` menu section descriptor owning all dock panel toggles.
pub(super) fn window_menu_descriptor(
    view_panel_mask: u64,
) -> MenuSectionDescriptor<EngineUiAction> {
    VIEW_PANELS
        .iter()
        .enumerate()
        .fold(
            MenuSectionDescriptor::titled("Window"),
            |menu, (idx, &(pid, label))| {
                menu.with_toggle_check(
                    label,
                    (view_panel_mask & (1u64 << idx)) != 0,
                    EngineUiAction::TogglePanel(pid),
                )
            },
        )
        .with_separator()
        .with_command_with_icon(
            UiIcon::Atlas(ICON_REFRESH),
            "Reset Layout to Default",
            EngineUiAction::ResetLayout,
        )
}

/// Constructs the declarative `Help` menu section descriptor.
pub(super) fn help_menu_descriptor() -> MenuSectionDescriptor<EngineUiAction> {
    MenuSectionDescriptor::titled("Help")
        .with_command_with_icon(
            UiIcon::Atlas(ICON_KEYBOARD),
            "Keyboard Shortcuts",
            EngineUiAction::OpenPreferencesTab(PREFERENCES_KEYMAP_TAB),
        )
        .with_separator()
        .with_command_with_icon(
            UiIcon::Atlas(ICON_LINK),
            "Documentation",
            EngineUiAction::OpenExternalUrl(DOCUMENTATION_URL),
        )
        .with_command_with_icon(
            UiIcon::Atlas(ICON_HELP),
            "Report Issue",
            EngineUiAction::OpenExternalUrl(ISSUE_TRACKER_URL),
        )
        .with_separator()
        .with_modal_trigger(
            Some(UiIcon::Atlas(ICON_INFO_PANEL)),
            "About Aeon Engine",
            Some("F1"),
            ABOUT_MODAL_TAG,
        )
}

fn attach_undo_action(
    menu: MenuSectionDescriptor<EngineUiAction>,
    can_undo: bool,
) -> MenuSectionDescriptor<EngineUiAction> {
    if can_undo {
        menu.with_command_full(
            UiIcon::Atlas(ICON_UNDO),
            "Undo",
            Some("Ctrl Z"),
            EngineUiAction::Undo,
        )
    } else {
        menu.with_disabled(Some(UiIcon::Atlas(ICON_UNDO)), "Undo", Some("Ctrl Z"))
    }
}

fn attach_redo_action(
    menu: MenuSectionDescriptor<EngineUiAction>,
    can_redo: bool,
) -> MenuSectionDescriptor<EngineUiAction> {
    if can_redo {
        menu.with_command_full(
            UiIcon::Atlas(ICON_REDO),
            "Redo",
            Some("Ctrl Y"),
            EngineUiAction::Redo,
        )
    } else {
        menu.with_disabled(Some(UiIcon::Atlas(ICON_REDO)), "Redo", Some("Ctrl Y"))
    }
}

fn attach_delete_action(
    menu: MenuSectionDescriptor<EngineUiAction>,
    has_selection: bool,
) -> MenuSectionDescriptor<EngineUiAction> {
    if has_selection {
        menu.with_command_full(
            UiIcon::Atlas(ICON_TRASH),
            "Delete Selected",
            Some("Del"),
            EngineUiAction::DeleteSelected,
        )
    } else {
        menu.with_disabled(
            Some(UiIcon::Atlas(ICON_TRASH)),
            "Delete Selected",
            Some("Del"),
        )
    }
}

fn attach_mode_view_items(
    menu: MenuSectionDescriptor<EngineUiAction>,
    state: TopMenuBarState<'_>,
) -> MenuSectionDescriptor<EngineUiAction> {
    if state.is_2d_mode {
        menu.with_toggle_check(
            "Local Gizmo Space",
            state.is_local_gizmo_space,
            EngineUiAction::ToggleGizmoSpace,
        )
    } else {
        menu.with_toggle_check(
            "Orthographic Camera",
            state.is_orthographic,
            EngineUiAction::ToggleCameraProjection,
        )
        .with_toggle_check(
            "Local Gizmo Space",
            state.is_local_gizmo_space,
            EngineUiAction::ToggleGizmoSpace,
        )
        .with_toggle_check(
            "Lit Shading",
            state.is_lit_shading,
            EngineUiAction::SetPbrDebugView(PbrDebugView::Lit),
        )
    }
}

fn attach_ui_scale_items(
    menu: MenuSectionDescriptor<EngineUiAction>,
    scale_percent: u32,
) -> MenuSectionDescriptor<EngineUiAction> {
    attach_ui_scale_items_clamped(
        menu,
        scale_percent.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT),
    )
}

fn attach_ui_scale_items_clamped(
    menu: MenuSectionDescriptor<EngineUiAction>,
    clamped: u32,
) -> MenuSectionDescriptor<EngineUiAction> {
    attach_zoom_step(
        attach_zoom_step(
            menu,
            "Zoom In UI",
            Some("Ctrl +"),
            clamped < MAX_UI_SCALE_PCT,
            clamped
                .saturating_add(UI_SCALE_STEP_PCT)
                .min(MAX_UI_SCALE_PCT),
        ),
        "Zoom Out UI",
        Some("Ctrl -"),
        clamped > MIN_UI_SCALE_PCT,
        clamped
            .saturating_sub(UI_SCALE_STEP_PCT)
            .max(MIN_UI_SCALE_PCT),
    )
    .with_command_shortcut(
        "Reset UI Scale (100%)",
        "Ctrl 0",
        EngineUiAction::SetUiScale(1.0),
    )
}

fn attach_zoom_step(
    menu: MenuSectionDescriptor<EngineUiAction>,
    label: &str,
    shortcut: Option<&str>,
    enabled: bool,
    target_pct: u32,
) -> MenuSectionDescriptor<EngineUiAction> {
    if enabled {
        menu.with_command_shortcut(
            label,
            shortcut.unwrap_or_default(),
            EngineUiAction::SetUiScale(target_pct as f32 / 100.0),
        )
    } else {
        menu.with_disabled(None, label, shortcut)
    }
}

fn attach_ui_element_items(
    menu: MenuSectionDescriptor<EngineUiAction>,
) -> MenuSectionDescriptor<EngineUiAction> {
    menu.with_command_with_icon(
        UiIcon::Atlas(ICON_BLOCK),
        "UI Panel",
        EngineUiAction::SpawnUiElement(UiElementType::Panel),
    )
    .with_command_with_icon(
        UiIcon::Atlas(ICON_TEXT),
        "UI Text",
        EngineUiAction::SpawnUiElement(UiElementType::Text),
    )
    .with_command_with_icon(
        UiIcon::Atlas(ICON_BUTTON),
        "UI Button",
        EngineUiAction::SpawnUiElement(UiElementType::Button),
    )
    .with_command_with_icon(
        UiIcon::Atlas(ICON_IMAGE),
        "UI Image",
        EngineUiAction::SpawnUiElement(UiElementType::Image),
    )
}
