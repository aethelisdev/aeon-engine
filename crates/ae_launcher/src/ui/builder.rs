// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Launcher Declarative UI Builder
//!
//! Assembles the top-level desktop launcher layout using pure declarative [`UiScope`]
//! primitives, coordinating the navigation sidebar and active workspace views.

use glam::Vec2;
use irisui::prelude::*;

use crate::project::ProjectRegistry;
use crate::ui::new_project::build_new_project_view;
use crate::ui::recent_projects::build_recent_projects_view;
use crate::ui::sidebar::build_sidebar;
use crate::ui::title_bar::{LAUNCHER_TITLE_BAR_HEIGHT, build_title_bar};
use crate::ui::types::{LauncherAction, LauncherTab, LauncherUiState};

/// Fixed width of the left navigation sidebar in logical pixels.
pub const LAUNCHER_SIDEBAR_WIDTH: f32 = 220.0;

/// Builds the complete launcher user interface layout into the provided [`UiTree`].
///
/// Constructs a full-window declarative vertical layout containing the custom frameless title bar
/// above the horizontal split hosting the navigation sidebar and active tab workspace view.
pub fn build_launcher_ui(
    tree: &mut UiTree,
    state: &mut LauncherUiState,
    registry: &ProjectRegistry,
    screen_size: Vec2,
    _cursor_pos: Point,
) -> LauncherAction {
    UiScope::for_root(tree).map_or(LauncherAction::None, |mut scope| {
        build_launcher_workspace(&mut scope, state, registry, screen_size)
    })
}

/// Emits the root vertical workspace container with title bar and body split.
fn build_launcher_workspace(
    scope: &mut UiScope<'_>,
    state: &mut LauncherUiState,
    registry: &ProjectRegistry,
    screen_size: Vec2,
) -> LauncherAction {
    let body_height = (screen_size.y - LAUNCHER_TITLE_BAR_HEIGHT).max(0.0);

    scope
        .container_named(
            "LauncherWorkspace",
            Style::new()
                .flex_col()
                .width(screen_size.x)
                .height(screen_size.y)
                .background(Color::hex("#0e1016")),
            |root_scope| {
                let title_action = root_scope.container_named(
                    "LauncherTitleBarContainer",
                    Style::new()
                        .flex_row()
                        .width(screen_size.x)
                        .height(LAUNCHER_TITLE_BAR_HEIGHT)
                        .flex_grow(0.0)
                        .flex_shrink(0.0),
                    |bar_scope| build_title_bar(bar_scope, state),
                );

                let body_action = root_scope.container_named(
                    "LauncherBody",
                    Style::new()
                        .flex_row()
                        .width(screen_size.x)
                        .height(body_height),
                    |body_scope| {
                        render_sidebar_section(body_scope, state, body_height);
                        render_content_section(
                            body_scope,
                            state,
                            registry,
                            Vec2::new(screen_size.x, body_height),
                        )
                        .or_else(|| crate::ui::sidebar::eval_sidebar_action(body_scope))
                    },
                );

                title_action.or(body_action)
            },
        )
        .unwrap_or(LauncherAction::None)
}

/// Renders the left sidebar container section into the workspace body.
fn render_sidebar_section(scope: &mut UiScope<'_>, state: &LauncherUiState, height: f32) {
    scope.container_named(
        "LauncherSidebarContainer",
        Style::new()
            .width(LAUNCHER_SIDEBAR_WIDTH)
            .height(height)
            .flex_grow(0.0)
            .flex_shrink(0.0),
        |sidebar_scope| build_sidebar(sidebar_scope, state),
    );
}

