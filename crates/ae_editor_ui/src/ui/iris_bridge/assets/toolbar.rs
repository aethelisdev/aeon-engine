// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Top Navigation Header Toolbar for the Iris UI Content / Asset Browser.
//!
//! Provides a declarative Taffy flexbox toolbar containing:
//! - Canonical vector folder logo (`ICON_FOLDER`) and breadcrumb hierarchy navigation buttons
//! - "Engine" content toggle button with vector gear icon (`ICON_GEAR`)
//! - Action buttons: "+ Import" (`ICON_PLUS`), icon-only "Reveal" (`ICON_FOLDER_OPEN`), and icon-only "Clean" (`ICON_BROOM`)
//! - View mode toggles: "⊞ Grid" vs "☰ List"
//! - Search input box with live query filter, blinking caret, and "✖" clear button

use super::components::asset_breadcrumb_bar;
use super::panel::ASSETS_TOP_BAR_HEIGHT;
use super::types::{
    ASSETS_TAG_CLEAN_VRAM, ASSETS_TAG_ENGINE_CONTENT, ASSETS_TAG_IMPORT, ASSETS_TAG_REVEAL,
    ASSETS_TAG_SEARCH_CLEAR, ASSETS_TAG_SEARCH_INPUT, ASSETS_TAG_VIEW_GRID, ASSETS_TAG_VIEW_LIST,
    AssetsPanelAction,
};
use crate::ui::iris_bridge::icons::{
    ICON_BROOM, ICON_FOLDER_OPEN, ICON_GEAR, ICON_LIST, ICON_PLUS, ICON_SNAP_GRID,
};
use ae_assets::types::{AssetBrowserState, AssetViewMode};
use irisui::prelude::*;

/// Declarative construction of the Asset Browser top toolbar.
///
/// Divides the toolbar into a left breadcrumb group and a right control group using pure
/// Taffy flexbox alignment with zero manual pixel offsets or absolute coordinates.
pub fn build_asset_toolbar_scope(
    scope: &mut UiScope<'_>,
    asset_browser: &AssetBrowserState,
    search_input: &mut TextInputState,
    actions: &mut Vec<AssetsPanelAction>,
) {
    scope.container_named(
        "AssetsTopToolbar",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::SpaceBetween)
            .flex_shrink(0.0)
            .padding_insets(Insets::symmetric(0.0, 8.0))
            .background(scope.theme().toolbar_bg)
            .height(ASSETS_TOP_BAR_HEIGHT),
        |toolbar| {
            // 1. Left Group: Breadcrumb navigation hierarchy
            asset_breadcrumb_bar(toolbar, &asset_browser.current_folder, actions);

            // 2. Right Group: Engine toggle, action buttons, view mode selectors, search box
            toolbar.container_named(
                "ToolbarRightGroup",
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .width(496.0)
                    .gap(6.0),
                |right| {
                    // "Engine" Content Visibility Toggle Button
                    build_engine_toggle_btn(right, asset_browser.show_engine_content, actions);

                    // "+ Import" Action Button
                    build_import_btn(right, actions);

                    // "Reveal" Icon-Only Action Button
                    build_icon_action_btn(
                        right,
                        "RevealBtnIcon",
                        ICON_FOLDER_OPEN,
                        "Reveal folder in file explorer",
                        ASSETS_TAG_REVEAL,
                        actions,
                        AssetsPanelAction::RevealFolder(asset_browser.current_folder.clone()),
                    );

                    // "Clean" Icon-Only Action Button
                    build_icon_action_btn(
                        right,
                        "CleanBtnIcon",
                        ICON_BROOM,
                        "Clean unused VRAM assets",
                        ASSETS_TAG_CLEAN_VRAM,
                        actions,
                        AssetsPanelAction::CleanVram,
                    );

                    // View Mode Toggles: Grid vs List
                    build_mode_toggle_btn(
                        right,
                        ModeToggleBtnProps {
                            icon_uv: Some(ICON_LIST),
                            label: "List",
                            width: 52.0,
                            is_active: asset_browser.view_mode == AssetViewMode::List,
                            tag: ASSETS_TAG_VIEW_LIST,
                            action: AssetsPanelAction::SetViewMode(AssetViewMode::List),
                        },
                        actions,
                    );
                    build_mode_toggle_btn(
                        right,
                        ModeToggleBtnProps {
                            icon_uv: Some(ICON_SNAP_GRID),
                            label: "Grid",
                            width: 52.0,
                            is_active: asset_browser.view_mode == AssetViewMode::Grid,
                            tag: ASSETS_TAG_VIEW_GRID,
                            action: AssetsPanelAction::SetViewMode(AssetViewMode::Grid),
                        },
                        actions,
                    );

                    // Search Input Box
                    build_search_box(right, search_input, &asset_browser.search_query, actions);
                },
            );
        },
    );
}

