// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Top Menu Bar State, Chrome Assembly & About Modal
//!
//! Defines [`TopMenuBarState`], semantic chrome tags, the `About Aeon Engine` modal
//! descriptor, right-aligned Play/Pause/Step/Stop and window controls, and the top-level
//! [`build_top_menu_bar`] entrypoint backed by [`irisui::workbench::MenuBarDescriptor`].

use super::sections::{
    edit_menu_descriptor, entity_menu_descriptor, file_menu_descriptor, help_menu_descriptor,
    view_menu_descriptor, window_menu_descriptor,
};
use crate::ui::iris_bridge::icons::{
    ICON_CLOSE, ICON_INFO_PANEL, ICON_PAUSE, ICON_PLAY, ICON_STEP_FORWARD, ICON_STOP,
    ICON_WINDOW_MAXIMIZE, ICON_WINDOW_MINIMIZE,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::{EditorScriptingStatus, EngineUiAction};
use irisui::prelude::*;
use irisui::workbench::{MenuBarBrandingDescriptor, MenuBarDescriptor, WorkbenchUiScopeExt};

/// Height of the top menubar panel in logical pixels.
pub const MENUBAR_HEIGHT: f32 = 36.0;

/// Semantic tag emitted by the menubar minimize window control button.
pub const WINDOW_CONTROL_TAG_MINIMIZE: UiTag = UiTag::from_str("window.control.minimize");
/// Semantic tag emitted by the menubar maximize/restore window control button.
pub const WINDOW_CONTROL_TAG_MAXIMIZE: UiTag = UiTag::from_str("window.control.maximize");
/// Semantic tag emitted by the menubar close window control button.
pub const WINDOW_CONTROL_TAG_CLOSE: UiTag = UiTag::from_str("window.control.close");
/// Semantic modal tag reserved for the 'About Aeon Engine' informational dialog.
pub const ABOUT_MODAL_TAG: UiTag = UiTag::from_str("modal.about");

/// Default width of floating dropdown popup menus in logical pixels.
pub const DROPDOWN_WIDTH: f32 = 260.0;

/// Ordered panel identifiers matching bit indices in `view_panel_mask`.
pub const VIEW_PANEL_IDS: [PanelId; 9] = [
    PanelId::Hierarchy,
    PanelId::Inspector,
    PanelId::Assets,
    PanelId::Console,
    PanelId::MaterialEditor,
    PanelId::AnimationTimeline,
    PanelId::Animator,
    PanelId::Stats,
    PanelId::UiDesigner,
];

/// Snapshot of editor state rendered by [`build_top_menu_bar`].
///
/// Captures all boolean toggles, selection availability, mode context, and UI scale
/// needed to keep menubar checkmarks, enabled states, and mode-aware spawn lists
/// synchronized with authoritative engine state without mutating panel stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopMenuBarState<'a> {
    /// Active visibility bitmask corresponding to [`VIEW_PANEL_IDS`].
    pub view_panel_mask: u64,
    /// `true` when editor undo history is non-empty.
    pub can_undo: bool,
    /// `true` when editor redo history is non-empty.
    pub can_redo: bool,
    /// `true` when at least one entity is selected in the active scene.
    pub has_selection: bool,
    /// `true` during Edit mode; `false` during Play mode.
    pub is_editing: bool,
    /// `true` when the editor is operating in 2D mode.
    pub is_2d_mode: bool,
    /// `true` when the viewport infinite grid overlay is enabled.
    pub grid_enabled: bool,
    /// `true` when viewport wireframe overlay mode is enabled.
    pub wireframe_enabled: bool,
    /// `true` when all scene collider wireframes are visible in Edit mode.
    pub show_all_colliders: bool,
    /// `true` when hot-reload live editor updates are enabled.
    pub live_updates_enabled: bool,
    /// `true` when the active camera uses orthographic projection.
    pub is_orthographic: bool,
    /// `true` when transform gizmo handles use local entity space.
    pub is_local_gizmo_space: bool,
    /// `true` when standard lit PBR shading is active (no wireframe or debug buffer override).
    pub is_lit_shading: bool,
    /// Active editor UI scale expressed as integer percentage (`60..=200`).
    pub ui_scale_percent: u32,
    /// Live script compilation badge and Play pause/step indicator state.
    pub scripting_status: EditorScriptingStatus,
    /// Per-project recent scenes shown under `File -> Open Recent Scene`.
    pub recent_scenes: &'a [ae_editor::recent_scenes::RecentSceneEntry],
}

