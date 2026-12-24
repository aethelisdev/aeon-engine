// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editable `.aeuitheme` tokens, `.aeuistyle` single-rule authoring, and scrollable full
//! `.aeuiloc` string table rows inside the Data & Tokens tab.

use super::super::panes::audit::label_text;
use super::super::types::UiDesignerDraftInputs;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{
    UiStyleDeclValue, UiThemeLocEditorState, parse_token_value_text, style_property_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

/// Tag for the `.aeuitheme` token key input field.
pub const UI_DESIGNER_TAG_TOKEN_KEY_INPUT: u64 =
    UiTag::from_str("ui_designer.theme.token_key").raw();
/// Tag for the `.aeuitheme` token literal value input field.
pub const UI_DESIGNER_TAG_TOKEN_VAL_INPUT: u64 =
    UiTag::from_str("ui_designer.theme.token_val").raw();
/// Tag applying the token key/value draft via `ThemeLocEditorState::set_token`.
pub const UI_DESIGNER_TAG_TOKEN_SET: u64 = UiTag::from_str("ui_designer.theme.token_set").raw();
/// Tag for the `.aeuistyle` selector input field.
pub const UI_DESIGNER_TAG_STYLE_SEL_INPUT: u64 =
    UiTag::from_str("ui_designer.style.selector").raw();
/// Tag for the `.aeuistyle` declaration literal value input field.
pub const UI_DESIGNER_TAG_STYLE_VAL_INPUT: u64 = UiTag::from_str("ui_designer.style.value").raw();
/// Tag cycling the property lane edited by `.aeuistyle` rule controls.
pub const UI_DESIGNER_TAG_STYLE_PROP_CYCLE: u64 =
    UiTag::from_str("ui_designer.style.prop_cycle").raw();
/// Tag appending a validated `.aeuistyle` rule from draft fields.
pub const UI_DESIGNER_TAG_STYLE_ADD_RULE: u64 = UiTag::from_str("ui_designer.style.add_rule").raw();
/// Tag updating the selected `.aeuistyle` rule selector/declaration.
pub const UI_DESIGNER_TAG_STYLE_UPDATE_RULE: u64 =
    UiTag::from_str("ui_designer.style.update_rule").raw();
/// Tag deleting the selected `.aeuistyle` rule.
pub const UI_DESIGNER_TAG_STYLE_DEL_RULE: u64 = UiTag::from_str("ui_designer.style.del_rule").raw();
/// Tag for the scrollable full `.aeuiloc` entries viewport.
pub const UI_DESIGNER_TAG_LOC_SCROLL: u64 = UiTag::from_str("ui_designer.loc.scroll").raw();

const UI_DESIGNER_TAG_STYLE_RULE_BASE: UiTag = UiTag::from_str("ui_designer.style.rule");
const UI_DESIGNER_TAG_LOC_DEL_BASE: UiTag = UiTag::from_str("ui_designer.loc.del");

/// Deterministic semantic tag selecting `.aeuistyle` rule `idx`.
#[inline]
#[must_use]
pub const fn make_style_rule_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_STYLE_RULE_BASE.indexed(idx as u64).raw()
}

/// Deterministic semantic tag deleting localization row `idx`.
#[inline]
#[must_use]
pub const fn make_loc_del_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_LOC_DEL_BASE.indexed(idx as u64).raw()
}

fn apply_token_draft(
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    parse_token_value_text(drafts.token_value.text())
        .into_iter()
        .for_each(|val| {
            theme_loc
                .set_token(drafts.token_key.text().trim(), val)
                .ok()
                .into_iter()
                .for_each(|()| notifier.tag_redraw(PanelId::UiDesigner));
        });
}