/// Helper to render the search input box inside the flex toolbar matching Hierarchy Search UX.
fn build_search_box(
    scope: &mut UiScope<'_>,
    search_input: &mut TextInputState,
    external_query: &str,
    actions: &mut Vec<AssetsPanelAction>,
) {
    scope
        .add(
            TextInputField::new(search_input)
                .sync_external(external_query)
                .placeholder("Search assets...")
                .width(180.0)
                .icon(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SEARCH))
                .clearable(true)
                .tag(ASSETS_TAG_SEARCH_INPUT)
                .clear_tag(ASSETS_TAG_SEARCH_CLEAR),
        )
        .on_change(|| {
            actions.push(AssetsPanelAction::SearchInput(
                search_input.text().to_owned(),
            ));
        });
}

#[inline]
fn icon_action_btn_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .width(24.0)
        .height(24.0)
        .background(Color::rgba(0.08, 0.09, 0.12, 0.60))
        .hover_background(Color::rgba(0.14, 0.16, 0.22, 0.80))
        .border_radius(4.0)
        .border(1.0, Color::rgba(0.16, 0.18, 0.24, 0.40))
        .hover_border(1.0, Color::rgba(0.30, 0.35, 0.45, 0.60))
}

/// Renders a compact neutral icon-only toolbar action button with a hover tooltip.
///
/// Matches the secondary button palette of `Engine`, `List`, and `Grid` so `+ Import`
/// remains the sole primary accent action in the Asset Browser toolbar.
fn build_icon_action_btn(
    scope: &mut UiScope<'_>,
    icon_name: &'static str,
    icon_uv: [f32; 4],
    tooltip: &'static str,
    tag: u64,
    actions: &mut Vec<AssetsPanelAction>,
    action_to_emit: AssetsPanelAction,
) {
    scope
        .container_tagged_resp(
            "ActionBtn",
            icon_action_btn_style(),
            WidgetRole::Button,
            tag,
            |btn| {
                btn.icon_hover_named(
                    icon_name,
                    icon_uv,
                    Color::rgba(0.65, 0.70, 0.80, 1.0),
                    Color::WHITE,
                    14.0,
                );
            },
        )
        .tooltip(scope, tooltip)
        .on_click(move || {
            actions.push(action_to_emit);
        });
}

#[inline]
fn import_btn_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .gap(4.0)
        .width(68.0)
        .height(24.0)
        .background(Color::rgba(0.0, 0.52, 0.64, 0.95))
        .hover_background(Color::rgba(0.0, 0.65, 0.78, 1.0))
        .border_radius(4.0)
        .border(1.0, Color::rgba(0.0, 0.75, 0.90, 0.80))
        .hover_border(1.0, Color::rgba(0.0, 0.90, 1.0, 1.0))
}

/// Helper to render the "+ Import" button with vector plus icon.
fn build_import_btn(scope: &mut UiScope<'_>, actions: &mut Vec<AssetsPanelAction>) {
    scope
        .container_tagged_resp(
            "ImportBtn",
            import_btn_style(),
            WidgetRole::Button,
            ASSETS_TAG_IMPORT,
            |btn| {
                btn.icon(ICON_PLUS, Color::WHITE, 12.0);
                btn.label_styled_passive(
                    "ImportBtnText",
                    "Import",
                    11.0,
                    Color::WHITE,
                    TextAlign::Left,
                    Style::new(),
                );
            },
        )
        .on_click(|| {
            actions.push(AssetsPanelAction::OpenImportDialog);
        });
}

#[inline]
fn mode_toggle_style(width: f32, is_active: bool) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .gap(4.0)
        .width(width)
        .height(24.0)
        .border_radius(4.0)
        .background(if is_active {
            Color::rgba(0.08, 0.15, 0.22, 0.95)
        } else {
            Color::rgba(0.08, 0.09, 0.12, 0.60)
        })
        .hover_background(if is_active {
            Color::rgba(0.08, 0.15, 0.22, 0.95)
        } else {
            Color::rgba(0.14, 0.16, 0.22, 0.80)
        })
        .border(
            1.0,
            if is_active {
                Color::rgba(0.0, 0.85, 1.0, 0.90)
            } else {
                Color::rgba(0.16, 0.18, 0.24, 0.40)
            },
        )
        .hover_border(
            1.0,
            if is_active {
                Color::rgba(0.0, 0.85, 1.0, 0.90)
            } else {
                Color::rgba(0.30, 0.35, 0.45, 0.60)
            },
        )
}

