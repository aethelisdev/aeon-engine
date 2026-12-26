// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Launcher Recent Projects Declarative View
//!
//! Renders the list of recently opened projects using pure declarative [`UiScope`] primitives,
//! offering dimension indicators, project directory paths, and launch interaction triggers.

use std::path::PathBuf;

use irisui::prelude::*;

use crate::icons::{ICON_CUBE, ICON_FOLDER, ICON_SELECT, ICON_WIREFRAME};
use crate::project::{ProjectConfig, ProjectRegistry, current_unix_secs, format_relative_age};
use crate::ui::components::{ActionCardConfig, ActionCardExt, ActionCardSecondaryButton};
use crate::ui::types::{LauncherAction, LauncherUiState};

/// Semantic tag for the "Open Existing..." folder picker button.
pub const TAG_OPEN_EXISTING: u64 = 0xAF01;

/// Semantic tag base offset for project card click triggers.
pub const TAG_PROJECT_CARD_BASE: u64 = 0xB000;

/// Semantic tag base offset for explicit project open button click triggers.
pub const TAG_PROJECT_OPEN_BASE: u64 = 0xC000;

/// Semantic tag base offset for revealing a project directory in the OS file manager.
pub const TAG_PROJECT_REVEAL_BASE: u64 = 0xC400;

/// Semantic tag base offset for removing a project entry from the recent projects list.
pub const TAG_PROJECT_REMOVE_BASE: u64 = 0xC800;

/// Maximum number of recent project entries displayed on screen at once.
const MAX_VISIBLE_PROJECTS: usize = 10;

/// Builds the Recent Projects tab content view using the current UNIX timestamp.
pub fn build_recent_projects_view(
    scope: &mut UiScope<'_>,
    state: &LauncherUiState,
    registry: &ProjectRegistry,
) -> Option<LauncherAction> {
    build_recent_projects_view_at(scope, state, registry, current_unix_secs())
}

/// Builds the Recent Projects tab content view using an explicit UNIX timestamp for deterministic testing.
pub fn build_recent_projects_view_at(
    scope: &mut UiScope<'_>,
    state: &LauncherUiState,
    registry: &ProjectRegistry,
    now_secs: u64,
) -> Option<LauncherAction> {
    scope.container_named(
        "RecentProjectsContent",
        Style::new()
            .flex_col()
            .padding_insets(Insets::new(24.0, 32.0, 24.0, 32.0))
            .gap(16.0),
        |view| {
            render_projects_header(view);
            if let Some(ref msg) = state.projects_status_message {
                render_status_banner(view, msg);
            }
            render_projects_list(view, registry, now_secs);
        },
    );

    eval_projects_action(scope, registry)
}

/// Renders section heading, description typography, and the "Open Existing..." action button.
fn render_projects_header(scope: &mut UiScope<'_>) {
    let theme = scope.theme();
    scope.container_named(
        "ProjectsHeaderRow",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::SpaceBetween)
            .gap(16.0),
        |row| {
            row.container_named(
                "ProjectsHeaderGroup",
                Style::new().flex_col().gap(6.0).flex_grow(1.0),
                |header| {
                    header.label_styled_passive(
                        "ProjectsTitle",
                        "Projects",
                        20.0,
                        theme.text_primary,
                        TextAlign::Left,
                        Style::new().width(200.0).height(28.0),
                    );
                    header.label_styled_passive(
                        "ProjectsSubtitle",
                        "Select a recent project or open an existing folder.",
                        11.5,
                        theme.text_secondary,
                        TextAlign::Left,
                        Style::new().width(360.0).height(20.0),
                    );
                },
            );

            row.container_tagged(
                "OpenExistingButton",
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .justify_content(JustifyContent::Center)
                    .gap(8.0)
                    .height(32.0)
                    .padding_insets(Insets::new(0.0, 14.0, 0.0, 14.0))
                    .background(theme.card_bg)
                    .hover_background(Color::hex("#1d2433"))
                    .border(1.0, theme.card_border)
                    .hover_border(1.0, Color::hex("#3b4a66"))
                    .border_radius(theme.corner_radius_sm)
                    .flex_shrink(0.0),
                WidgetRole::Button,
                TAG_OPEN_EXISTING,
                |btn| {
                    btn.icon_named("OpenExistingIcon", ICON_FOLDER, theme.text_secondary, 14.0);
                    btn.label_styled_passive(
                        "OpenExistingLabel",
                        "Open Existing...",
                        11.0,
                        theme.text_primary,
                        TextAlign::Center,
                        Style::new().width(102.0).height(16.0),
                    );
                },
            );
        },
    );
}

