// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # UI Designer Data Binding, Theme/Token & Localization Tab
//!
//! Renders the third tab inside the bottom Logic dock for authoring MVVM [`UiBinding`] entries
//! with converter presets, switching/inspecting live `.aeuitheme` / `.aeuistyle` tokens, and
//! inspecting `.aeuiloc` localization entries using pure declarative [`UiScope`] expressions.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::panes::audit::label_text;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{
    UiBindingEditorState, UiBindingMode, UiBindingTarget, UiConverterPreset, UiThemeLocEditorState,
    binding_mode_label, theme_mode_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

/// Tag switching the Logic dock to the Data Binding / Theme Tokens / Locale tab.
pub const UI_DESIGNER_TAG_LOGIC_TAB_DATA: u64 = UiTag::from_str("ui_designer.logic.tab_data").raw();
/// Tag adding a sample MVVM binding targeting the currently selected entity.
pub const UI_DESIGNER_TAG_BIND_ADD: u64 = UiTag::from_str("ui_designer.bind.add").raw();
/// Tag removing the selected MVVM binding entry.
pub const UI_DESIGNER_TAG_BIND_DEL: u64 = UiTag::from_str("ui_designer.bind.del").raw();
/// Tag cycling the selected binding's synchronization mode.
pub const UI_DESIGNER_TAG_BIND_MODE: u64 = UiTag::from_str("ui_designer.bind.mode").raw();
/// Tag cycling the selected binding's value converter preset.
pub const UI_DESIGNER_TAG_BIND_CONV: u64 = UiTag::from_str("ui_designer.bind.conv").raw();
/// Tag cycling the active built-in theme mode (`Dark` / `Light` / `HighContrast`).
pub const UI_DESIGNER_TAG_THEME_CYCLE: u64 = UiTag::from_str("ui_designer.theme.cycle").raw();
/// Tag adding a starter localization entry (`"menu.title"`) for quick table authoring.
pub const UI_DESIGNER_TAG_LOC_ADD_SAMPLE: u64 = UiTag::from_str("ui_designer.loc.add_sample").raw();

const UI_DESIGNER_TAG_BIND_ROW_BASE: UiTag = UiTag::from_str("ui_designer.bind.row");

/// Deterministic semantic tag for binding row `idx`.
#[inline]
#[must_use]
pub const fn make_bind_row_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_BIND_ROW_BASE.indexed(idx as u64).raw()
}

fn default_text_binding_target(entity: ae_ecs::Entity) -> UiBindingTarget {
    UiBindingTarget::WidgetProperty {
        entity,
        widget_type: "UiText".to_string(),
        property: "text".to_string(),
    }
}

fn add_binding_for_selection(
    selected: &[ae_ecs::Entity],
    bindings: &mut UiBindingEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    selected.first().copied().into_iter().for_each(|entity| {
        bindings
            .add_binding(
                "HudVM",
                "player.value",
                UiBindingMode::OneWay,
                default_text_binding_target(entity),
                UiConverterPreset::None,
            )
            .ok()
            .into_iter()
            .for_each(|_| notifier.tag_redraw(PanelId::UiDesigner));
    });
}

