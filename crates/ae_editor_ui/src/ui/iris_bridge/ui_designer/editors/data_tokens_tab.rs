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
use super::super::types::{UiDesignerAssetKind, UiDesignerDraftInputs, UiDesignerHostAction};
pub use super::style_locale_section::make_loc_del_tag;
use super::style_locale_section::{
    emit_locale_scrollable_table, emit_style_rule_editor, emit_token_editor_row,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{
    UiBindingEditorState, UiBindingMode, UiConverterPreset, UiThemeLocEditorState,
    binding_mode_label, theme_mode_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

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
/// Tag cycling the binding target widget/property preset.
pub const UI_DESIGNER_TAG_BIND_TARGET: u64 = UiTag::from_str("ui_designer.bind.target").raw();
/// Tag saving `.aeuibind` bindings JSON via OS save dialog.
pub const UI_DESIGNER_TAG_BIND_SAVE: u64 = UiTag::from_str("ui_designer.bind.save").raw();
/// Tag loading `.aeuibind` bindings JSON via OS open dialog.
pub const UI_DESIGNER_TAG_BIND_LOAD: u64 = UiTag::from_str("ui_designer.bind.load").raw();
/// Tag cycling the active built-in theme mode (`Dark` / `Light` / `HighContrast`).
pub const UI_DESIGNER_TAG_THEME_CYCLE: u64 = UiTag::from_str("ui_designer.theme.cycle").raw();
/// Tag inserting or updating a localization entry from editable key/value draft fields.
pub const UI_DESIGNER_TAG_LOC_SET: u64 = UiTag::from_str("ui_designer.loc.set").raw();
/// Tag saving the active `.aeuitheme` asset via OS save dialog.
pub const UI_DESIGNER_TAG_THEME_SAVE: u64 = UiTag::from_str("ui_designer.theme.save").raw();
/// Tag reloading a `.aeuitheme` asset via OS open dialog.
pub const UI_DESIGNER_TAG_THEME_LOAD: u64 = UiTag::from_str("ui_designer.theme.load").raw();
/// Tag saving the active `.aeuistyle` asset via OS save dialog.
pub const UI_DESIGNER_TAG_STYLE_SAVE: u64 = UiTag::from_str("ui_designer.style.save").raw();
/// Tag reloading a `.aeuistyle` asset via OS open dialog.
pub const UI_DESIGNER_TAG_STYLE_LOAD: u64 = UiTag::from_str("ui_designer.style.load").raw();
/// Tag saving the active `.aeuiloc` asset via OS save dialog.
pub const UI_DESIGNER_TAG_LOC_SAVE: u64 = UiTag::from_str("ui_designer.loc.save").raw();
/// Tag reloading a `.aeuiloc` asset via OS open dialog.
pub const UI_DESIGNER_TAG_LOC_LOAD: u64 = UiTag::from_str("ui_designer.loc.load").raw();
/// Tag applying active theme tokens and locale entries onto visible ECS UI entities with Undo.
pub const UI_DESIGNER_TAG_TOKENS_APPLY_WORLD: u64 =
    UiTag::from_str("ui_designer.tokens.apply_world").raw();
/// Tag for the editable ViewModel name input field.
pub const UI_DESIGNER_TAG_BIND_VM_INPUT: u64 = UiTag::from_str("ui_designer.bind.vm_input").raw();
/// Tag for the editable source property path input field.
pub const UI_DESIGNER_TAG_BIND_PATH_INPUT: u64 =
    UiTag::from_str("ui_designer.bind.path_input").raw();
/// Tag for the editable localization key input field.
pub const UI_DESIGNER_TAG_LOC_KEY_INPUT: u64 = UiTag::from_str("ui_designer.loc.key_input").raw();
/// Tag for the editable localization template value input field.
pub const UI_DESIGNER_TAG_LOC_VAL_INPUT: u64 = UiTag::from_str("ui_designer.loc.val_input").raw();

const UI_DESIGNER_TAG_BIND_ROW_BASE: UiTag = UiTag::from_str("ui_designer.bind.row");
/// Tag exporting the active `.aeuiloc` table as RFC 4180 CSV.
pub const UI_DESIGNER_TAG_LOC_EXP_CSV: u64 = UiTag::from_str("ui_designer.loc.exp_csv").raw();
/// Tag importing a CSV translation table into `.aeuiloc`.
pub const UI_DESIGNER_TAG_LOC_IMP_CSV: u64 = UiTag::from_str("ui_designer.loc.imp_csv").raw();
/// Tag exporting the active `.aeuiloc` table as Gettext PO.
pub const UI_DESIGNER_TAG_LOC_EXP_PO: u64 = UiTag::from_str("ui_designer.loc.exp_po").raw();
/// Tag importing a Gettext PO translation table into `.aeuiloc`.
pub const UI_DESIGNER_TAG_LOC_IMP_PO: u64 = UiTag::from_str("ui_designer.loc.imp_po").raw();
/// Tag exporting the active `.aeuiloc` table as XLIFF 1.2.
pub const UI_DESIGNER_TAG_LOC_EXP_XLIFF: u64 = UiTag::from_str("ui_designer.loc.exp_xliff").raw();
/// Tag importing an XLIFF 1.2 translation table into `.aeuiloc`.
pub const UI_DESIGNER_TAG_LOC_IMP_XLIFF: u64 = UiTag::from_str("ui_designer.loc.imp_xliff").raw();

struct LocExchangeSpec {
    exp_label: &'static str,
    exp_tag: u64,
    imp_label: &'static str,
    imp_tag: u64,
    format: ae_assets::LocaleExchangeFormat,
}

const LOC_EXCHANGE_SPECS: &[LocExchangeSpec] = &[
    LocExchangeSpec {
        exp_label: "E.CSV",
        exp_tag: UI_DESIGNER_TAG_LOC_EXP_CSV,
        imp_label: "I.CSV",
        imp_tag: UI_DESIGNER_TAG_LOC_IMP_CSV,
        format: ae_assets::LocaleExchangeFormat::Csv,
    },
    LocExchangeSpec {
        exp_label: "E.PO",
        exp_tag: UI_DESIGNER_TAG_LOC_EXP_PO,
        imp_label: "I.PO",
        imp_tag: UI_DESIGNER_TAG_LOC_IMP_PO,
        format: ae_assets::LocaleExchangeFormat::Po,
    },
    LocExchangeSpec {
        exp_label: "E.XLF",
        exp_tag: UI_DESIGNER_TAG_LOC_EXP_XLIFF,
        imp_label: "I.XLF",
        imp_tag: UI_DESIGNER_TAG_LOC_IMP_XLIFF,
        format: ae_assets::LocaleExchangeFormat::Xliff,
    },
];

/// Deterministic semantic tag for binding row `idx`.
#[inline]
#[must_use]
pub const fn make_bind_row_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_BIND_ROW_BASE.indexed(idx as u64).raw()
}

fn add_binding_for_selection(
    selected: &[ae_ecs::Entity],
    bindings: &mut UiBindingEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if drafts.bind_view_model.text().trim().is_empty()
        || drafts.bind_source_path.text().trim().is_empty()
    {
        return;
    }
    selected.first().copied().into_iter().for_each(|entity| {
        bindings
            .add_binding(
                drafts.bind_view_model.text().trim(),
                drafts.bind_source_path.text().trim(),
                UiBindingMode::OneWay,
                bindings.target_preset.build_target(entity),
                UiConverterPreset::None,
            )
            .ok()
            .into_iter()
            .for_each(|_| notifier.tag_redraw(PanelId::UiDesigner));
    });
}

fn insert_locale_from_drafts(
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if theme_loc.set_locale_entry(drafts.locale_key.text().trim(), drafts.locale_value.text()) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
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
    drafts: &UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(
        ToolbarButton::new("+ Bind")
            .tag(UI_DESIGNER_TAG_BIND_ADD)
            .tooltip("Bind selected entity property using the ViewModel and Path fields below"),
    )
    .on_click(|| add_binding_for_selection(selected, bindings, drafts, notifier));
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
    bar.add(
        ToolbarButton::from_args(format_args!("Tgt: {}", bindings.target_preset.label()))
            .tag(UI_DESIGNER_TAG_BIND_TARGET)
            .tooltip("Cycle target widget and property for new bindings"),
    )
    .on_click(|| {
        bindings.cycle_target_preset();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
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
        ToolbarButton::new("Apply World")
            .tag(UI_DESIGNER_TAG_TOKENS_APPLY_WORLD)
            .tooltip("Apply active theme tokens and locale entries onto visible ECS UI entities"),
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::ApplyTokensToWorld,
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
    emit_data_tokens_io_buttons(bar, action_bus, notifier);
}

struct AssetIoPairSpec {
    save_label: &'static str,
    save_tag: u64,
    load_label: &'static str,
    load_tag: u64,
    kind: UiDesignerAssetKind,
}

const ASSET_IO_PAIRS: &[AssetIoPairSpec] = &[
    AssetIoPairSpec {
        save_label: "S.Thm",
        save_tag: UI_DESIGNER_TAG_THEME_SAVE,
        load_label: "L.Thm",
        load_tag: UI_DESIGNER_TAG_THEME_LOAD,
        kind: UiDesignerAssetKind::Theme,
    },
    AssetIoPairSpec {
        save_label: "S.Sty",
        save_tag: UI_DESIGNER_TAG_STYLE_SAVE,
        load_label: "L.Sty",
        load_tag: UI_DESIGNER_TAG_STYLE_LOAD,
        kind: UiDesignerAssetKind::Style,
    },
    AssetIoPairSpec {
        save_label: "S.Loc",
        save_tag: UI_DESIGNER_TAG_LOC_SAVE,
        load_label: "L.Loc",
        load_tag: UI_DESIGNER_TAG_LOC_LOAD,
        kind: UiDesignerAssetKind::Locale,
    },
    AssetIoPairSpec {
        save_label: "S.Bnd",
        save_tag: UI_DESIGNER_TAG_BIND_SAVE,
        load_label: "L.Bnd",
        load_tag: UI_DESIGNER_TAG_BIND_LOAD,
        kind: UiDesignerAssetKind::Binding,
    },
];

fn emit_asset_io_pair(
    bar: &mut UiScope<'_>,
    spec: &AssetIoPairSpec,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    bar.add(ToolbarButton::new(spec.save_label).tag(spec.save_tag))
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::OpenSaveDialog(spec.kind),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    bar.add(ToolbarButton::new(spec.load_label).tag(spec.load_tag))
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::OpenLoadDialog(spec.kind),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_data_tokens_io_buttons(
    bar: &mut UiScope<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    ASSET_IO_PAIRS
        .iter()
        .for_each(|spec| emit_asset_io_pair(bar, spec, action_bus, notifier));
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

fn emit_bindings_draft_row(col: &mut UiScope<'_>, drafts: &mut UiDesignerDraftInputs) {
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.bind_view_model)
                .placeholder("ViewModel")
                .width(120.0)
                .tag(UI_DESIGNER_TAG_BIND_VM_INPUT),
        );
        r.add(
            TextInputField::new(&mut drafts.bind_source_path)
                .placeholder("source.path")
                .width(160.0)
                .tag(UI_DESIGNER_TAG_BIND_PATH_INPUT),
        );
    });
}

fn emit_bindings_column(
    row: &mut UiScope<'_>,
    bindings: &mut UiBindingEditorState,
    drafts: &mut UiDesignerDraftInputs,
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
            emit_bindings_draft_row(col, drafts);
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

fn emit_locale_draft_row(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.locale_key)
                .placeholder("loc.key")
                .width(105.0)
                .tag(UI_DESIGNER_TAG_LOC_KEY_INPUT),
        );
        r.add(
            TextInputField::new(&mut drafts.locale_value)
                .placeholder("Text")
                .width(105.0)
                .tag(UI_DESIGNER_TAG_LOC_VAL_INPUT),
        );
        r.add(
            ToolbarButton::new("Set")
                .tag(UI_DESIGNER_TAG_LOC_SET)
                .tooltip("Insert or update localization key/value in .aeuiloc table"),
        )
        .on_click(|| insert_locale_from_drafts(theme_loc, drafts, notifier));
    });
}