/// Renders an inline error banner when opening or locating a project fails.
fn render_status_banner(scope: &mut UiScope<'_>, message: &str) {
    let danger = scope.theme().danger;
    scope.container_named(
        "ProjectsStatusBanner",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .padding_insets(Insets::new(8.0, 12.0, 8.0, 12.0))
            .background(Color::rgba(0.95, 0.28, 0.30, 0.12))
            .border(1.0, Color::rgba(0.95, 0.28, 0.30, 0.45))
            .border_radius(scope.theme().corner_radius_sm),
        |banner| {
            banner.label_styled_passive(
                "ProjectsStatusText",
                message,
                11.0,
                danger,
                TextAlign::Left,
                Style::new().flex_grow(1.0).height(16.0),
            );
        },
    );
}

/// Renders the list of recent project cards or an empty state placeholder.
fn render_projects_list(scope: &mut UiScope<'_>, registry: &ProjectRegistry, now_secs: u64) {
    if registry.recent_projects.is_empty() {
        render_empty_state(scope);
        return;
    }

    scope.container_named(
        "ProjectsCardList",
        Style::new().flex_col().gap(10.0),
        |list| {
            for (idx, project) in registry
                .recent_projects
                .iter()
                .take(MAX_VISIBLE_PROJECTS)
                .enumerate()
            {
                render_project_card(list, idx, project, now_secs);
            }
        },
    );
}

/// Renders the placeholder label when no recent projects are registered.
fn render_empty_state(scope: &mut UiScope<'_>) {
    scope.label_styled_passive(
        "EmptyProjectsLabel",
        "No recent projects found. Click 'New Project' or 'Open Existing...' to get started.",
        12.0,
        scope.theme().text_muted,
        TextAlign::Left,
        Style::new().width(540.0).height(24.0),
    );
}

/// Renders an individual project card using the declarative [`ActionCardConfig`] primitive.
fn render_project_card(
    scope: &mut UiScope<'_>,
    idx: usize,
    project: &ProjectConfig,
    now_secs: u64,
) {
    let theme = scope.theme();
    let is_missing = !project.exists_on_disk();
    let mut config = ActionCardConfig::new(&project.name)
        .subtitle(format_project_detail(project, now_secs))
        .atlas_icon(project_mode_icon(project))
        .icon_tint(if is_missing {
            theme.text_muted
        } else {
            project_mode_tint(project, &theme)
        })
        .tag(TAG_PROJECT_CARD_BASE + idx as u64)
        .secondary_button(ActionCardSecondaryButton {
            name: "ProjectRevealButton",
            atlas_icon: Some(ICON_FOLDER),
            text_glyph: None,
            tag: TAG_PROJECT_REVEAL_BASE + idx as u64,
            tint: Some(theme.text_secondary),
            hover_bg: Some(Color::hex("#1f2636")),
            hover_border: Some(Color::hex("#3b4a66")),
        })
        .secondary_button(ActionCardSecondaryButton {
            name: "ProjectRemoveButton",
            atlas_icon: None,
            text_glyph: Some("×"),
            tag: TAG_PROJECT_REMOVE_BASE + idx as u64,
            tint: Some(theme.text_muted),
            hover_bg: Some(Color::rgba(0.95, 0.28, 0.30, 0.35)),
            hover_border: Some(Color::rgba(0.95, 0.28, 0.30, 0.70)),
        });

    if is_missing {
        config = config.badge("MISSING", theme.danger).action_button_styled(
            "Open",
            ICON_SELECT,
            TAG_PROJECT_OPEN_BASE + idx as u64,
            Color::hex("#252a36"),
            Color::hex("#32394a"),
            theme.text_muted,
        );
    } else {
        config = config.action_button("Open", ICON_SELECT, TAG_PROJECT_OPEN_BASE + idx as u64);
    }

    scope.action_card("ProjectCard", config);
}

