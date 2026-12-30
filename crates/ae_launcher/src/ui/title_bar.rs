// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Launcher Custom Frameless Title Bar
//!
//! Renders the 32-pixel Aeon Hub window chrome bar using pure declarative [`UiScope`]
//! primitives, matching the engine editor's dark aesthetic and exposing Minimize,
//! Maximize/Restore, and Close semantic actions with geometric vector glyphs that do not
//! depend on platform font coverage.

use irisui::prelude::*;

use crate::icons::ICON_AEON_LOGO;
use crate::ui::types::{LauncherAction, LauncherUiState};

/// Fixed height of the custom frameless title bar in logical pixels.
pub const LAUNCHER_TITLE_BAR_HEIGHT: f32 = 32.0;

/// Width of each window caption control button in logical pixels.
const WINDOW_CTRL_WIDTH: f32 = 38.0;

/// Semantic tag assigned to the window minimize button.
pub const TAG_WINDOW_MINIMIZE: u64 = 0xF001;

/// Semantic tag assigned to the window maximize/restore toggle button.
pub const TAG_WINDOW_MAXIMIZE: u64 = 0xF002;

/// Semantic tag assigned to the window close button.
pub const TAG_WINDOW_CLOSE: u64 = 0xF003;

/// Builds the custom frameless title bar into the declarative [`UiScope`].
///
/// Renders the brand icon, `"Aeon Engine Hub"` title, version pill, and right-aligned
/// Minimize, Maximize/Restore, and Close window controls above a 1-pixel bottom hairline divider.
pub fn build_title_bar(scope: &mut UiScope<'_>, state: &LauncherUiState) -> Option<LauncherAction> {
    scope.container_named(
        "LauncherTitleBarWrapper",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
            .height(LAUNCHER_TITLE_BAR_HEIGHT),
        |wrapper| {
            wrapper.container_named(
                "LauncherTitleBar",
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .justify_content(JustifyContent::SpaceBetween)
                    .height(LAUNCHER_TITLE_BAR_HEIGHT - 1.0)
                    .background(Color::hex("#0b0d12")),
                |bar| {
                    render_title_bar_identity(bar);
                    render_window_controls(bar, state.is_maximized);
                },
            );
            wrapper.container_named(
                "TitleBarBottomDivider",
                Style::new().height(1.0).background(Color::hex("#1e222d")),
                |_| {},
            );
        },
    );

    eval_title_bar_action(scope)
}

/// Evaluates clicks on the Minimize, Maximize/Restore, and Close title bar buttons.
pub fn eval_title_bar_action(scope: &mut UiScope<'_>) -> Option<LauncherAction> {
    scope
        .map_tag_clicked(TAG_WINDOW_MINIMIZE, || LauncherAction::MinimizeWindow)
        .or_else(|| {
            scope.map_tag_clicked(TAG_WINDOW_MAXIMIZE, || LauncherAction::ToggleMaximizeWindow)
        })
        .or_else(|| scope.map_tag_clicked(TAG_WINDOW_CLOSE, || LauncherAction::CloseWindow))
}

/// Renders the left-side Aeon icon, hub title, and version badge.
fn render_title_bar_identity(scope: &mut UiScope<'_>) {
    scope.container_named(
        "TitleBarIdentity",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .gap(8.0)
            .padding_insets(Insets::new(0.0, 0.0, 0.0, 12.0)),
        |id| {
            id.icon_named("TitleBarLogo", ICON_AEON_LOGO, Color::WHITE, 16.0);
            id.label_styled_passive(
                "TitleBarText",
                "Aeon Engine Hub",
                11.5,
                Color::hex("#d8deeb"),
                TextAlign::Left,
                Style::new().width(104.0).height(16.0),
            );
            id.container_named(
                "TitleBarVersionPill",
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .justify_content(JustifyContent::Center)
                    .height(16.0)
                    .padding_insets(Insets::new(0.0, 6.0, 0.0, 6.0))
                    .background(Color::hex("#161a24"))
                    .border(1.0, Color::hex("#252b3b"))
                    .border_radius(3.0),
                |pill| {
                    pill.label_styled_passive(
                        "TitleBarVersionText",
                        concat!("v", env!("CARGO_PKG_VERSION")),
                        9.5,
                        Color::hex("#8a92a6"),
                        TextAlign::Center,
                        Style::new().width(42.0).height(12.0),
                    );
                },
            );
        },
    );
}

