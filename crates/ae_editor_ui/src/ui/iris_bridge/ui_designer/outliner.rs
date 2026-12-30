// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Outliner Side Pane
//!
//! Pure declarative UI element hierarchy listing supporting case-insensitive filtering,
//! multi-selection (`Ctrl`/`Shift` click), undoable visibility toggles, and drag locks
//! with zero `let` bindings and flat helper decomposition (`<= 4` indentation levels).

use super::panes::audit::side_pane_style;
use super::panes::splitter::emit_vertical_pane_splitter;
use super::tags::{
    UI_DESIGNER_TAG_LOCK_REDO, UI_DESIGNER_TAG_LOCK_UNDO, UI_DESIGNER_TAG_SPLIT_OUTLINER,
};
use super::types::{
    UI_DESIGNER_TAG_OUTLINER_PANEL, UI_DESIGNER_TAG_OUTLINER_SCROLL,
    UI_DESIGNER_TAG_OUTLINER_SEARCH, UI_DESIGNER_TAG_OUTLINER_SEARCH_CLEAR, UiDesignerPanelState,
    UiDesignerState, make_outliner_eye_tag, make_outliner_lock_tag, make_outliner_row_tag,
};
use crate::ui::iris_bridge::icons::{ICON_EYE_CLOSED, ICON_EYE_OPEN, ICON_LOCK, ICON_UNLOCK};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::UiElement;
use ae_uidesign::{UiOutlinerRow, collect_ui_outliner_rows};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

struct OutlinerEmitCtx<'a> {
    world: &'a ae_ecs::World,
    selected: &'a [ae_ecs::Entity],
    state: &'a mut UiDesignerState,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

#[must_use]
fn outliner_panel_style(width: f32) -> Style {
    side_pane_style(width)
}

#[must_use]
fn outliner_header_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::SpaceBetween)
        .padding_insets(Insets::new(6.0, 8.0, 4.0, 8.0))
        .gap(4.0)
}

#[must_use]
fn outliner_row_style(is_selected: bool, row_index: usize, depth: usize) -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .height(24.0)
        .gap(4.0)
        .padding_insets(Insets::new(
            0.0,
            6.0,
            0.0,
            6.0 + (depth.min(8) as f32) * 12.0,
        ))
        .border(1.0, outliner_row_border(is_selected))
        .background(outliner_row_bg(is_selected, row_index))
        .hover_background(outliner_row_hover_bg(is_selected))
}

#[must_use]
const fn outliner_row_bg(is_selected: bool, row_index: usize) -> Color {
    if is_selected {
        Color::rgba(0.0, 0.35, 0.50, 0.75)
    } else if row_index.is_multiple_of(2) {
        Color::rgba(0.045, 0.050, 0.065, 0.70)
    } else {
        Color::rgba(0.080, 0.090, 0.120, 0.90)
    }
}

#[must_use]
const fn outliner_row_border(is_selected: bool) -> Color {
    if is_selected {
        Color::rgba(0.0, 0.85, 1.0, 0.80)
    } else {
        Color::rgba(0.0, 0.0, 0.0, 0.0)
    }
}

#[must_use]
const fn outliner_row_hover_bg(is_selected: bool) -> Color {
    if is_selected {
        Color::rgba(0.04, 0.42, 0.60, 0.88)
    } else {
        Color::rgba(0.14, 0.18, 0.26, 0.65)
    }
}

#[must_use]
fn outliner_left_group_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(5.0)
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .min_width(0.0)
        .clip_children(true)
}

#[must_use]
fn outliner_actions_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(2.0)
        .flex_shrink(0.0)
}

#[must_use]
const fn outliner_kind_color(item: &UiOutlinerRow) -> Color {
    if item.is_world_space_canvas {
        Color::rgba(0.95, 0.72, 0.28, 0.95)
    } else if item.is_canvas {
        Color::rgba(0.28, 0.86, 0.98, 0.95)
    } else if item.effectively_visible {
        Color::rgba(0.52, 0.64, 0.80, 0.88)
    } else {
        Color::rgba(0.40, 0.44, 0.52, 0.65)
    }
}

#[must_use]
fn outliner_icon_btn_style(active: bool) -> Style {
    Style::new()
        .width(20.0)
        .height(20.0)
        .flex_shrink(0.0)
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .border_radius(3.0)
        .background(outliner_icon_btn_bg(active))
        .hover_background(Color::rgba(0.28, 0.33, 0.44, 0.95))
}

#[must_use]
const fn outliner_icon_btn_bg(active: bool) -> Color {
    if active {
        Color::rgba(0.24, 0.28, 0.38, 0.85)
    } else {
        Color::rgba(0.0, 0.0, 0.0, 0.0)
    }
}

#[must_use]
const fn outliner_row_text_color(visible: bool) -> Color {
    if visible {
        Color::rgba(0.90, 0.92, 0.96, 1.0)
    } else {
        Color::rgba(0.50, 0.54, 0.62, 0.80)
    }
}