/// Resolves the GPU SDF atlas icon coordinates matching the project dimension mode.
#[inline]
fn project_mode_icon(project: &ProjectConfig) -> [f32; 4] {
    if project.dimension_mode.eq_ignore_ascii_case("2D") {
        ICON_WIREFRAME
    } else {
        ICON_CUBE
    }
}

/// Resolves the visual indicator tint color matching the project dimension mode.
#[inline]
fn project_mode_tint(project: &ProjectConfig, theme: &Theme) -> Color {
    if project.dimension_mode.eq_ignore_ascii_case("2D") {
        Color::hex("#2ecc71")
    } else {
        theme.accent
    }
}

/// Evaluates button and card clicks across the recent projects header and list.
///
/// Checks specific action buttons (Remove, Reveal, Open Existing, Open) before outer card clicks
/// so secondary icons never accidentally trigger launching the project.
pub fn eval_projects_action(
    scope: &mut UiScope<'_>,
    registry: &ProjectRegistry,
) -> Option<LauncherAction> {
    if scope.tag_clicked(TAG_OPEN_EXISTING) {
        return Some(LauncherAction::OpenExistingProject);
    }

    registry
        .recent_projects
        .iter()
        .take(MAX_VISIBLE_PROJECTS)
        .enumerate()
        .find_map(|(idx, project)| {
            let i = idx as u64;
            if scope.tag_clicked(TAG_PROJECT_REMOVE_BASE + i) {
                Some(LauncherAction::RemoveRecent(project.path.clone()))
            } else if scope.tag_clicked(TAG_PROJECT_REVEAL_BASE + i) {
                Some(LauncherAction::RevealInFolder(PathBuf::from(&project.path)))
            } else if scope.tag_clicked(TAG_PROJECT_OPEN_BASE + i)
                || scope.tag_clicked(TAG_PROJECT_CARD_BASE + i)
            {
                Some(LauncherAction::OpenProject(
                    PathBuf::from(&project.path),
                    project.dimension_mode.clone(),
                ))
            } else {
                None
            }
        })
}

/// Maximum display length for shortened project paths inside the subtitle row.
const MAX_DISPLAY_PATH_CHARS: usize = 36;

/// Shortens a filesystem path for compact single-line display by collapsing `home` to `~`
/// and applying middle ellipsis while preserving the trailing project folder name.
///
/// Pure and deterministic for straightforward unit testing.
#[must_use]
pub fn shorten_path_for_display(path: &str, home: Option<&str>, max_chars: usize) -> String {
    let display = if let Some(home_dir) = home.filter(|h| !h.is_empty()) {
        let trimmed_home = home_dir.trim_end_matches(['/', '\\']);
        if path == trimmed_home {
            "~".to_string()
        } else if let Some(rest) = path
            .strip_prefix(trimmed_home)
            .filter(|r| r.starts_with('/') || r.starts_with('\\'))
        {
            format!("~{rest}")
        } else {
            path.to_string()
        }
    } else {
        path.to_string()
    };

    if max_chars == 0 || display.chars().count() <= max_chars {
        return display;
    }

    let sep = if display.contains('\\') && !display.contains('/') {
        '\\'
    } else {
        '/'
    };
    let tail = display.rsplit(sep).next().unwrap_or(&display);
    let prefix = if display.starts_with('~') {
        format!("~{sep}…{sep}")
    } else {
        format!("…{sep}")
    };
    let candidate = format!("{prefix}{tail}");
    if candidate.chars().count() <= max_chars {
        return candidate;
    }

    let keep_tail = max_chars.saturating_sub(1);
    let tail_chars: String = display
        .chars()
        .rev()
        .take(keep_tail)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("…{tail_chars}")
}