impl Default for TopMenuBarState<'_> {
    fn default() -> Self {
        Self {
            view_panel_mask: 0,
            can_undo: false,
            can_redo: false,
            has_selection: false,
            is_editing: false,
            is_2d_mode: false,
            grid_enabled: false,
            wireframe_enabled: false,
            show_all_colliders: false,
            live_updates_enabled: false,
            is_orthographic: false,
            is_local_gizmo_space: false,
            is_lit_shading: true,
            ui_scale_percent: 100,
            scripting_status: EditorScriptingStatus::default(),
            recent_scenes: &[],
        }
    }
}

/// Declaratively constructs and renders the top application menu bar into the provided [`UiScope`].
///
/// Directly emits strongly-typed [`EngineUiAction`] commands and opens declarative modals without
/// manual numeric tag dispatch tables.
pub fn build_top_menu_bar(
    scope: &mut UiScope<'_>,
    screen_width: f32,
    state: TopMenuBarState<'_>,
    action_bus: &mut irisui::workbench::ActionBus<EngineUiAction>,
) -> Option<UiTag> {
    (
        build_workbench_menubar_descriptor(state).render_into(scope, screen_width, action_bus),
        render_about_modal_if_active(scope),
    )
        .0
}

/// Returns the standardized declarative descriptor for the 'About Aeon Engine' informational card dialog.
#[must_use]
pub fn about_engine_descriptor() -> irisui::workbench::InfoCardDialogDescriptor<()> {
    irisui::workbench::InfoCardDialogDescriptor::new("About Aeon Engine")
        .with_icon(UiIcon::Atlas(ICON_INFO_PANEL))
        .with_app_name("Aeon Engine")
        .with_app_name_color(Color::rgba(0.0, 0.90, 1.0, 1.0))
        .with_version(concat!("v", env!("CARGO_PKG_VERSION")))
        .with_description("Modern Data-Oriented 3D Game Engine & Autonomous Iris IDE")
        .with_copyright("Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.")
        .with_link(
            "License, v. 2.0 (MPL-2.0). https://mozilla.org/MPL/2.0/",
            "https://mozilla.org/MPL/2.0/",
        )
        .with_footer_notice_colored(
            "This program comes with ABSOLUTELY NO WARRANTY.",
            Color::rgba(1.0, 0.40, 0.40, 1.0),
        )
        .with_close_label("Close")
        .with_size(480.0, 250.0)
}

/// Renders the informational 'About Aeon Engine' modal dialogue using [`WorkbenchUiScopeExt::info_modal_tagged_auto`].
pub fn render_about_modal_if_active(scope: &mut UiScope<'_>) {
    scope.info_modal_tagged_auto(ABOUT_MODAL_TAG.raw(), &about_engine_descriptor());
}