fn passive_label(scope: &mut UiScope<'_>, name: &str, text: &str, size: f32, color: Color) {
    scope.label_styled_passive(name, text, size, color, TextAlign::Left, Style::new());
}

#[must_use]
const fn eye_icon_uv(visible: bool) -> [f32; 4] {
    if visible {
        ICON_EYE_OPEN
    } else {
        ICON_EYE_CLOSED
    }
}

#[must_use]
const fn eye_icon_color(effectively_visible: bool) -> Color {
    if !effectively_visible {
        Color::WHITE
    } else {
        Color::rgba(0.86, 0.90, 0.96, 0.92)
    }
}

fn emit_visibility_toggle(
    row: &mut UiScope<'_>,
    item: &UiOutlinerRow,
    ctx: &mut OutlinerEmitCtx<'_>,
) {
    row.container_tagged(
        "UiOutlinerEyeBtn",
        outliner_icon_btn_style(!item.visible),
        WidgetRole::Button,
        make_outliner_eye_tag(item.entity),
        |btn| {
            btn.icon_hover(
                eye_icon_uv(item.visible),
                eye_icon_color(item.effectively_visible),
                Color::WHITE,
                14.0,
            );
        },
    )
    .response
    .on_click(|| emit_toggle_ui_visibility(item.entity, ctx));
}

#[must_use]
const fn lock_icon_uv(locked: bool) -> [f32; 4] {
    if locked { ICON_LOCK } else { ICON_UNLOCK }
}

fn emit_toggle_ui_visibility(entity: ae_ecs::Entity, ctx: &mut OutlinerEmitCtx<'_>) {
    ctx.world
        .get_copied::<UiElement>(entity)
        .ok()
        .into_iter()
        .for_each(|elem| emit_visibility_commit(entity, elem, ctx));
}