fn emit_loc_exchange_pair(
    r: &mut UiScope<'_>,
    spec: &LocExchangeSpec,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    r.add(ToolbarButton::new(spec.exp_label).tag(spec.exp_tag))
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::LocaleExchangeExportDialog(spec.format),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    r.add(ToolbarButton::new(spec.imp_label).tag(spec.imp_tag))
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::LocaleExchangeImportDialog(spec.format),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_loc_exchange_row(
    col: &mut UiScope<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        LOC_EXCHANGE_SPECS
            .iter()
            .for_each(|spec| emit_loc_exchange_pair(r, spec, action_bus, notifier));
    });
}

fn emit_tokens_loc_column(
    row: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    row.container_named(
        "UiTokensLocCol",
        Style::new()
            .width(304.0)
            .flex_shrink(0.0)
            .flex_col()
            .min_height(0.0)
            .gap(3.0)
            .padding_insets(Insets::new(4.0, 8.0, 4.0, 8.0))
            .border(1.0, Color::rgba(0.16, 0.19, 0.26, 0.75)),
        |col| {
            col.scroll_area(
                "UiTokensLocScroll",
                UiTag::from_str("ui_designer.tokens.scroll").raw(),
                None,
                |s| emit_tokens_loc_inner(s, theme_loc, drafts, action_bus, notifier),
            );
        },
    );
}

fn emit_tokens_loc_inner(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        col,
        "UiTokensHeader",
        "THEME, STYLE & LOCALE",
        10.0,
        Color::rgba(0.68, 0.74, 0.86, 0.95),
    );
    emit_theme_stats(col, theme_loc);
    emit_token_editor_row(col, theme_loc, drafts, notifier);
    col.divider_themed();
    emit_style_rule_editor(col, theme_loc, drafts, notifier);
    col.divider_themed();
    emit_locale_stats(col, theme_loc);
    emit_loc_exchange_row(col, action_bus, notifier);
    emit_locale_draft_row(col, theme_loc, drafts, notifier);
    emit_locale_scrollable_table(col, theme_loc, notifier);
}

/// Renders the Data Binding / Theme Tokens / `.aeuiloc` body inside the Logic dock.
pub(super) fn emit_data_tokens_body(
    panel: &mut UiScope<'_>,
    bindings: &mut UiBindingEditorState,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    panel.container_named(
        "UiDataTokensRow",
        Style::new().flex_row().flex_grow(1.0).min_height(0.0),
        |row| {
            emit_bindings_column(row, bindings, drafts, notifier);
            emit_tokens_loc_column(row, theme_loc, drafts, action_bus, notifier);
        },
    );
}
