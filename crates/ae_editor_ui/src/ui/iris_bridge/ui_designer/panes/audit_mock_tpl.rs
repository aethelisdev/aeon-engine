// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Mock ViewModel Editor & Template Override Preview Controls
//!
//! Renders design-time [`MockViewModelPreview`] key/value CRUD controls and live
//! `.aeuitemplate` instance override inspection/commit actions inside the Audit side pane.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::types::{UiDesignerDraftInputs, UiDesignerState};
use super::audit::label_text;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::UiPrefabInstanceLink;
use ae_ui::core::reflection::UiPropertyValue;
use ae_ui::reactive::template::compute_property_override_diff;
use ae_uidesign::{
    MockViewModelPreview, TemplatePreviewSnapshot, UiTemplateCatalogState,
    inspect_template_instance_preview,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_MOCK_KEY_INPUT, UI_DESIGNER_TAG_MOCK_SCROLL, UI_DESIGNER_TAG_MOCK_SET_BTN,
    UI_DESIGNER_TAG_MOCK_VAL_INPUT, UI_DESIGNER_TAG_OV_APPLY_BTN, UI_DESIGNER_TAG_OV_PROP_INPUT,
    UI_DESIGNER_TAG_OV_VAL_INPUT, make_mock_del_tag, make_mock_edit_tag,
};

