// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Shared `.aedata` Asset Inspector & Editor
//!
//! Renders a clean retained-declarative Inspector editor for [`ae_plugin_api::ScriptDataAsset`]
//! tables (`.aedata`) using [`UiScope::editable_map`], [`UiScope::editable_list`], and
//! [`UiScope::with_bracket_label`] with shallow control flow and zero temporary plumbing.

use super::components::scripting::draw_entity_guid_selector;
use super::state::InspectorPanelState;
use crate::ui::scripting_types::{ScriptDataInspectorEntry, ScriptInspectorAction};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{EntityGuid, ScriptDataAsset, ScriptDataValue};
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::path::Path;

const DATA_VALUE_KIND_LABELS: [&str; 9] = [
    "Bool",
    "Int (i64)",
    "Float (f32)",
    "String",
    "Vec3",
    "ColorRgba",
    "AssetPath",
    "EntityGuid",
    "List",
];

#[inline]
fn default_value_for_kind_index(idx: usize) -> ScriptDataValue {
    match idx {
        0 => ScriptDataValue::Bool(false),
        1 => ScriptDataValue::Int(0),
        2 => ScriptDataValue::Float(0.0),
        3 => ScriptDataValue::String(String::new()),
        4 => ScriptDataValue::Vec3([0.0; 3]),
        5 => ScriptDataValue::ColorRgba([1.0, 1.0, 1.0, 1.0]),
        6 => ScriptDataValue::AssetPath(String::new()),
        7 => ScriptDataValue::EntityGuid(EntityGuid::NIL),
        _ => ScriptDataValue::List(Vec::new()),
    }
}

/// Renders the declarative `.aedata` shared asset editor inside the Inspector panel.
pub fn render_script_data_inspector(
    scope: &mut UiScope<'_>,
    state: &mut InspectorPanelState,
    entry: &ScriptDataInspectorEntry,
    world: &ae_ecs::World,
    has_selected_entity: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    state.sync_script_data_draft(entry);
    render_data_header_card(scope, &entry.path, has_selected_entity, action_bus);

    match &entry.asset {
        Err(err_msg) => render_load_error_card(scope, err_msg),
        Ok(_) => {
            scope.when_some(
                state.aedata_draft.as_mut(),
                |draft_scope, (draft_path, asset)| {
                    render_script_data_draft_body(
                        draft_scope,
                        draft_path,
                        asset,
                        &mut state.aedata_new_field_key,
                        &mut state.aedata_new_field_kind_idx,
                        world,
                        action_bus,
                    );
                },
            );
        }
    }
}

fn render_data_header_card(
    scope: &mut UiScope<'_>,
    path: &Path,
    has_selected_entity: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.card_panel("ScriptDataHeaderCard", |hdr| {
        hdr.row(|r| {
            r.icon(
                crate::ui::iris_bridge::icons::ICON_STATS,
                Color::rgba(0.0, 0.85, 1.0, 1.0),
                13.0,
            );
            r.text_colored("Script Data (.aedata)", Color::rgba(0.0, 0.85, 1.0, 1.0));
            r.spacer();
            r.when(has_selected_entity, |back| {
                back.button("← Entity").on_click(|| {
                    action_bus.emit(EngineUiAction::ScriptInspector(
                        ScriptInspectorAction::CloseScriptDataInspector,
                    ));
                });
            });
            r.when(!has_selected_entity, |close| {
                close
                    .button_with_icon_styled_tagged(
                        crate::ui::iris_bridge::icons::ICON_CLOSE,
                        Color::rgba(0.85, 0.88, 0.94, 1.0),
                        "Close",
                        Some(68.0),
                        close.tag_for("ScriptDataCloseBtn"),
                    )
                    .on_click(|| {
                        action_bus.emit(EngineUiAction::ScriptInspector(
                            ScriptInspectorAction::CloseScriptDataInspector,
                        ));
                    });
            });
        });
        hdr.label_desc(
            "ScriptDataFilePath",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("data.aedata"),
        );
    });
}

fn render_load_error_card(scope: &mut UiScope<'_>, err_msg: &str) {
    scope.card_panel("ScriptDataLoadErrorCard", |c| {
        c.status_pill(
            "ScriptDataErrorPill",
            "ScriptDataErrorText",
            "Decode Failed",
            c.theme().danger,
        );
        c.text_colored(err_msg, Color::rgba(1.0, 0.65, 0.65, 1.0));
    });
}

fn render_script_data_draft_body(
    scope: &mut UiScope<'_>,
    draft_path: &Path,
    asset: &mut ScriptDataAsset,
    new_field_key: &mut String,
    new_field_kind_idx: &mut usize,
    world: &ae_ecs::World,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.scroll_area(
        "ScriptDataFieldsViewport",
        UiTag::from_str("ae.inspector.aedata_scroll").raw(),
        None,
        |vp| {
            render_schema_meta_card(vp, asset);
            render_fields_map_card(vp, asset, world);
            render_add_field_card(vp, asset, new_field_key, new_field_kind_idx);
            render_save_footer(vp, draft_path, asset, action_bus);
        },
    );
}