/// Renders the right-aligned window caption control buttons.
fn render_window_controls(scope: &mut UiScope<'_>, is_maximized: bool) {
    scope.container_named(
        "TitleBarControls",
        Style::new().flex_row().align_items(AlignItems::Center),
        |controls| {
            controls.container_tagged(
                "WindowMinimizeButton",
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .justify_content(JustifyContent::Center)
                    .width(WINDOW_CTRL_WIDTH)
                    .height(LAUNCHER_TITLE_BAR_HEIGHT - 1.0)
                    .background(Color::TRANSPARENT)
                    .hover_background(Color::hex("#1f2430")),
                WidgetRole::Button,
                TAG_WINDOW_MINIMIZE,
                |btn| {
                    btn.container_named(
                        "MinimizeGlyph",
                        Style::new()
                            .width(10.0)
                            .height(1.5)
                            .background(Color::hex("#b8c0d4")),
                        |_| {},
                    );
                },
            );

            controls.container_tagged(
                "WindowMaximizeButton",
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .justify_content(JustifyContent::Center)
                    .width(WINDOW_CTRL_WIDTH)
                    .height(LAUNCHER_TITLE_BAR_HEIGHT - 1.0)
                    .background(Color::TRANSPARENT)
                    .hover_background(Color::hex("#1f2430")),
                WidgetRole::Button,
                TAG_WINDOW_MAXIMIZE,
                |btn| {
                    if is_maximized {
                        btn.container_named(
                            "RestoreGlyph",
                            Style::new()
                                .width(9.0)
                                .height(9.0)
                                .border(1.25, Color::hex("#b8c0d4"))
                                .background(Color::hex("#252b3b")),
                            |_| {},
                        );
                    } else {
                        btn.container_named(
                            "MaximizeGlyph",
                            Style::new()
                                .width(9.0)
                                .height(9.0)
                                .border(1.25, Color::hex("#b8c0d4")),
                            |_| {},
                        );
                    }
                },
            );

            controls.container_tagged(
                "WindowCloseButton",
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .justify_content(JustifyContent::Center)
                    .width(WINDOW_CTRL_WIDTH)
                    .height(LAUNCHER_TITLE_BAR_HEIGHT - 1.0)
                    .background(Color::TRANSPARENT)
                    .hover_background(Color::hex("#e81123")),
                WidgetRole::Button,
                TAG_WINDOW_CLOSE,
                |btn| {
                    btn.label_styled_passive(
                        "CloseGlyph",
                        "×",
                        15.0,
                        Color::hex("#d8deeb"),
                        TextAlign::Center,
                        Style::new().width(16.0).height(18.0),
                    );
                },
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_title_bar_renders_controls_and_dispatches_actions() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let state = LauncherUiState::default();

        assert_eq!(
            build_title_bar(&mut UiScope::new(&mut tree, root), &state),
            None
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("TitleBarLogo")
                    && n.texture_uv == Some(ICON_AEON_LOGO)
                    && n.texture_tint == Some(Color::WHITE))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("WindowMinimizeButton"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("MaximizeGlyph"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("WindowCloseButton"))
        );

        tree.clear();
        let root_max = tree.create_root().expect("root max");
        let max_state = LauncherUiState {
            is_maximized: true,
            ..Default::default()
        };
        tree.event_state.frame_clicked_tag = Some(TAG_WINDOW_MAXIMIZE);
        assert_eq!(
            build_title_bar(&mut UiScope::new(&mut tree, root_max), &max_state),
            Some(LauncherAction::ToggleMaximizeWindow)
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("RestoreGlyph"))
        );

        tree.clear();
        let root_close = tree.create_root().expect("root close");
        tree.event_state.frame_clicked_tag = Some(TAG_WINDOW_CLOSE);
        assert_eq!(
            build_title_bar(&mut UiScope::new(&mut tree, root_close), &state),
            Some(LauncherAction::CloseWindow)
        );

        tree.clear();
        let root_min = tree.create_root().expect("root min");
        tree.event_state.frame_clicked_tag = Some(TAG_WINDOW_MINIMIZE);
        assert_eq!(
            build_title_bar(&mut UiScope::new(&mut tree, root_min), &state),
            Some(LauncherAction::MinimizeWindow)
        );
    }
}