/// Descriptor properties for configuring asset view mode toggle buttons.
struct ModeToggleBtnProps {
    icon_uv: Option<[f32; 4]>,
    label: &'static str,
    width: f32,
    is_active: bool,
    tag: u64,
    action: AssetsPanelAction,
}

#[inline]
const fn mode_toggle_tint(is_active: bool) -> Color {
    if is_active {
        Color::rgba(0.0, 0.90, 1.0, 1.0)
    } else {
        Color::rgba(0.65, 0.70, 0.80, 1.0)
    }
}

/// Helper to render a selectable view mode toggle button.
fn build_mode_toggle_btn(
    scope: &mut UiScope<'_>,
    props: ModeToggleBtnProps,
    actions: &mut Vec<AssetsPanelAction>,
) {
    scope
        .container_tagged_resp(
            "ModeToggleBtn",
            mode_toggle_style(props.width, props.is_active),
            WidgetRole::Button,
            props.tag,
            |btn| {
                props
                    .icon_uv
                    .into_iter()
                    .for_each(|uv| btn.icon(uv, mode_toggle_tint(props.is_active), 12.0));
                if props.is_active {
                    btn.label_styled_passive(
                        "ModeToggleText",
                        props.label,
                        11.0,
                        mode_toggle_tint(true),
                        TextAlign::Center,
                        Style::new(),
                    );
                } else {
                    btn.label_styled_hover_passive(
                        "ModeToggleText",
                        props.label,
                        11.0,
                        (mode_toggle_tint(false), Color::WHITE),
                        TextAlign::Center,
                        Style::new(),
                    );
                }
            },
        )
        .on_click(|| {
            actions.push(props.action);
        });
}

#[inline]
fn engine_toggle_style(is_active: bool) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .gap(5.0)
        .width(74.0)
        .height(24.0)
        .border_radius(4.0)
        .background(if is_active {
            Color::rgba(0.12, 0.18, 0.26, 0.95)
        } else {
            Color::rgba(0.08, 0.09, 0.12, 0.60)
        })
        .hover_background(if is_active {
            Color::rgba(0.12, 0.18, 0.26, 0.95)
        } else {
            Color::rgba(0.14, 0.16, 0.22, 0.80)
        })
        .border(
            1.0,
            if is_active {
                Color::rgba(0.0, 0.85, 1.0, 0.85)
            } else {
                Color::rgba(0.16, 0.18, 0.24, 0.40)
            },
        )
        .hover_border(
            1.0,
            if is_active {
                Color::rgba(0.0, 0.85, 1.0, 0.85)
            } else {
                Color::rgba(0.30, 0.35, 0.45, 0.60)
            },
        )
}

/// Helper to render the "Engine" content toggle button featuring a vector gear icon.
fn build_engine_toggle_btn(
    scope: &mut UiScope<'_>,
    is_active: bool,
    actions: &mut Vec<AssetsPanelAction>,
) {
    scope
        .container_tagged_resp(
            "EngineToggleBtn",
            engine_toggle_style(is_active),
            WidgetRole::Button,
            ASSETS_TAG_ENGINE_CONTENT,
            |btn| {
                if is_active {
                    btn.icon_named(
                        "EngineGearIcon",
                        ICON_GEAR,
                        Color::rgba(0.0, 0.95, 1.0, 1.0),
                        14.0,
                    );
                    btn.label_styled_passive(
                        "EngineBtnText",
                        "Engine",
                        11.0,
                        Color::rgba(0.0, 0.95, 1.0, 1.0),
                        TextAlign::Left,
                        Style::new(),
                    );
                } else {
                    btn.icon_hover_named(
                        "EngineGearIcon",
                        ICON_GEAR,
                        Color::rgba(0.65, 0.70, 0.80, 1.0),
                        Color::WHITE,
                        14.0,
                    );
                    btn.label_styled_hover_passive(
                        "EngineBtnText",
                        "Engine",
                        11.0,
                        (Color::rgba(0.70, 0.75, 0.85, 1.0), Color::WHITE),
                        TextAlign::Left,
                        Style::new(),
                    );
                }
            },
        )
        .on_click(|| {
            actions.push(AssetsPanelAction::ToggleEngineContent);
        });
}