fn commit_new_style_rule(
    theme_loc: &mut UiThemeLocEditorState,
    selector: &str,
    val: ae_uidesign::UiTokenValue,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if theme_loc
        .add_style_rule(selector.trim(), theme_loc.next_style_property, val)
        .is_ok()
    {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn add_style_rule_from_drafts(
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    parse_token_value_text(drafts.style_value.text())
        .into_iter()
        .for_each(|val| {
            commit_new_style_rule(theme_loc, drafts.style_selector.text(), val, notifier)
        });
}

fn apply_style_decl(
    theme_loc: &mut UiThemeLocEditorState,
    idx: usize,
    val: ae_uidesign::UiTokenValue,
) {
    theme_loc
        .set_style_rule_decl(
            idx,
            theme_loc.next_style_property,
            UiStyleDeclValue::Literal(val),
        )
        .ok();
}

fn apply_style_selector(theme_loc: &mut UiThemeLocEditorState, idx: usize, raw: &str) {
    if !raw.trim().is_empty() {
        theme_loc.update_style_rule_selector(idx, raw.trim()).ok();
    }
}

fn update_selected_style_rule(
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    theme_loc
        .selected_style_rule_idx
        .into_iter()
        .for_each(|idx| {
            apply_style_selector(theme_loc, idx, drafts.style_selector.text());
            parse_token_value_text(drafts.style_value.text())
                .into_iter()
                .for_each(|val| apply_style_decl(theme_loc, idx, val));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

/// Renders the editable `.aeuitheme` token key/value row backed by `set_token`.
pub(super) fn emit_token_editor_row(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.token_key)
                .placeholder("color.surface")
                .width(110.0)
                .tag(UI_DESIGNER_TAG_TOKEN_KEY_INPUT),
        );
        r.add(
            TextInputField::new(&mut drafts.token_value)
                .placeholder("#222630")
                .width(96.0)
                .tag(UI_DESIGNER_TAG_TOKEN_VAL_INPUT),
        );
        r.add(
            ToolbarButton::new("Set")
                .tag(UI_DESIGNER_TAG_TOKEN_SET)
                .tooltip("Set validated token value (#RRGGBB[AA], float, bool, or text)"),
        )
        .on_click(|| apply_token_draft(theme_loc, drafts, notifier));
    });
}

fn emit_style_rule_row(
    col: &mut UiScope<'_>,
    idx: usize,
    theme_loc: &mut UiThemeLocEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.add(
        ToolbarButton::from_args(format_args!(
            "{} ({})",
            theme_loc.stylesheet.rules[idx].selector,
            theme_loc.stylesheet.rules[idx].declarations.len(),
        ))
        .active(theme_loc.selected_style_rule_idx == Some(idx))
        .tag(make_style_rule_tag(idx)),
    )
    .on_click(|| {
        theme_loc.selected_style_rule_idx = Some(idx);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn remove_selected_style_rule(
    theme_loc: &mut UiThemeLocEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    theme_loc.selected_style_rule_idx.into_iter().for_each(|i| {
        theme_loc.remove_style_rule(i);
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

/// Renders single-rule `.aeuistyle` authoring controls (selector, property, value, add/update/del).
pub(super) fn emit_style_rule_editor(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.style_selector)
                .placeholder("UiButton:hover")
                .width(110.0)
                .tag(UI_DESIGNER_TAG_STYLE_SEL_INPUT),
        );
        r.add(
            TextInputField::new(&mut drafts.style_value)
                .placeholder("#3388ff")
                .width(96.0)
                .tag(UI_DESIGNER_TAG_STYLE_VAL_INPUT),
        );
    });
    col.row(|r| {
        r.add(
            ToolbarButton::from_args(format_args!(
                "{}",
                style_property_label(theme_loc.next_style_property)
            ))
            .tag(UI_DESIGNER_TAG_STYLE_PROP_CYCLE),
        )
        .on_click(|| {
            theme_loc.cycle_next_style_property();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(ToolbarButton::new("+").tag(UI_DESIGNER_TAG_STYLE_ADD_RULE))
            .on_click(|| add_style_rule_from_drafts(theme_loc, drafts, notifier));
        r.add(ToolbarButton::new("Upd").tag(UI_DESIGNER_TAG_STYLE_UPDATE_RULE))
            .on_click(|| update_selected_style_rule(theme_loc, drafts, notifier));
        r.add(ToolbarButton::new("-").tag(UI_DESIGNER_TAG_STYLE_DEL_RULE))
            .on_click(|| remove_selected_style_rule(theme_loc, notifier));
    });
    (0..theme_loc.stylesheet.rules.len())
        .for_each(|idx| emit_style_rule_row(col, idx, theme_loc, notifier));
}

fn emit_locale_row(
    col: &mut UiScope<'_>,
    idx: usize,
    key: String,
    val: String,
    theme_loc: &mut UiThemeLocEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        label_text(
            r,
            "UiLocaleEntry",
            StackString::<96>::from_args(format_args!("{key} = {val}")).as_str(),
            10.0,
            Color::rgba(0.66, 0.74, 0.80, 0.90),
        );
        r.add(ToolbarButton::new("×").tag(make_loc_del_tag(idx)))
            .on_click(|| {
                theme_loc.remove_locale_entry(&key);
                notifier.tag_redraw(PanelId::UiDesigner);
            });
    });
}

/// Renders all `.aeuiloc` entries inside a scrollable viewport without row truncation.
pub(super) fn emit_locale_scrollable_table(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.scroll_area(
        "UiLocaleFullScroll",
        UI_DESIGNER_TAG_LOC_SCROLL,
        None,
        |s| {
            theme_loc
                .locale
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<Vec<_>>()
                .into_iter()
                .enumerate()
                .for_each(|(idx, (k, v))| emit_locale_row(s, idx, k, v, theme_loc, notifier));
        },
    );
}
