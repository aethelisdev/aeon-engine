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
use crate::ui::iris_bridge::icons::{ICON_REDO, ICON_UNDO};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{
    UiBindingEditorState, UiBindingMode, UiConverterPreset, UiThemeLocEditorState,
    binding_mode_label, theme_mode_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_BIND_ADD, UI_DESIGNER_TAG_BIND_CONV, UI_DESIGNER_TAG_BIND_DEL,
    UI_DESIGNER_TAG_BIND_LOAD, UI_DESIGNER_TAG_BIND_MODE, UI_DESIGNER_TAG_BIND_PATH_INPUT,
    UI_DESIGNER_TAG_BIND_SAVE, UI_DESIGNER_TAG_BIND_TARGET, UI_DESIGNER_TAG_BIND_VM_INPUT,
    UI_DESIGNER_TAG_LOC_EXP_CSV, UI_DESIGNER_TAG_LOC_EXP_PO, UI_DESIGNER_TAG_LOC_EXP_XLIFF,
    UI_DESIGNER_TAG_LOC_IMP_CSV, UI_DESIGNER_TAG_LOC_IMP_PO, UI_DESIGNER_TAG_LOC_IMP_XLIFF,
    UI_DESIGNER_TAG_LOC_KEY_INPUT, UI_DESIGNER_TAG_LOC_LOAD, UI_DESIGNER_TAG_LOC_SAVE,
    UI_DESIGNER_TAG_LOC_SET, UI_DESIGNER_TAG_LOC_VAL_INPUT, UI_DESIGNER_TAG_LOGIC_TAB_DATA,
    UI_DESIGNER_TAG_STYLE_LOAD, UI_DESIGNER_TAG_STYLE_SAVE, UI_DESIGNER_TAG_THEME_CYCLE,
    UI_DESIGNER_TAG_THEME_LOAD, UI_DESIGNER_TAG_THEME_SAVE, UI_DESIGNER_TAG_TOKENS_APPLY_WORLD,
    make_bind_row_tag, make_bind_toggle_tag,
};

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
        ToolbarButton::new("")
            .icon(ICON_UNDO)
            .tag(crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_DATA_UNDO)
            .tooltip("Undo binding or theme/locale edit"),
    )
    .on_click(|| {
        if bindings.undo() || theme_loc.undo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
    bar.add(
        ToolbarButton::new("")
            .icon(ICON_REDO)
            .tag(crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_DATA_REDO)
            .tooltip("Redo binding or theme/locale edit"),
    )
    .on_click(|| {
        if bindings.redo() || theme_loc.redo() {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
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
    col.row(|r| {
        r.add(
            ToolbarButton::new(if bindings.bindings[idx].enabled {
                "●"
            } else {
                "○"
            })
            .active(bindings.bindings[idx].enabled)
            .tag(make_bind_toggle_tag(idx))
            .tooltip("Toggle binding enabled/disabled"),
        )
        .on_click(|| {
            bindings.bindings[idx].enabled = !bindings.bindings[idx].enabled;
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(
            ToolbarButton::from_args(format_args!(
                "[{}] {} ({} / {})",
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
                crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_TOKENS_SCROLL,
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
    col.divider_themed();
    super::locale_overrides_section::emit_locale_asset_overrides_section(
        col, theme_loc, drafts, notifier,
    );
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