/// Renders the right content workspace section according to the active tab.
fn render_content_section(
    scope: &mut UiScope<'_>,
    state: &mut LauncherUiState,
    registry: &ProjectRegistry,
    body_size: Vec2,
) -> Option<LauncherAction> {
    scope.container_named(
        "LauncherContentArea",
        Style::new()
            .width((body_size.x - LAUNCHER_SIDEBAR_WIDTH).max(0.0))
            .height(body_size.y),
        |content_scope| match state.active_tab {
            LauncherTab::RecentProjects => {
                build_recent_projects_view(content_scope, state, registry)
            }
            LauncherTab::NewProject => build_new_project_view(content_scope, state),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_launcher_ui_creates_declarative_workspace_and_containers() {
        let mut tree = UiTree::new();
        let mut state = LauncherUiState::default();
        let registry = ProjectRegistry::default();
        let screen_size = Vec2::new(1024.0, 768.0);
        let cursor_pos = Point::new(0.0, 0.0);

        let action = build_launcher_ui(&mut tree, &mut state, &registry, screen_size, cursor_pos);

        assert_eq!(action, LauncherAction::None);

        let has_workspace = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("LauncherWorkspace"));
        let has_title_bar = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("LauncherTitleBar"));
        let has_sidebar = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("LauncherSidebarContainer"));
        let has_content = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("LauncherContentArea"));

        assert!(
            has_workspace,
            "LauncherWorkspace root container must be present"
        );
        assert!(has_title_bar, "LauncherTitleBar must be present");
        assert!(has_sidebar, "LauncherSidebarContainer must be present");
        assert!(has_content, "LauncherContentArea must be present");
    }

    #[test]
    fn test_computed_layout_sizes_title_bar_cards_and_mode_titles_without_collapse() {
        let mut engine = irisui::layout::LayoutEngine::new();
        let screen_size = Vec2::new(920.0, 580.0);
        let mut registry = ProjectRegistry::default();
        registry
            .recent_projects
            .push(crate::project::ProjectConfig {
                name: "AlphaProject".to_string(),
                path: "/nonexistent/alpha_missing_proj".to_string(),
                dimension_mode: "3D".to_string(),
                last_opened: 100,
                ..Default::default()
            });

        let mut tree = UiTree::new();
        let mut state = LauncherUiState::default();
        build_launcher_ui(&mut tree, &mut state, &registry, screen_size, Point::ZERO);
        engine
            .compute_layout(&mut tree, Size::new(screen_size.x, screen_size.y))
            .expect("layout must succeed");

        let rect_of = |name: &str| {
            tree.iter()
                .find(|(_, n)| n.name.as_deref() == Some(name))
                .map(|(_, n)| n.computed_rect)
                .unwrap_or_else(|| panic!("missing node {name}"))
        };

        let bar = rect_of("LauncherTitleBar");
        assert!((bar.width - 920.0).abs() < 1.0, "bar={bar:?}");
        assert!((bar.height - 31.0).abs() < 1.0, "bar={bar:?}");
        let div = rect_of("TitleBarBottomDivider");
        assert!((div.width - 920.0).abs() < 1.0, "div={div:?}");
        let close = rect_of("WindowCloseButton");
        assert!(
            close.x + close.width <= 920.5 && close.width >= 30.0,
            "close={close:?}"
        );
        let card_title = rect_of("CardTitle");
        assert!(
            card_title.width >= 80.0 && card_title.height >= 16.0,
            "card_title={card_title:?}"
        );
        let card_subtitle = rect_of("CardSubtitle");
        assert!(
            card_subtitle.width >= 200.0 && card_subtitle.height >= 14.0,
            "card_subtitle={card_subtitle:?}"
        );

        tree.clear();
        engine.clear();
        state.active_tab = LauncherTab::NewProject;
        build_launcher_ui(&mut tree, &mut state, &registry, screen_size, Point::ZERO);
        engine
            .compute_layout(&mut tree, Size::new(screen_size.x, screen_size.y))
            .expect("new project layout must succeed");

        let mode_3d_title = tree
            .iter()
            .find(|(_, n)| n.text.as_deref() == Some("3D Spatial Engine"))
            .map(|(_, n)| n.computed_rect)
            .expect("3D Spatial Engine title must exist");
        assert!(
            mode_3d_title.width >= 150.0,
            "3D Spatial Engine must have ample width: {mode_3d_title:?}"
        );
        let mode_2d_title = tree
            .iter()
            .find(|(_, n)| n.text.as_deref() == Some("2D Sprite Engine"))
            .map(|(_, n)| n.computed_rect)
            .expect("2D Sprite Engine title must exist");
        assert!(
            mode_2d_title.width >= 110.0,
            "2D Sprite Engine must have ample width: {mode_2d_title:?}"
        );
        let mode_3d_card = tree
            .iter()
            .find(|(_, n)| n.name.as_deref() == Some("ModeCard3D"))
            .map(|(_, n)| n.computed_rect)
            .expect("ModeCard3D must exist");
        let create_btn = tree
            .iter()
            .find(|(_, n)| n.name.as_deref() == Some("PrimaryButtonInteractive"))
            .map(|(_, n)| n.computed_rect)
            .expect("PrimaryButtonInteractive must exist");
        assert!(
            ((create_btn.x + create_btn.width) - (mode_3d_card.x + mode_3d_card.width)).abs() < 1.0,
            "Create button right edge must align with ModeCard3D: create={create_btn:?}, card={mode_3d_card:?}"
        );
    }
}
