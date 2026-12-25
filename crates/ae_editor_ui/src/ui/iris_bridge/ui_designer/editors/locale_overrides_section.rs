// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative `LocaleAssetOverrideTable` editor section inside the Data & Tokens tab.

use super::super::panes::audit::label_text;
use super::super::tags::{
    UI_DESIGNER_TAG_LOC_OV_BASE, UI_DESIGNER_TAG_LOC_OV_LOCALE, UI_DESIGNER_TAG_LOC_OV_SET,
    UI_DESIGNER_TAG_LOC_OV_TARGET, make_loc_ov_del_tag,
};
use super::super::types::UiDesignerDraftInputs;
use crate::ui::panel_layout::PanelId;
use ae_plugin_api::AssetGuid;
use ae_ui::prelude::parse_guid_u128;
use ae_uidesign::UiThemeLocEditorState;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

fn apply_override_from_drafts(
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    parse_guid_u128(drafts.loc_ov_base_guid.text())
        .zip(parse_guid_u128(drafts.loc_ov_target_guid.text()))
        .into_iter()
        .for_each(|(base, target)| {
            apply_override_guids(
                theme_loc,
                drafts.loc_ov_locale.text(),
                AssetGuid(base),
                AssetGuid(target),
                notifier,
            )
        });
}

fn apply_override_guids(
    theme_loc: &mut UiThemeLocEditorState,
    locale: &str,
    base: AssetGuid,
    target: AssetGuid,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if theme_loc.set_asset_override(base, locale, target) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn emit_override_row(
    col: &mut UiScope<'_>,
    idx: usize,
    base: AssetGuid,
    locale: String,
    target: AssetGuid,
    theme_loc: &mut UiThemeLocEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        label_text(
            r,
            "UiLocaleOverrideRow",
            StackString::<96>::from_args(format_args!(
                "{locale}: {:08x} -> {:08x}",
                base.0, target.0
            ))
            .as_str(),
            9.5,
            Color::rgba(0.70, 0.80, 0.88, 0.92),
        );
        r.add(ToolbarButton::new("×").tag(make_loc_ov_del_tag(idx)))
            .on_click(|| {
                theme_loc.remove_asset_override(base, &locale);
                notifier.tag_redraw(PanelId::UiDesigner);
            });
    });
}

fn emit_override_inputs(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    col.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.loc_ov_locale)
                .placeholder("tr-TR")
                .width(58.0)
                .tag(UI_DESIGNER_TAG_LOC_OV_LOCALE),
        );
        r.add(
            TextInputField::new(&mut drafts.loc_ov_base_guid)
                .placeholder("0xBase")
                .width(78.0)
                .tag(UI_DESIGNER_TAG_LOC_OV_BASE),
        );
        r.add(
            TextInputField::new(&mut drafts.loc_ov_target_guid)
                .placeholder("0xTarget")
                .width(78.0)
                .tag(UI_DESIGNER_TAG_LOC_OV_TARGET),
        );
        r.add(ToolbarButton::new("Set").tag(UI_DESIGNER_TAG_LOC_OV_SET))
            .on_click(|| apply_override_from_drafts(theme_loc, drafts, notifier));
    });
}

/// Renders the locale-based asset override authoring section (`Config/locale_overrides.json`).
pub(super) fn emit_locale_asset_overrides_section(
    col: &mut UiScope<'_>,
    theme_loc: &mut UiThemeLocEditorState,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        col,
        "UiLocaleOverridesTitle",
        StackString::<48>::from_args(format_args!(
            "ASSET OVERRIDES ({})",
            theme_loc.asset_overrides.overrides.len()
        ))
        .as_str(),
        9.5,
        Color::rgba(0.68, 0.78, 0.90, 0.95),
    );
    emit_override_inputs(col, theme_loc, drafts, notifier);
    theme_loc
        .asset_overrides
        .overrides
        .iter()
        .map(|o| (o.base_asset, o.locale.clone(), o.override_asset))
        .collect::<Vec<_>>()
        .into_iter()
        .enumerate()
        .for_each(|(idx, (b, l, t))| emit_override_row(col, idx, b, l, t, theme_loc, notifier));
}