fn remove_selected_binding(
    bindings: &mut UiBindingEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bindings.selected_idx.into_iter().for_each(|idx| {
        bindings.remove_binding(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn cycle_selected_binding_mode(
    bindings: &mut UiBindingEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bindings.selected_idx.into_iter().for_each(|idx| {
        bindings.cycle_mode(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn cycle_selected_binding_converter(
    bindings: &mut UiBindingEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bindings.selected_idx.into_iter().for_each(|idx| {
        bindings.cycle_converter(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

/// Renders header action buttons for the Data Binding / Theme / Locale tab.
pub(super) fn emit_data_tokens_controls(
    bar: &mut UiScope<'_>,
    selected: &[ae_ecs::Entity],
    bindings: &mut UiBindingEditorState,
    theme_loc: &mut UiThemeLocEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(
        ToolbarButton::new("+ Bind")
            .tag(UI_DESIGNER_TAG_BIND_ADD)
            .tooltip("Bind selected entity property to HudVM player.value"),
    )
    .on_click(|| add_binding_for_selection(selected, bindings, notifier));
    bar.add(
        ToolbarButton::new("- Bind")
            .tag(UI_DESIGNER_TAG_BIND_DEL)
            .tooltip("Remove selected binding"),
    )
    .on_click(|| remove_selected_binding(bindings, notifier));
    bar.add(
        ToolbarButton::new("Mode")
            .tag(UI_DESIGNER_TAG_BIND_MODE)
            .tooltip("Cycle binding sync mode (OneWay / TwoWay / ToSource / OneTime)"),
    )
    .on_click(|| cycle_selected_binding_mode(bindings, notifier));
    bar.add(
        ToolbarButton::new("Conv")
            .tag(UI_DESIGNER_TAG_BIND_CONV)
            .tooltip("Cycle converter chain preset"),
    )
    .on_click(|| cycle_selected_binding_converter(bindings, notifier));
    bar.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    bar.add(
        ToolbarButton::from_args(format_args!(
            "Theme: {}",
            theme_mode_label(&theme_loc.theme.mode)
        ))
        .tag(UI_DESIGNER_TAG_THEME_CYCLE)
        .tooltip("Cycle built-in theme palette (Dark / Light / HighContrast)"),
    )
    .on_click(|| {
        theme_loc.cycle_builtin_theme();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    bar.add(
        ToolbarButton::new("+ Loc")
            .tag(UI_DESIGNER_TAG_LOC_ADD_SAMPLE)
            .tooltip("Insert sample localization key into active .aeuiloc table"),
    )
    .on_click(|| {
        theme_loc.set_locale_entry("menu.title", "Title");
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_binding_row(
    col: &mut UiScope<'_>,
    idx: usize,
    bindings: &mut UiBindingEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.add(
        ToolbarButton::from_args(format_args!(
            "{} [{}] {} ({} / {})",
            if bindings.bindings[idx].enabled {
                "●"
            } else {
                "○"
            },
            bindings.bindings[idx].view_model,
            bindings.bindings[idx].source_path.as_str(),
            binding_mode_label(bindings.bindings[idx].mode),
            UiConverterPreset::from_chain(&bindings.bindings[idx].converters).label(),
        ))
        .active(bindings.selected_idx == Some(idx))
        .tag(make_bind_row_tag(idx)),
    )
    .on_click(|| {
        bindings.selected_idx = Some(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_bindings_empty(col: &mut UiScope<'_>) {
    label_text(
        col,
        "UiBindEmpty",
        "Select an entity and click + Bind.",
        10.0,
        Color::rgba(0.56, 0.62, 0.72, 0.90),
    );
}

fn emit_bindings_column(
    row: &mut UiScope<'_>,
    bindings: &mut UiBindingEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.container_named(
        "UiBindingsCol",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
            .min_width(0.0)
            .gap(3.0)
            .padding_insets(Insets::new(4.0, 6.0, 4.0, 6.0)),
        |col| {
            label_text(
                col,
                "UiBindingsTitle",
                "BINDINGS (MVVM)",
                10.0,
                Color::rgba(0.68, 0.74, 0.86, 0.95),
            );
            col.when(bindings.bindings.is_empty(), emit_bindings_empty);
            (0..bindings.bindings.len())
                .for_each(|idx| emit_binding_row(col, idx, bindings, notifier));
        },
    );
}

fn emit_theme_stats(col: &mut UiScope<'_>, theme_loc: &UiThemeLocEditorState) {
    label_text(
        col,
        "UiThemeStats",
        StackString::<48>::from_args(format_args!(
            "Theme: {} · {} tokens · rev {}",
            theme_mode_label(&theme_loc.theme.mode),
            theme_loc.theme.tokens.len(),
            theme_loc.dirty_revision,
        ))
        .as_str(),
        10.0,
        Color::rgba(0.68, 0.86, 0.96, 0.95),
    );
}

fn emit_locale_stats(col: &mut UiScope<'_>, theme_loc: &UiThemeLocEditorState) {
    label_text(
        col,
        "UiLocaleStats",
        StackString::<48>::from_args(format_args!(
            "Locale: {} · {} keys · rev {}",
            theme_loc.locale.locale,
            theme_loc.locale.entries.len(),
            theme_loc.locale.revision,
        ))
        .as_str(),
        10.0,
        Color::rgba(0.72, 0.88, 0.76, 0.95),
    );
}

const MAX_LOCALE_PREVIEW_ROWS: usize = 4;

fn emit_locale_preview(col: &mut UiScope<'_>, theme_loc: &UiThemeLocEditorState) {
    theme_loc
        .locale
        .entries
        .iter()
        .take(MAX_LOCALE_PREVIEW_ROWS)
        .for_each(|(key, val)| {
            label_text(
                col,
                "UiLocaleEntry",
                StackString::<96>::from_args(format_args!("{key} = {val}")).as_str(),
                10.0,
                Color::rgba(0.66, 0.74, 0.80, 0.90),
            );
        });
}

fn emit_tokens_loc_column(row: &mut UiScope<'_>, theme_loc: &UiThemeLocEditorState) {
    row.container_named(
        "UiTokensLocCol",
        Style::new()
            .width(260.0)
            .flex_shrink(0.0)
            .flex_col()
            .gap(4.0)
            .padding_insets(Insets::new(4.0, 8.0, 4.0, 8.0))
            .border(1.0, Color::rgba(0.16, 0.19, 0.26, 0.75)),
        |col| {
            label_text(
                col,
                "UiTokensHeader",
                "THEME & LOCALE",
                10.0,
                Color::rgba(0.68, 0.74, 0.86, 0.95),
            );
            emit_theme_stats(col, theme_loc);
            emit_locale_stats(col, theme_loc);
            emit_locale_preview(col, theme_loc);
        },
    );
}

/// Renders the Data Binding / Theme Tokens / `.aeuiloc` body inside the Logic dock.
pub(super) fn emit_data_tokens_body(
    panel: &mut UiScope<'_>,
    bindings: &mut UiBindingEditorState,
    theme_loc: &mut UiThemeLocEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named(
        "UiDataTokensRow",
        Style::new().flex_row().flex_grow(1.0).min_height(0.0),
        |row| {
            emit_bindings_column(row, bindings, notifier);
            emit_tokens_loc_column(row, theme_loc);
        },
    );
}