/// Constructs a strongly-typed [`MenuBarDescriptor`] representing the engine's application menu bar.
///
/// Organizes top-level actions into six distinct non-overlapping menus:
/// `File`, `Edit`, `View`, `Entity`, `Window`, and `Help`.
#[must_use]
pub fn build_workbench_menubar_descriptor(
    state: TopMenuBarState<'_>,
) -> MenuBarDescriptor<EngineUiAction> {
    attach_right_controls(
        MenuBarDescriptor::new()
            .with_height(MENUBAR_HEIGHT)
            .with_branding(MenuBarBrandingDescriptor::new(
                crate::ui::iris_bridge::icons::ICON_AEON_LOGO,
                Color::WHITE,
                28.0,
            ))
            .with_menu(file_menu_descriptor(state.recent_scenes))
            .with_menu(edit_menu_descriptor(
                state.can_undo,
                state.can_redo,
                state.has_selection,
            ))
            .with_menu(view_menu_descriptor(state))
            .with_menu(entity_menu_descriptor(state.is_2d_mode))
            .with_menu(window_menu_descriptor(state.view_panel_mask))
            .with_menu(help_menu_descriptor()),
        state.is_editing,
        state.scripting_status,
    )
}

/// Conditionally attaches the live background script compilation indicator badge.
fn attach_compile_badge(
    descriptor: MenuBarDescriptor<EngineUiAction>,
    is_compiling: bool,
) -> MenuBarDescriptor<EngineUiAction> {
    if is_compiling {
        descriptor.with_status_badge(
            "⟳ Compiling...",
            Color::rgba(0.14, 0.22, 0.36, 0.96),
            Color::hex("#67E8F9"),
        )
    } else {
        descriptor
    }
}

/// Attaches compilation badge, play/pause/step/stop toggles, and window controls to the menubar.
fn attach_right_controls(
    descriptor: MenuBarDescriptor<EngineUiAction>,
    is_editing: bool,
    scripting_status: EditorScriptingStatus,
) -> MenuBarDescriptor<EngineUiAction> {
    (if is_editing {
        attach_compile_badge(descriptor, scripting_status.is_script_compiling).with_command_button(
            Some(UiIcon::Atlas(ICON_PLAY)),
            "Play",
            Color::hex("#228b22"),
            Color::WHITE,
            EngineUiAction::ChangeMode(ae_core::modules::EngineMode::Play),
        )
    } else if scripting_status.is_play_paused {
        attach_compile_badge(descriptor, scripting_status.is_script_compiling)
            .with_command_button(
                Some(UiIcon::Atlas(ICON_PLAY)),
                "Resume",
                Color::hex("#228b22"),
                Color::WHITE,
                EngineUiAction::SetPlayPaused(false),
            )
            .with_command_button(
                Some(UiIcon::Atlas(ICON_STEP_FORWARD)),
                "Step",
                Color::hex("#2563EB"),
                Color::WHITE,
                EngineUiAction::StepPlayFrame,
            )
            .with_command_button(
                Some(UiIcon::Atlas(ICON_STOP)),
                "Stop",
                Color::hex("#dc2626"),
                Color::WHITE,
                EngineUiAction::ChangeMode(ae_core::modules::EngineMode::Edit),
            )
    } else {
        attach_compile_badge(descriptor, scripting_status.is_script_compiling)
            .with_command_button(
                Some(UiIcon::Atlas(ICON_PAUSE)),
                "Pause",
                Color::hex("#D97706"),
                Color::WHITE,
                EngineUiAction::SetPlayPaused(true),
            )
            .with_command_button(
                Some(UiIcon::Atlas(ICON_STOP)),
                "Stop",
                Color::hex("#dc2626"),
                Color::WHITE,
                EngineUiAction::ChangeMode(ae_core::modules::EngineMode::Edit),
            )
    })
    .with_window_control(
        Some(UiIcon::Atlas(ICON_WINDOW_MINIMIZE)),
        "",
        false,
        WINDOW_CONTROL_TAG_MINIMIZE,
    )
    .with_window_control(
        Some(UiIcon::Atlas(ICON_WINDOW_MAXIMIZE)),
        "",
        false,
        WINDOW_CONTROL_TAG_MAXIMIZE,
    )
    .with_window_control(
        Some(UiIcon::Atlas(ICON_CLOSE)),
        "",
        true,
        WINDOW_CONTROL_TAG_CLOSE,
    )
}
