// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scene Hierarchy Header and Search Bar Builder
//!
//! Renders the top search bar input box, clear button, `➕` Add Menu button,
//! and `🗑` Delete Selected entity button using pure declarative [`UiScope`] expressions.

use super::types::{
    HIERARCHY_TAG_ADD_BUTTON, HIERARCHY_TAG_DELETE_BUTTON, HIERARCHY_TAG_SEARCH_CLEAR,
    HIERARCHY_TAG_SEARCH_INPUT, HierarchyFilter,
};
use crate::ui::iris_bridge::icons::ICON_PLUS;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[must_use]
fn hierarchy_add_button_style(is_active: bool) -> Style {
    if is_active {
        Style::new()
            .width(24.0)
            .height(24.0)
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::Center)
            .border_radius(4.0)
            .background(Color::rgba(0.0, 0.38, 0.50, 0.95))
            .border(1.0, Color::rgba(0.0, 0.90, 1.0, 0.90))
    } else {
        Style::new()
            .width(24.0)
            .height(24.0)
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::Center)
            .border_radius(4.0)
            .background(Color::rgba(0.24, 0.27, 0.34, 0.95))
            .border(1.0, Color::rgba(0.35, 0.39, 0.48, 0.70))
            .hover_background(Color::rgba(0.30, 0.35, 0.45, 0.98))
            .hover_border(1.0, Color::rgba(0.0, 0.85, 1.0, 0.85))
    }
}

#[must_use]
fn hierarchy_delete_button_style(has_selection: bool) -> Style {
    if has_selection {
        Style::new()
            .flex_row()
            .width(24.0)
            .height(24.0)
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::Center)
            .background(Color::rgba(0.24, 0.27, 0.34, 0.95))
            .border(1.0, Color::rgba(0.35, 0.39, 0.48, 0.70))
            .border_radius(4.0)
            .hover_background(Color::rgba(0.55, 0.18, 0.22, 0.95))
            .hover_border(1.0, Color::rgba(0.95, 0.35, 0.40, 0.90))
    } else {
        Style::new()
            .flex_row()
            .width(24.0)
            .height(24.0)
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::Center)
            .background(Color::rgba(0.20, 0.22, 0.28, 0.80))
            .border(1.0, Color::rgba(0.28, 0.31, 0.38, 0.50))
            .border_radius(4.0)
    }
}

/// Builds the declarative Scene Hierarchy header toolbar containing search bar,
/// Add entity menu trigger, Delete selected entity button, and `All`/`3D`/`UI` filter strip.
pub fn build_hierarchy_header(
    scope: &mut UiScope<'_>,
    search_input: &mut TextInputState,
    filter: &mut HierarchyFilter,
    selected_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.container_named(
        "HierarchyHeaderBar",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .gap(4.0)
            .height(31.0)
            .padding_insets(Insets::new(4.0, 6.0, 3.0, 6.0)),
        |bar| {
            bar.add(
                TextInputField::new(search_input)
                    .placeholder("Search...")
                    .width(0.0)
                    .search_icon()
                    .clearable(true)
                    .tag(HIERARCHY_TAG_SEARCH_INPUT.raw())
                    .clear_tag(HIERARCHY_TAG_SEARCH_CLEAR.raw()),
            );

            bar.container_tagged_popup_toggle(
                "AddEntityButton",
                hierarchy_add_button_style(bar.is_popup_tag_active(HIERARCHY_TAG_ADD_BUTTON.raw())),
                WidgetRole::Button,
                HIERARCHY_TAG_ADD_BUTTON.raw(),
                HIERARCHY_TAG_ADD_BUTTON.raw(),
                |add_btn, is_active| {
                    if is_active {
                        add_btn.icon(ICON_PLUS, Color::rgba(0.0, 0.95, 1.0, 1.0), 14.0);
                    } else {
                        add_btn.icon_hover(
                            ICON_PLUS,
                            Color::rgba(0.85, 0.88, 0.95, 1.0),
                            Color::WHITE,
                            14.0,
                        );
                    }
                },
            );

            bar.container_tagged_resp(
                "DeleteSelectedButton",
                hierarchy_delete_button_style(selected_entity.is_some()),
                WidgetRole::Button,
                HIERARCHY_TAG_DELETE_BUTTON.raw(),
                |del_btn| render_delete_icon(del_btn, selected_entity.is_some()),
            )
            .on_click(|| {
                if selected_entity.is_some() {
                    action_bus.emit(EngineUiAction::DeleteSelected);
                }
            });
        },
    );
    build_hierarchy_filter_bar(scope, filter);
}

#[must_use]
fn hierarchy_filter_chip_style(active: bool) -> Style {
    Style::new()
        .height(20.0)
        .flex_grow(1.0)
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .border_radius(3.0)
        .background(if active {
            Color::rgba(0.0, 0.35, 0.50, 0.90)
        } else {
            Color::rgba(0.11, 0.125, 0.16, 0.85)
        })
        .border(
            1.0,
            if active {
                Color::rgba(0.0, 0.85, 1.0, 0.85)
            } else {
                Color::rgba(0.24, 0.27, 0.34, 0.55)
            },
        )
        .hover_background(Color::rgba(0.18, 0.22, 0.30, 0.95))
}

fn build_hierarchy_filter_bar(scope: &mut UiScope<'_>, filter: &mut HierarchyFilter) {
    scope.container_named(
        "HierarchyFilterBar",
        Style::new()
            .flex_row()
            .align_items(AlignItems::Center)
            .gap(4.0)
            .padding_insets(Insets::new(0.0, 6.0, 4.0, 6.0)),
        |row| {
            for mode in HierarchyFilter::ALL {
                emit_hierarchy_filter_chip(row, mode, filter);
            }
        },
    );
}

fn emit_hierarchy_filter_chip(
    row: &mut UiScope<'_>,
    mode: HierarchyFilter,
    filter: &mut HierarchyFilter,
) {
    row.container_tagged(
        "HierarchyFilterChip",
        hierarchy_filter_chip_style(*filter == mode),
        WidgetRole::Button,
        mode.tag().raw(),
        |chip| {
            chip.label_styled_passive(
                "HierarchyFilterLabel",
                mode.label(),
                10.5,
                if *filter == mode {
                    Color::rgba(0.88, 0.98, 1.0, 1.0)
                } else {
                    Color::rgba(0.70, 0.74, 0.82, 0.92)
                },
                TextAlign::Center,
                Style::new(),
            );
        },
    )
    .response
    .on_click(|| {
        *filter = mode;
    });
}

fn render_delete_icon(del_btn: &mut UiScope<'_>, has_selection: bool) {
    if has_selection {
        del_btn.label_styled_hover_passive(
            "DeleteSelectedIcon",
            "🗑",
            11.0,
            (Color::rgba(0.85, 0.88, 0.95, 1.0), Color::WHITE),
            TextAlign::Center,
            Style::new().width(24.0),
        );
    } else {
        del_btn.label_with_width(
            "🗑",
            24.0,
            11.0,
            Color::rgba(0.55, 0.58, 0.66, 0.70),
            TextAlign::Center,
        );
    }
}