/// Formats the project detail description string with dimension tag, version, relative age, and shortened path.
pub fn format_project_detail(project: &ProjectConfig, now_secs: u64) -> String {
    let mode_tag = if project.dimension_mode.eq_ignore_ascii_case("2D") {
        "2D Sprite"
    } else {
        "3D Spatial"
    };
    let version = if project.engine_version.trim().is_empty() {
        env!("CARGO_PKG_VERSION")
    } else {
        project.engine_version.trim()
    };
    let age = format_relative_age(project.last_opened, now_secs);
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok();
    let short_path =
        shorten_path_for_display(&project.path, home.as_deref(), MAX_DISPLAY_PATH_CHARS);
    format!("[{mode_tag}] • v{version} • {age} • {short_path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_recent_projects_view_renders_cards_and_missing_badge() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let state = LauncherUiState::default();
        let mut registry = ProjectRegistry::default();
        registry.recent_projects.push(ProjectConfig {
            name: "AlphaProject".to_string(),
            path: "/nonexistent/alpha_missing_proj".to_string(),
            dimension_mode: "2D".to_string(),
            engine_version: "0.10.0".to_string(),
            last_opened: 1_000,
            ..Default::default()
        });

        let action = build_recent_projects_view_at(
            &mut UiScope::new(&mut tree, root),
            &state,
            &registry,
            4_600,
        );

        assert_eq!(action, None);
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("RecentProjectsContent"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("OpenExistingButton"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("ProjectCard"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.text.as_deref() == Some("AlphaProject"))
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.text.as_deref() == Some("MISSING"))
        );
        assert!(tree.iter().any(|(_, n)| {
            n.text
                .as_deref()
                .is_some_and(|t| t.contains("[2D Sprite]") && t.contains("1h ago"))
        }));
    }

    #[test]
    fn test_build_recent_projects_view_empty_state() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let state = LauncherUiState::default();
        let registry = ProjectRegistry::default();

        let action = build_recent_projects_view_at(
            &mut UiScope::new(&mut tree, root),
            &state,
            &registry,
            500,
        );

        assert_eq!(action, None);
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("EmptyProjectsLabel"))
        );
    }

    #[test]
    fn test_eval_projects_action_dispatches_open_reveal_remove_and_existing() {
        let state = LauncherUiState::default();
        let mut registry = ProjectRegistry::default();
        registry.recent_projects.push(ProjectConfig {
            name: "BetaProject".to_string(),
            path: "/tmp/beta".to_string(),
            dimension_mode: "3D".to_string(),
            last_opened: 200,
            ..Default::default()
        });

        let cases = [
            (TAG_OPEN_EXISTING, LauncherAction::OpenExistingProject),
            (
                TAG_PROJECT_OPEN_BASE,
                LauncherAction::OpenProject(PathBuf::from("/tmp/beta"), "3D".to_string()),
            ),
            (
                TAG_PROJECT_REVEAL_BASE,
                LauncherAction::RevealInFolder(PathBuf::from("/tmp/beta")),
            ),
            (
                TAG_PROJECT_REMOVE_BASE,
                LauncherAction::RemoveRecent("/tmp/beta".to_string()),
            ),
        ];

        for (tag, expected) in cases {
            let mut tree = UiTree::new();
            let root = tree.create_root().expect("root node");
            tree.event_state.frame_clicked_tag = Some(tag);
            let action = build_recent_projects_view_at(
                &mut UiScope::new(&mut tree, root),
                &state,
                &registry,
                300,
            );
            assert_eq!(action, Some(expected));
        }
    }

    #[test]
    fn test_shorten_path_for_display_replaces_home_and_applies_ellipsis() {
        assert_eq!(
            shorten_path_for_display(
                "/home/aethelis/I use arch btw/Aethelis",
                Some("/home/aethelis"),
                36
            ),
            "~/I use arch btw/Aethelis"
        );
        assert_eq!(
            shorten_path_for_display(
                "/home/aethelis/very/deep/nested/folder/Aethelis",
                Some("/home/aethelis"),
                24
            ),
            "~/…/Aethelis"
        );
        assert_eq!(
            shorten_path_for_display("/home/aethelis_other/project", Some("/home/aethelis"), 36),
            "/home/aethelis_other/project"
        );
        assert_eq!(
            shorten_path_for_display(
                "/opt/extremely/long/folder/name/SuperLongProjectDirectoryName",
                None,
                16
            )
            .chars()
            .count(),
            16
        );
    }
}
