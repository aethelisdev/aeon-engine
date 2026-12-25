// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Template Variant Catalog & Clickable Screen Flow Prototype Pane
//!
//! Renders the declarative right-hand pane for inspecting typed `.aeuitemplate` `ExposedProp`
//! declarations, selecting `Size x State` Variant Set options, and executing live clickable
//! `.aeuiflow` (`Push`, `Replace`, `Pop`, `Back`) transitions without entering Play mode.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::super::types::{
    UiDesignerAssetKind, UiDesignerDraftInputs, UiDesignerHostAction, UiDesignerState,
};
use super::super::audit::{label_text, side_pane_style};
use super::usage_section::emit_import_and_usage_section;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{AssetGuid, EntityGuid};
use ae_uidesign::{
    UiActionGraphAsset, UiActionTrigger, UiExposedPropValue, UiFlowPrototypeState,
    UiTemplateCatalogEntry, UiTemplateCatalogState, flow_outcome_label, nav_mode_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const PROTO_PANE_WIDTH: f32 = 304.0;

pub(super) fn proto_card_style() -> Style {
    Style::new()
        .flex_col()
        .gap(8.0)
        .padding_insets(Insets::new(10.0, 10.0, 10.0, 10.0))
        .background(Color::rgba(0.095, 0.105, 0.132, 0.96))
        .border(1.0, Color::rgba(0.20, 0.24, 0.32, 0.72))
        .border_radius(6.0)
}

fn proto_status_box_style() -> Style {
    Style::new()
        .flex_col()
        .gap(4.0)
        .padding_insets(Insets::new(8.0, 6.0, 8.0, 6.0))
        .background(Color::rgba(0.055, 0.062, 0.078, 0.90))
        .border(1.0, Color::rgba(0.16, 0.19, 0.26, 0.70))
        .border_radius(4.0)
}

fn variant_strip_style() -> Style {
    Style::new()
        .flex_row()
        .gap(4.0)
        .padding_insets(Insets::new(3.0, 3.0, 3.0, 3.0))
        .background(Color::rgba(0.060, 0.068, 0.086, 0.92))
        .border(1.0, Color::rgba(0.17, 0.20, 0.28, 0.65))
        .border_radius(4.0)
}

fn proto_header_style() -> Style {
    Style::new()
        .padding_insets(Insets::new(6.0, 3.0, 6.0, 3.0))
        .background(Color::rgba(0.14, 0.22, 0.34, 0.55))
        .border(1.0, Color::rgba(0.28, 0.58, 0.84, 0.45))
        .border_radius(4.0)
}

pub(super) fn proto_section_header(s: &mut UiScope<'_>, name: &str, title: &str) {
    s.container(proto_header_style(), |h| {
        label_text(h, name, title, 10.5, Color::rgba(0.82, 0.89, 0.98, 0.98));
    });
}

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_PROTO_ASSET_INPUT, UI_DESIGNER_TAG_PROTO_ASSET_SET,
    UI_DESIGNER_TAG_PROTO_BACK_BTN, UI_DESIGNER_TAG_PROTO_FIRE_ACTIONS,
    UI_DESIGNER_TAG_PROTO_FLOW_LOAD, UI_DESIGNER_TAG_PROTO_FLOW_SAVE, UI_DESIGNER_TAG_PROTO_PANEL,
    UI_DESIGNER_TAG_PROTO_RESET_BTN, UI_DESIGNER_TAG_PROTO_RUN_BTN, UI_DESIGNER_TAG_PROTO_SCROLL,
    UI_DESIGNER_TAG_PROTO_SLOT_CLR, UI_DESIGNER_TAG_PROTO_SLOT_INPUT,
    UI_DESIGNER_TAG_PROTO_SLOT_SET, UI_DESIGNER_TAG_PROTO_TOGGLE_BTN,
    UI_DESIGNER_TAG_PROTO_TPL_LOAD, UI_DESIGNER_TAG_PROTO_TPL_SAVE, make_proto_flow_catalog_tag,
    make_proto_route_tag, make_proto_variant_tag,
};

#[must_use]
const fn toggle_run_label(active: bool) -> &'static str {
    if active { "Stop" } else { "Start Preview" }
}