fn render_schema_meta_card(vp: &mut UiScope<'_>, asset: &mut ScriptDataAsset) {
    vp.card_panel("ScriptDataMetaCard", |meta| {
        meta.prop_text_styled("Schema:", &mut asset.schema_name, Some(68.0), "schema_name");
        match asset.validate() {
            Ok(()) => {
                meta.container_named(
                    "ScriptDataValidPill",
                    Style::new()
                        .flex_row()
                        .align_items(AlignItems::Center)
                        .gap(4.0)
                        .padding_insets(Insets::symmetric(2.0, 8.0))
                        .border_radius(4.0)
                        .background(meta.theme().success.with_alpha(0.16))
                        .border(1.0, meta.theme().success.with_alpha(0.45)),
                    |pill| {
                        pill.icon(
                            crate::ui::iris_bridge::icons::ICON_CHECK,
                            pill.theme().success,
                            12.0,
                        );
                        pill.label_styled_passive(
                            "ScriptDataValidText",
                            "Schema Valid",
                            11.0,
                            pill.theme().success,
                            TextAlign::Left,
                            Style::new(),
                        );
                    },
                );
            }
            Err(err) => {
                meta.status_pill(
                    "ScriptDataInvalidPill",
                    "ScriptDataInvalidText",
                    "⚠ Invalid Schema",
                    meta.theme().danger,
                );
                meta.text_colored(err.to_string(), Color::rgba(1.0, 0.65, 0.65, 1.0));
            }
        }
    });
}

fn render_fields_map_card(
    vp: &mut UiScope<'_>,
    asset: &mut ScriptDataAsset,
    world: &ae_ecs::World,
) {
    vp.card_panel("ScriptDataFieldsCard", |fields_card| {
        fields_card.card_header_desc(
            UiScope::comp_card_desc(
                "ScriptDataFields",
                "Fields",
                "🗂",
                Color::rgba(0.32, 0.80, 0.96, 1.0),
            )
            .atlas_icon(crate::ui::iris_bridge::icons::ICON_LAYERS),
        );
        fields_card.when(asset.fields.is_empty(), |empty| {
            empty.label_desc("EmptyScriptDataFields", "No fields yet. Add a field below.");
        });
        fields_card.editable_map(&mut asset.fields, |entry_scope, key, value, row| {
            entry_scope.row(|r| {
                r.container(Style::new().flex_grow(1.0), |inner| {
                    render_data_value_editor(inner, world, key, value);
                });
                row.remove_button(r, "×");
            });
        });
    });
}

fn render_add_field_card(
    vp: &mut UiScope<'_>,
    asset: &mut ScriptDataAsset,
    new_field_key: &mut String,
    new_field_kind_idx: &mut usize,
) {
    vp.card_panel("ScriptDataAddFieldCard", |add_card| {
        add_card.collapsing_section("aedata.add_field", "Add Field", true, |sec| {
            sec.prop_text_styled("Key:", new_field_key, Some(58.0), "field_name");
            sec.prop_combobox("Type:", new_field_kind_idx, &DATA_VALUE_KIND_LABELS);
            sec.button("+ Add Field").on_click(|| {
                if !new_field_key.trim().is_empty()
                    && !asset.fields.contains_key(new_field_key.trim())
                {
                    asset.fields.insert(
                        new_field_key.trim().to_owned(),
                        default_value_for_kind_index(*new_field_kind_idx),
                    );
                    new_field_key.clear();
                }
            });
        });
    });
}

fn render_save_footer(
    vp: &mut UiScope<'_>,
    draft_path: &Path,
    asset: &ScriptDataAsset,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if asset.validate().is_err() {
        return;
    }
    vp.row(|footer| {
        footer
            .button_with_icon_styled_tagged(
                crate::ui::iris_bridge::icons::ICON_SAVE,
                Color::rgba(0.35, 0.85, 0.98, 1.0),
                "Save .aedata",
                Some(108.0),
                footer.tag_for("SaveScriptDataBtn"),
            )
            .on_click(|| {
                action_bus.emit(EngineUiAction::ScriptInspector(
                    ScriptInspectorAction::SaveScriptDataAsset {
                        path: draft_path.to_path_buf(),
                        asset: asset.clone(),
                    },
                ));
            });
    });
}

fn render_data_value_editor(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    label: &str,
    value: &mut ScriptDataValue,
) {
    match value {
        ScriptDataValue::Bool(v) => {
            scope.prop_checkbox(label, v);
        }
        ScriptDataValue::Int(v) => {
            scope.prop_i64(label, v, -10_000_000..=10_000_000);
        }
        ScriptDataValue::Float(v) => {
            scope.prop_f32(label, v, -100_000.0..=100_000.0, 0.05);
        }
        ScriptDataValue::String(text) | ScriptDataValue::AssetPath(text) => {
            scope.prop_text(label, text);
        }
        ScriptDataValue::Vec3(vec) => {
            scope.prop_vec3(label, vec, 0.1, None);
        }
        ScriptDataValue::ColorRgba([r, g, b, a]) => {
            scope.prop_color_rgba(label, (r, g, b, a));
        }
        ScriptDataValue::EntityGuid(guid) => {
            draw_entity_guid_selector(scope, world, label, *guid, |next| *guid = next);
        }
        ScriptDataValue::List(items) => render_data_list_editor(scope, world, label, items),
    }
}

fn render_data_list_editor(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    label: &str,
    items: &mut Vec<ScriptDataValue>,
) {
    scope.collapsing_section(
        UiTag::from_str("aedata.list").child(label),
        label,
        false,
        |list_scope| {
            list_scope.editable_list(
                items,
                |idx, _| idx as u64,
                |item_scope, item, row| {
                    item_scope.row(|r| {
                        r.container(Style::new().flex_grow(1.0), |inner| {
                            inner.with_bracket_label(row.index(), |idx_scope, bracket_lbl| {
                                render_data_value_editor(idx_scope, world, bracket_lbl, item);
                            });
                        });
                        row.remove_button(r, "×");
                    });
                },
            );
            list_scope.button("+ Item").on_click(|| {
                items.push(
                    items
                        .first()
                        .cloned()
                        .unwrap_or_else(|| ScriptDataValue::String(String::new())),
                );
            });
        },
    );
}
