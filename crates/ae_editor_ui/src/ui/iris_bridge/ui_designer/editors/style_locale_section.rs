// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editable `.aeuitheme` tokens, `.aeuistyle` single-rule authoring, and scrollable full
//! `.aeuiloc` string table rows inside the Data & Tokens tab.

use super::super::panes::audit::label_text;
use super::super::types::UiDesignerDraftInputs;
use crate::ui::iris_bridge::ui_designer::tags::make_style_decl_del_tag;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{
    UiStyleDeclValue, UiThemeLocEditorState, parse_style_decl_value_for_property,
    parse_token_value_text, style_property_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_LOC_SCROLL, UI_DESIGNER_TAG_STYLE_ADD_RULE, UI_DESIGNER_TAG_STYLE_DEL_RULE,
    UI_DESIGNER_TAG_STYLE_PROP_CYCLE, UI_DESIGNER_TAG_STYLE_SEL_INPUT,
    UI_DESIGNER_TAG_STYLE_UPDATE_RULE, UI_DESIGNER_TAG_STYLE_VAL_INPUT,
    UI_DESIGNER_TAG_TOKEN_KEY_INPUT, UI_DESIGNER_TAG_TOKEN_SET, UI_DESIGNER_TAG_TOKEN_VAL_INPUT,
    make_loc_del_tag, make_style_rule_tag,
};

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
    val: UiStyleDeclValue,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if theme_loc
        .add_style_rule_decl(selector.trim(), theme_loc.next_style_property, val)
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
    parse_style_decl_value_for_property(drafts.style_value.text(), theme_loc.next_style_property)
        .into_iter()
        .for_each(|val| {
            commit_new_style_rule(theme_loc, drafts.style_selector.text(), val, notifier)
        });
}

fn apply_style_decl(theme_loc: &mut UiThemeLocEditorState, idx: usize, val: UiStyleDeclValue) {
    theme_loc
        .set_style_rule_decl(idx, theme_loc.next_style_property, val)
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
            parse_style_decl_value_for_property(
                drafts.style_value.text(),
                theme_loc.next_style_property,
            )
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
                .placeholder("$color.accent | #3388ff")
                .width(120.0)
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
    emit_selected_rule_decls(col, theme_loc, drafts, notifier);
}

fn decl_value_text(val: &UiStyleDeclValue) -> StackString<64> {
    match val {
        UiStyleDeclValue::TokenRef(name) => StackString::from_args(format_args!("${name}")),
        UiStyleDeclValue::Literal(ae_uidesign::UiTokenValue::Float(f)) => {
            StackString::from_args(format_args!("{f:.2}"))
        }
        UiStyleDeclValue::Literal(ae_uidesign::UiTokenValue::Bool(b)) => {
            StackString::from_args(format_args!("{}", if *b { "true" } else { "false" }))
        }
        UiStyleDeclValue::Literal(ae_uidesign::UiTokenValue::Color([r, g, b, a])) => {
            StackString::from_args(format_args!("({r:.2},{g:.2},{b:.2},{a:.2})"))
        }
        UiStyleDeclValue::Literal(ae_uidesign::UiTokenValue::Text(s)) => {
            StackString::from_args(format_args!("{s}"))
        }
        UiStyleDeclValue::Padding(p) => StackString::from_args(format_args!(
            "({:.0},{:.0},{:.0},{:.0})",
            p.left, p.top, p.right, p.bottom
        )),
        UiStyleDeclValue::FontId(id) => StackString::from_args(format_args!("font:{id:x}")),
    }
}

struct StyleDeclRow<'a> {
    rule_idx: usize,
    decl_idx: usize,
    prop: ae_uidesign::UiStyleProperty,
    text: &'a str,
}

fn emit_one_style_decl_row(
    col: &mut UiScope<'_>,
    row: StyleDeclRow<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            ToolbarButton::from_args(format_args!(
                "{}: {}",
                style_property_label(row.prop),
                row.text
            ))
            .tag(crate::ui::iris_bridge::ui_designer::tags::make_style_decl_edit_tag(row.decl_idx))
            .tooltip("Load declaration property and value into drafts for editing"),
        )
        .on_click(|| {
            theme_loc.next_style_property = row.prop;
            drafts.style_value.set_text(row.text.to_owned());
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(ToolbarButton::new("×").tag(make_style_decl_del_tag(row.decl_idx)))
            .on_click(|| {
                theme_loc.remove_style_rule_decl(row.rule_idx, row.prop);
                notifier.tag_redraw(PanelId::UiDesigner);
            });
    });
}

fn collect_rule_decls(
    rule: &ae_uidesign::UiStyleRule,
) -> Vec<(ae_uidesign::UiStyleProperty, StackString<64>)> {
    rule.declarations
        .iter()
        .map(|d| (d.property, decl_value_text(&d.value)))
        .collect()
}

fn emit_rule_decl_list(
    col: &mut UiScope<'_>,
    rule_idx: usize,
    decls: Vec<(ae_uidesign::UiStyleProperty, StackString<64>)>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    decls.into_iter().enumerate().for_each(|(di, (prop, txt))| {
        emit_one_style_decl_row(
            col,
            StyleDeclRow {
                rule_idx,
                decl_idx: di,
                prop,
                text: txt.as_str(),
            },
            theme_loc,
            drafts,
            notifier,
        )
    });
}

fn emit_selected_rule_decls(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    theme_loc
        .selected_style_rule_idx
        .and_then(|ri| theme_loc.stylesheet.rules.get(ri).map(|r| (ri, r)))
        .map(|(ri, r)| (ri, collect_rule_decls(r)))
        .into_iter()
        .for_each(|(ri, decls)| emit_rule_decl_list(col, ri, decls, theme_loc, drafts, notifier));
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