fn emit_flow_controls(
    s: &mut UiScope<'_>,
    flow: &mut UiFlowPrototypeState,
    action_graph: &UiActionGraphAsset,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    proto_section_header(s, "UiProtoFlowHdr", "SCREEN FLOW PROTOTYPE");
    s.row_with().gap(6.0).show(|r| {
        r.add(
            ToolbarButton::new(toggle_run_label(flow.active))
                .active(flow.active)
                .tag(UI_DESIGNER_TAG_PROTO_RUN_BTN)
                .tooltip("Run clickable .aeuiflow transitions without entering Play mode"),
        )
        .on_click(|| {
            toggle_flow_active(flow);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(
            ToolbarButton::new("Back")
                .tag(UI_DESIGNER_TAG_PROTO_BACK_BTN)
                .tooltip("Pop the topmost prototype screen respecting allow_back"),
        )
        .on_click(|| {
            flow.back(true);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(
            ToolbarButton::new("Reset")
                .tag(UI_DESIGNER_TAG_PROTO_RESET_BTN)
                .tooltip("Reset the prototype stack to initial_screen"),
        )
        .on_click(|| {
            flow.reset().ok();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
    s.row_with().gap(6.0).show(|r| {
        emit_asset_btn(
            r,
            "Load Flow",
            UI_DESIGNER_TAG_PROTO_FLOW_LOAD,
            UiDesignerHostAction::OpenLoadDialog(UiDesignerAssetKind::Flow),
            action_bus,
            notifier,
        );
        emit_asset_btn(
            r,
            "Save Flow",
            UI_DESIGNER_TAG_PROTO_FLOW_SAVE,
            UiDesignerHostAction::OpenSaveDialog(UiDesignerAssetKind::Flow),
            action_bus,
            notifier,
        );
        r.add(
            ToolbarButton::new("Run Act")
                .tag(UI_DESIGNER_TAG_PROTO_FIRE_ACTIONS)
                .tooltip("Fire enabled .aeuiaction Click rules inside prototype preview"),
        )
        .on_click(|| {
            flow.fire_action_graph(action_graph, &UiActionTrigger::Click, None, true);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
    emit_flow_catalog_selector(s, flow, notifier);
}

fn emit_flow_catalog_btn(
    r: &mut UiScope<'_>,
    flow: &mut UiFlowPrototypeState,
    idx: usize,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    r.add(
        ToolbarButton::new(flow.catalog[idx].0.as_str())
            .active(flow.active_catalog_idx == idx)
            .tag(make_proto_flow_catalog_tag(idx)),
    )
    .on_click(|| {
        flow.select_catalog_index(idx).ok();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_flow_catalog_selector(
    s: &mut UiScope<'_>,
    flow: &mut UiFlowPrototypeState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if flow.catalog.len() <= 1 {
        return;
    }
    s.row(|r| {
        (0..flow.catalog.len()).for_each(|idx| emit_flow_catalog_btn(r, flow, idx, notifier));
    });
}

pub(super) fn emit_asset_btn(
    r: &mut UiScope<'_>,
    label: &'static str,
    tag: u64,
    action: UiDesignerHostAction,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    r.add(ToolbarButton::new(label).tag(tag)).on_click(|| {
        action_bus.emit(EngineUiAction::UiDesigner(action));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn toggle_flow_active(flow: &mut UiFlowPrototypeState) {
    if flow.active {
        flow.exit();
    } else {
        flow.enter().ok();
    }
}

fn emit_flow_stack_status(s: &mut UiScope<'_>, flow: &UiFlowPrototypeState) {
    s.container(proto_status_box_style(), |box_s| {
        emit_flow_status_lines(box_s, flow);
    });
}

fn emit_flow_status_lines(s: &mut UiScope<'_>, flow: &UiFlowPrototypeState) {
    s.when(!flow.active, |inner| {
        label_text(
            inner,
            "UiProtoIdle",
            "Preview inactive (no Play required).",
            10.0,
            Color::rgba(0.58, 0.62, 0.70, 0.90),
        );
    });
    s.when(flow.active, |inner| {
        label_text(
            inner,
            "UiProtoStack",
            StackString::<96>::from_args(format_args!(
                "Stack: {}",
                flow.stack_screen_ids().join(" > ")
            ))
            .as_str(),
            9.5,
            Color::rgba(0.42, 0.88, 0.98, 0.95),
        );
    });
    flow.last_outcome.into_iter().for_each(|outcome| {
        label_text(
            s,
            "UiProtoOutcome",
            StackString::<64>::from_args(format_args!("Last: {}", flow_outcome_label(outcome)))
                .as_str(),
            9.5,
            Color::rgba(0.84, 0.88, 0.94, 0.90),
        );
    });
    flow.action_log.iter().rev().take(4).for_each(|line| {
        label_text(
            s,
            "UiProtoActionLog",
            line.as_str(),
            9.0,
            Color::rgba(0.76, 0.88, 0.72, 0.90),
        );
    });
}

fn emit_flow_routes(
    s: &mut UiScope<'_>,
    flow: &mut UiFlowPrototypeState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    for (idx, route) in flow.available_routes().into_iter().enumerate() {
        s.add(
            ToolbarButton::from_args(format_args!(
                "[{}] {} → {}",
                nav_mode_label(route.mode),
                route.trigger,
                route.to_screen
            ))
            .tag(make_proto_route_tag(idx))
            .tooltip("Execute this .aeuiflow route inside prototype preview"),
        )
        .on_click(|| {
            flow.trigger_route(&route.trigger, true);
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    }
}

#[must_use]
fn is_variant_active(entry: &UiTemplateCatalogEntry, axis_name: &str, opt: &str) -> bool {
    entry
        .active_variants
        .get(axis_name)
        .is_some_and(|v| v == opt)
}

fn emit_variant_option_btn(
    r: &mut UiScope<'_>,
    axis_idx: usize,
    opt_idx: usize,
    axis_name: &str,
    opt: &str,
    entry: &mut UiTemplateCatalogEntry,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    r.add(
        ToolbarButton::new(opt)
            .active(is_variant_active(entry, axis_name, opt))
            .tag(make_proto_variant_tag(axis_idx, opt_idx)),
    )
    .on_click(|| {
        entry.select_variant(axis_name, opt).ok();
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_variant_axis_row(
    s: &mut UiScope<'_>,
    axis_idx: usize,
    axis_name: &str,
    options: &[String],
    entry: &mut UiTemplateCatalogEntry,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    s.column_with().gap(4.0).show(|col| {
        label_text(
            col,
            "UiProtoAxisLabel",
            axis_name,
            9.5,
            Color::rgba(0.68, 0.76, 0.88, 0.92),
        );
        col.container(variant_strip_style(), |r| {
            emit_variant_axis_options(r, axis_idx, axis_name, options, entry, notifier);
        });
    });
}

fn emit_variant_axis_options(
    r: &mut UiScope<'_>,
    axis_idx: usize,
    axis_name: &str,
    options: &[String],
    entry: &mut UiTemplateCatalogEntry,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    for (opt_idx, opt) in options.iter().enumerate() {
        emit_variant_option_btn(r, axis_idx, opt_idx, axis_name, opt, entry, notifier);
    }
}

fn emit_catalog_section(
    s: &mut UiScope<'_>,
    catalog: &mut UiTemplateCatalogState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    proto_section_header(s, "UiProtoCatHdr", "TEMPLATE VARIANTS");
    s.row_with().gap(6.0).show(|r| {
        emit_asset_btn(
            r,
            "Load Tpl",
            UI_DESIGNER_TAG_PROTO_TPL_LOAD,
            UiDesignerHostAction::OpenLoadDialog(UiDesignerAssetKind::Template),
            action_bus,
            notifier,
        );
        emit_asset_btn(
            r,
            "Save Tpl",
            UI_DESIGNER_TAG_PROTO_TPL_SAVE,
            UiDesignerHostAction::OpenSaveDialog(UiDesignerAssetKind::Template),
            action_bus,
            notifier,
        );
    });
    s.when(catalog.selected().is_none(), |inner| {
        label_text(
            inner,
            "UiProtoCatEmpty",
            "No templates in catalog.",
            10.0,
            Color::rgba(0.58, 0.62, 0.70, 0.90),
        );
    });
    catalog.selected_mut().into_iter().for_each(|entry| {
        emit_catalog_entry(s, entry, drafts, notifier);
    });
}

fn format_slot_label(prop_name: &str, guid: Option<EntityGuid>) -> StackString<64> {
    match guid {
        Some(g) => StackString::<64>::from_args(format_args!("{prop_name}: 0x{:08x}", g.0)),
        None => StackString::<64>::from_args(format_args!("{prop_name}: None")),
    }
}

fn apply_exposed(
    entry: &mut UiTemplateCatalogEntry,
    prop_name: &str,
    val: UiExposedPropValue,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    entry.set_exposed_value(prop_name, val).ok();
    notifier.tag_redraw(PanelId::UiDesigner);
}

fn emit_enum_combobox(
    s: &mut UiScope<'_>,
    prop_name: &str,
    variants: &[String],
    cur: &str,
    entry: &mut UiTemplateCatalogEntry,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    s.prop_combobox_select(
        prop_name,
        variants.iter().position(|v| v == cur).unwrap_or(0),
        variants,
        |idx| {
            variants.get(idx).cloned().into_iter().for_each(|next| {
                apply_exposed(entry, prop_name, UiExposedPropValue::Enum(next), notifier)
            });
        },
    );
}

fn emit_enum_exposed_editor(
    s: &mut UiScope<'_>,
    prop_name: &str,
    cur: &str,
    entry: &mut UiTemplateCatalogEntry,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    entry
        .asset
        .exposed_props
        .iter()
        .find(|p| p.name == prop_name)
        .map(|p| p.enum_variants.clone())
        .into_iter()
        .for_each(|variants| emit_enum_combobox(s, prop_name, &variants, cur, entry, notifier));
}

fn apply_asset_guid(
    entry: &mut UiTemplateCatalogEntry,
    prop_name: &str,
    raw: &str,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    ae_ui::prelude::parse_guid_u128(raw)
        .into_iter()
        .for_each(|id| {
            apply_exposed(
                entry,
                prop_name,
                UiExposedPropValue::Asset(AssetGuid(id)),
                notifier,
            )
        });
}

fn apply_slot_guid(
    entry: &mut UiTemplateCatalogEntry,
    prop_name: &str,
    raw: &str,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    ae_ui::prelude::parse_guid_u128(raw)
        .into_iter()
        .for_each(|id| {
            apply_exposed(
                entry,
                prop_name,
                UiExposedPropValue::Slot(Some(EntityGuid(id))),
                notifier,
            )
        });
}

fn emit_asset_guid_row(
    s: &mut UiScope<'_>,
    prop_name: &str,
    entry: &mut UiTemplateCatalogEntry,
    input: &mut TextInputState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    s.row(|r| {
        r.add(
            TextInputField::new(input)
                .placeholder("0xAssetGuid")
                .width(126.0)
                .tag(UI_DESIGNER_TAG_PROTO_ASSET_INPUT),
        );
        r.add(ToolbarButton::new("Set").tag(UI_DESIGNER_TAG_PROTO_ASSET_SET))
            .on_click(|| apply_asset_guid(entry, prop_name, input.text(), notifier));
    });
}

fn emit_asset_exposed_editor(
    s: &mut UiScope<'_>,
    prop_name: &str,
    guid: AssetGuid,
    entry: &mut UiTemplateCatalogEntry,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        s,
        "UiProtoPropAsset",
        StackString::<64>::from_args(format_args!("{prop_name}: 0x{:08x}", guid.0)).as_str(),
        9.0,
        Color::rgba(0.76, 0.84, 0.94, 0.90),
    );
    emit_asset_guid_row(
        s,
        prop_name,
        entry,
        drafts
            .exposed_asset_guids
            .entry(prop_name.to_string())
            .or_default(),
        notifier,
    );
}

fn emit_slot_guid_row(
    s: &mut UiScope<'_>,
    prop_name: &str,
    entry: &mut UiTemplateCatalogEntry,
    input: &mut TextInputState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    s.row(|r| {
        r.add(
            TextInputField::new(input)
                .placeholder("0xEntityGuid")
                .width(110.0)
                .tag(UI_DESIGNER_TAG_PROTO_SLOT_INPUT),
        );
        r.add(ToolbarButton::new("Bind").tag(UI_DESIGNER_TAG_PROTO_SLOT_SET))
            .on_click(|| apply_slot_guid(entry, prop_name, input.text(), notifier));
        r.add(ToolbarButton::new("Clr").tag(UI_DESIGNER_TAG_PROTO_SLOT_CLR))
            .on_click(|| apply_exposed(entry, prop_name, UiExposedPropValue::Slot(None), notifier));
    });
}

fn emit_slot_exposed_editor(
    s: &mut UiScope<'_>,
    prop_name: &str,
    guid: Option<EntityGuid>,
    entry: &mut UiTemplateCatalogEntry,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        s,
        "UiProtoPropSlot",
        format_slot_label(prop_name, guid).as_str(),
        9.0,
        Color::rgba(0.76, 0.84, 0.94, 0.90),
    );
    emit_slot_guid_row(
        s,
        prop_name,
        entry,
        drafts
            .exposed_slot_guids
            .entry(prop_name.to_string())
            .or_default(),
        notifier,
    );
}

fn emit_exposed_prop_editor(
    s: &mut UiScope<'_>,
    prop_name: &str,
    val: &UiExposedPropValue,
    entry: &mut UiTemplateCatalogEntry,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    match val {
        UiExposedPropValue::Text(txt) => s.prop_text_val(prop_name, txt, |next| {
            apply_exposed(entry, prop_name, UiExposedPropValue::Text(next), notifier)
        }),
        UiExposedPropValue::Bool(b) => {
            s.prop_toggle(prop_name, *b, || {
                apply_exposed(entry, prop_name, UiExposedPropValue::Bool(!*b), notifier)
            });
        }
        UiExposedPropValue::Int(i) => s.prop_i64_val(prop_name, *i, -10_000..=10_000, |next| {
            apply_exposed(entry, prop_name, UiExposedPropValue::Int(next), notifier)
        }),
        UiExposedPropValue::Float(f) => {
            s.prop_f32_val(prop_name, *f, -10_000.0..=10_000.0, 0.05, |next| {
                apply_exposed(entry, prop_name, UiExposedPropValue::Float(next), notifier)
            })
        }
        UiExposedPropValue::Color(rgba) => s.prop_color_rgba_val(prop_name, *rgba, |next| {
            apply_exposed(entry, prop_name, UiExposedPropValue::Color(next), notifier)
        }),
        UiExposedPropValue::Enum(cur) => {
            emit_enum_exposed_editor(s, prop_name, cur, entry, notifier)
        }
        UiExposedPropValue::Asset(guid) => {
            emit_asset_exposed_editor(s, prop_name, *guid, entry, drafts, notifier)
        }
        UiExposedPropValue::Slot(guid) => {
            emit_slot_exposed_editor(s, prop_name, *guid, entry, drafts, notifier)
        }
    }
}

fn emit_exposed_props(
    s: &mut UiScope<'_>,
    entry: &mut UiTemplateCatalogEntry,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    entry
        .exposed_values
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<Vec<_>>()
        .into_iter()
        .for_each(|(name, val)| emit_exposed_prop_editor(s, &name, &val, entry, drafts, notifier));
}

fn emit_catalog_entry(
    s: &mut UiScope<'_>,
    entry: &mut UiTemplateCatalogEntry,
    drafts: &mut UiDesignerDraftInputs,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        s,
        "UiProtoTplSummary",
        StackString::<96>::from_args(format_args!(
            "{} • {} props • {} cells",
            entry.asset.name,
            entry.asset.exposed_props.len(),
            entry.variant_matrix_combinations().len()
        ))
        .as_str(),
        9.5,
        Color::rgba(0.84, 0.90, 0.96, 0.95),
    );
    entry
        .asset
        .variant_set
        .axes
        .clone()
        .iter()
        .enumerate()
        .for_each(|(axis_idx, axis)| {
            emit_variant_axis_row(s, axis_idx, &axis.name, &axis.options, entry, notifier);
        });
    s.divider_themed();
    s.column_with()
        .gap(6.0)
        .show(|props| emit_exposed_props(props, entry, drafts, notifier));
}

fn emit_prototype_scroll_body(
    scroll: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scroll.column_with().gap(10.0).show(|body| {
        emit_flow_card(body, state, action_bus, notifier);
        emit_catalog_card(body, state, drafts, action_bus, notifier);
        emit_import_and_usage_section(
            body,
            state.usage_scan_summary.as_ref(),
            &mut state.usage_filter,
            &mut state.usage_page,
            action_bus,
            notifier,
        );
    });
}

fn emit_flow_card(
    body: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    body.container(proto_card_style(), |card| {
        emit_flow_controls(
            card,
            &mut state.flow_prototype,
            &state.action_graph_editor.asset,
            action_bus,
            notifier,
        );
        emit_flow_stack_status(card, &state.flow_prototype);
        emit_flow_routes(card, &mut state.flow_prototype, notifier);
    });
}

fn emit_catalog_card(
    body: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    body.container(proto_card_style(), |card| {
        emit_catalog_section(
            card,
            &mut state.template_catalog,
            drafts,
            action_bus,
            notifier,
        );
    });
}

/// Renders the right-hand Template Catalog & Clickable Screen Flow Prototype pane when
/// `state.show_prototype_pane` is `true`.
pub fn build_prototype_pane(
    scope: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    drafts: &mut UiDesignerDraftInputs,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !state.show_prototype_pane {
        return;
    }
    scope.container_tagged(
        "UiDesignerProtoPane",
        side_pane_style(PROTO_PANE_WIDTH),
        WidgetRole::Default,
        UI_DESIGNER_TAG_PROTO_PANEL,
        |pane| {
            pane.scroll_area(
                "UiDesignerProtoScroll",
                UI_DESIGNER_TAG_PROTO_SCROLL,
                None,
                |scroll| emit_prototype_scroll_body(scroll, state, drafts, action_bus, notifier),
            );
        },
    );
}