fn upsert_mock_entry(
    mock_vm: &mut MockViewModelPreview,
    drafts: &UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if mock_vm.set_value(drafts.mock_key.text().trim(), drafts.mock_value.text()) {
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn emit_mock_entry_row(
    pane: &mut UiScope<'_>,
    idx: usize,
    key: String,
    val: String,
    mock_vm: &mut MockViewModelPreview,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pane.row(|r| {
        label_text(
            r,
            "UiMockRowText",
            StackString::<64>::from_args(format_args!("{key}={val}")).as_str(),
            9.5,
            Color::rgba(0.76, 0.84, 0.90, 0.92),
        );
        r.add(
            ToolbarButton::new("")
                .icon(crate::ui::iris_bridge::icons::ICON_EDIT)
                .tag(make_mock_edit_tag(idx)),
        )
        .on_click(|| {
            drafts.mock_key.set_text(key.clone());
            drafts.mock_value.set_text(val.clone());
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(ToolbarButton::new("×").tag(make_mock_del_tag(idx)))
            .on_click(|| {
                mock_vm.remove_value(&key);
                notifier.tag_redraw(PanelId::UiDesigner);
            });
    });
}

/// Renders Mock ViewModel key/value add, edit, and delete controls inside the Audit pane.
pub(super) fn emit_mock_vm_editor(
    pane: &mut UiScope<'_>,
    mock_vm: &mut MockViewModelPreview,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pane.row(|r| {
        r.add(
            TextInputField::new(&mut drafts.mock_key)
                .placeholder("key")
                .width(64.0)
                .tag(UI_DESIGNER_TAG_MOCK_KEY_INPUT),
        );
        r.add(
            TextInputField::new(&mut drafts.mock_value)
                .placeholder("value")
                .width(64.0)
                .tag(UI_DESIGNER_TAG_MOCK_VAL_INPUT),
        );
        r.add(
            ToolbarButton::new("Set")
                .tag(UI_DESIGNER_TAG_MOCK_SET_BTN)
                .tooltip("Insert or update a Mock ViewModel override entry"),
        )
        .on_click(|| upsert_mock_entry(mock_vm, drafts, notifier));
    });
    pane.when(!mock_vm.values.is_empty(), |wrap| {
        emit_mock_vm_scroll(wrap, mock_vm, drafts, notifier);
    });
}

fn emit_mock_vm_scroll(
    wrap: &mut UiScope<'_>,
    mock_vm: &mut MockViewModelPreview,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    wrap.container(
        Style::new()
            .height(88.0)
            .flex_shrink(0.0)
            .flex_col()
            .clip_children(true),
        |box_s| {
            box_s.scroll_area("UiMockFullScroll", UI_DESIGNER_TAG_MOCK_SCROLL, None, |s| {
                emit_mock_vm_scroll_rows(s, mock_vm, drafts, notifier)
            });
        },
    );
}

fn emit_mock_vm_scroll_rows(
    s: &mut UiScope<'_>,
    mock_vm: &mut MockViewModelPreview,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    mock_vm
        .values
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>()
        .into_iter()
        .enumerate()
        .for_each(|(idx, (k, v))| emit_mock_entry_row(s, idx, k, v, mock_vm, drafts, notifier));
}

fn find_matching_template<'a>(
    catalog: &'a UiTemplateCatalogState,
    link: &UiPrefabInstanceLink,
) -> Option<&'a ae_uidesign::UiTemplateCatalogEntry> {
    catalog
        .entries
        .iter()
        .find(|entry| entry.asset.asset_guid == link.template_asset)
}

fn resolve_override_component(asset: &ae_ui::reactive::UiTemplateAsset, comp_idx: usize) -> &str {
    asset
        .nodes
        .iter()
        .find(|n| n.guid == asset.root_node_guid)
        .filter(|n| !n.components.is_empty())
        .and_then(|n| n.components.keys().nth(comp_idx % n.components.len()))
        .map_or("UiText", String::as_str)
}

fn parse_finite_float_prop(s: &str) -> Option<UiPropertyValue> {
    s.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map(UiPropertyValue::Float)
}

fn parse_override_value(raw: &str) -> UiPropertyValue {
    match raw.trim() {
        "true" => UiPropertyValue::Bool(true),
        "false" => UiPropertyValue::Bool(false),
        s => s
            .parse::<i64>()
            .ok()
            .map(UiPropertyValue::Int)
            .or_else(|| parse_finite_float_prop(s))
            .unwrap_or_else(|| UiPropertyValue::Text(s.to_owned())),
    }
}

fn apply_override_commit(
    entity: ae_ecs::Entity,
    template: &ae_uidesign::UiTemplateCatalogEntry,
    old_link: &UiPrefabInstanceLink,
    drafts: &UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if drafts.override_prop_name.text().trim().is_empty() {
        return;
    }
    Some(old_link.clone()).into_iter().for_each(|mut updated| {
        compute_property_override_diff(
            &template.asset,
            &mut updated,
            template.asset.root_node_guid,
            resolve_override_component(&template.asset, drafts.override_comp_idx),
            drafts.override_prop_name.text().trim(),
            &parse_override_value(drafts.override_prop_value.text()),
        )
        .ok()
        .into_iter()
        .for_each(|_| {
            action_bus.emit(EngineUiAction::commit_component_modify(
                entity,
                "UiPrefabInstanceLink",
                old_link,
                &updated,
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
}

fn emit_template_snapshot_stats(pane: &mut UiScope<'_>, snap: &TemplatePreviewSnapshot) {
    label_text(
        pane,
        "UiTplOvStats",
        StackString::<96>::from_args(format_args!(
            "Props: {} · Fields: {} · Slots: {}",
            snap.overridden_prop_names.len(),
            snap.overridden_node_fields,
            snap.bound_slots.len()
        ))
        .as_str(),
        9.5,
        Color::rgba(0.68, 0.86, 0.96, 0.95),
    );
}

fn emit_override_form(
    pane: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    entry: &ae_uidesign::UiTemplateCatalogEntry,
    link: &UiPrefabInstanceLink,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pane.row(|r| {
        r.add(
            ToolbarButton::from_args(format_args!(
                "{}",
                resolve_override_component(&entry.asset, drafts.override_comp_idx)
            ))
            .tooltip("Cycle target template root component for overrides"),
        )
        .on_click(|| {
            drafts.override_comp_idx = drafts.override_comp_idx.wrapping_add(1);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(
            TextInputField::new(&mut drafts.override_prop_name)
                .placeholder("field")
                .width(68.0)
                .tag(UI_DESIGNER_TAG_OV_PROP_INPUT),
        );
        r.add(
            TextInputField::new(&mut drafts.override_prop_value)
                .placeholder("override")
                .width(68.0)
                .tag(UI_DESIGNER_TAG_OV_VAL_INPUT),
        );
        r.add(
            ToolbarButton::new("Ov")
                .tag(UI_DESIGNER_TAG_OV_APPLY_BTN)
                .tooltip("Compute and preserve template instance override diff with Undo"),
        )
        .on_click(|| apply_override_commit(entity, entry, link, drafts, action_bus, notifier));
    });
}

fn emit_template_override_for_entity(
    pane: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    link: &UiPrefabInstanceLink,
    catalog: &UiTemplateCatalogState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    find_matching_template(catalog, link)
        .into_iter()
        .for_each(|entry| {
            inspect_template_instance_preview(&entry.asset, link)
                .ok()
                .into_iter()
                .for_each(|snap| emit_template_snapshot_stats(pane, &snap));
            emit_override_form(pane, entity, entry, link, drafts, action_bus, notifier);
        });
}

/// Renders the `.aeuitemplate` instance override preview and commit controls when the primary
/// selected entity carries [`UiPrefabInstanceLink`].
pub(super) fn emit_template_override_section(
    pane: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &UiDesignerState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        pane,
        "UiTplOvHeader",
        "TEMPLATE OVERRIDES",
        10.0,
        Color::rgba(0.68, 0.74, 0.86, 0.95),
    );
    selected
        .first()
        .copied()
        .and_then(|ent| {
            world
                .get_cloned::<UiPrefabInstanceLink>(ent)
                .ok()
                .map(|link| (ent, link))
        })
        .into_iter()
        .for_each(|(ent, link)| {
            emit_template_override_for_entity(
                pane,
                ent,
                &link,
                &state.template_catalog,
                drafts,
                action_bus,
                notifier,
            )
        });
}