fn emit_visibility_commit(entity: ae_ecs::Entity, elem: UiElement, ctx: &mut OutlinerEmitCtx<'_>) {
    ctx.action_bus.emit(EngineUiAction::commit_component_modify(
        entity,
        "UiElement",
        &elem,
        &UiElement {
            visible: !elem.visible,
            ..elem
        },
    ));
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn emit_lock_toggle(row: &mut UiScope<'_>, item: &UiOutlinerRow, ctx: &mut OutlinerEmitCtx<'_>) {
    row.container_tagged(
        "UiOutlinerLockBtn",
        outliner_icon_btn_style(item.locked),
        WidgetRole::Button,
        make_outliner_lock_tag(item.entity),
        |btn| {
            btn.icon_hover_named(
                "Lock",
                lock_icon_uv(item.locked),
                eye_icon_color(!item.locked),
                Color::WHITE,
                12.0,
            );
        },
    )
    .response
    .on_click(|| {
        ctx.state.toggle_lock(item.entity);
        ctx.notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_outliner_row(
    scope: &mut UiScope<'_>,
    item: &UiOutlinerRow,
    row_index: usize,
    ctrl_held: bool,
    shift_held: bool,
    ctx: &mut OutlinerEmitCtx<'_>,
) {
    scope
        .container_tagged(
            "UiOutlinerRow",
            outliner_row_style(ctx.selected.contains(&item.entity), row_index, item.depth),
            WidgetRole::Button,
            make_outliner_row_tag(item.entity),
            |row| emit_outliner_row_body(row, item, ctx),
        )
        .response
        .on_click(|| emit_outliner_select(item.entity, ctrl_held, shift_held, ctx));
}

fn emit_outliner_row_left(row: &mut UiScope<'_>, item: &UiOutlinerRow) {
    row.container_named("UiOutlinerLeft", outliner_left_group_style(), |left| {
        passive_label(
            left,
            "UiOutlinerName",
            item.name.as_str(),
            12.0,
            outliner_row_text_color(item.effectively_visible),
        );
        passive_label(
            left,
            "UiOutlinerKind",
            item.kind_label,
            10.0,
            outliner_kind_color(item),
        );
    });
}

fn emit_outliner_row_body(
    row: &mut UiScope<'_>,
    item: &UiOutlinerRow,
    ctx: &mut OutlinerEmitCtx<'_>,
) {
    emit_outliner_row_left(row, item);
    if !item.is_canvas {
        row.container_named("UiOutlinerActions", outliner_actions_style(), |acts| {
            emit_visibility_toggle(acts, item, ctx);
            emit_lock_toggle(acts, item, ctx);
        });
    }
}

fn emit_outliner_select(
    entity: ae_ecs::Entity,
    ctrl_held: bool,
    shift_held: bool,
    ctx: &mut OutlinerEmitCtx<'_>,
) {
    ctx.action_bus.emit(if shift_held {
        EngineUiAction::SelectEntityRange {
            ordered: collect_ui_outliner_rows(ctx.world, ctx.state)
                .into_iter()
                .map(|r| r.entity)
                .collect(),
            target: entity,
        }
    } else if ctrl_held {
        EngineUiAction::ToggleSelectEntity(entity)
    } else {
        EngineUiAction::SelectEntity(Some(entity))
    });
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn emit_outliner_rows(scope: &mut UiScope<'_>, ctx: &mut OutlinerEmitCtx<'_>) {
    for (row_index, item) in collect_ui_outliner_rows(ctx.world, ctx.state)
        .into_iter()
        .enumerate()
    {
        emit_outliner_row(
            scope,
            &item,
            row_index,
            scope.modifiers().ctrl,
            scope.modifiers().shift,
            ctx,
        );
    }
}

/// Renders the declarative UI Outliner pane beside the virtual canvas when `state.show_outliner` is `true`.
pub fn build_ui_outliner_panel(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    designer: &mut UiDesignerPanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !state.show_outliner {
        return;
    }
    scope.auto_sync_text_input(
        UI_DESIGNER_TAG_OUTLINER_SEARCH,
        Some(UI_DESIGNER_TAG_OUTLINER_SEARCH_CLEAR),
        &mut designer.outliner_search_input,
    );
    state.outliner_search.clear();
    state
        .outliner_search
        .push_str(designer.outliner_search_input.text());
    scope.container_tagged(
        "UiDesignerOutliner",
        outliner_panel_style(designer.pane_widths.outliner),
        WidgetRole::Default,
        UI_DESIGNER_TAG_OUTLINER_PANEL,
        |panel| {
            emit_outliner_header(
                panel,
                world,
                state,
                &mut designer.outliner_search_input,
                notifier,
            );
            emit_outliner_scroll(panel, world, selected, state, action_bus, notifier);
        },
    );
    emit_vertical_pane_splitter(
        scope,
        UI_DESIGNER_TAG_SPLIT_OUTLINER,
        &mut designer.pane_widths.outliner,
        false,
        notifier,
    );
}

fn emit_outliner_count_badge(hdr: &mut UiScope<'_>, count: usize) {
    passive_label(
        hdr,
        "UiOutlinerCount",
        StackString::<16>::from_args(format_args!("{count}")).as_str(),
        10.0,
        Color::rgba(0.45, 0.80, 0.95, 0.95),
    );
}

fn emit_outliner_search_field(wrap: &mut UiScope<'_>, search_input: &mut TextInputState) {
    wrap.add(
        TextInputField::new(search_input)
            .placeholder("Filter UI...")
            .width(0.0)
            .icon(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SEARCH))
            .clearable(true)
            .tag(UI_DESIGNER_TAG_OUTLINER_SEARCH)
            .clear_tag(UI_DESIGNER_TAG_OUTLINER_SEARCH_CLEAR),
    );
}

fn emit_outliner_header(
    panel: &mut UiScope<'_>,
    world: &ae_ecs::World,
    state: &mut UiDesignerState,
    search_input: &mut TextInputState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named("UiOutlinerHeader", outliner_header_style(), |hdr| {
        passive_label(
            hdr,
            "UiOutlinerTitle",
            "UI OUTLINER",
            10.5,
            Color::rgba(0.80, 0.86, 0.96, 0.96),
        );
        hdr.add(
            ToolbarButton::new("<")
                .width(22.0)
                .tag(UI_DESIGNER_TAG_LOCK_UNDO)
                .tooltip("Undo last outliner lock toggle"),
        )
        .on_click(|| {
            if state.undo_lock() {
                notifier.tag_redraw(PanelId::UiDesigner);
            }
        });
        hdr.add(
            ToolbarButton::new(">")
                .width(22.0)
                .tag(UI_DESIGNER_TAG_LOCK_REDO)
                .tooltip("Redo outliner lock toggle"),
        )
        .on_click(|| {
            if state.redo_lock() {
                notifier.tag_redraw(PanelId::UiDesigner);
            }
        });
        emit_outliner_count_badge(hdr, collect_ui_outliner_rows(world, state).len());
    });
    panel.container_named(
        "UiOutlinerSearchWrap",
        Style::new().padding_insets(Insets::new(0.0, 6.0, 6.0, 6.0)),
        |wrap| emit_outliner_search_field(wrap, search_input),
    );
}

fn emit_outliner_scroll(
    panel: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.scroll_area(
        "UiOutlinerScroll",
        UI_DESIGNER_TAG_OUTLINER_SCROLL,
        None,
        |scroll| emit_outliner_scroll_body(scroll, world, selected, state, action_bus, notifier),
    );
}

fn emit_outliner_scroll_body(
    scroll: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_outliner_rows(
        scroll,
        &mut OutlinerEmitCtx {
            world,
            selected,
            state,
            action_bus,
            notifier,
        },
    );
}
