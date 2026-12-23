// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Template Variant Catalog & Clickable Screen Flow Prototype Pane
//!
//! Renders the declarative right-hand pane for inspecting typed `.aeuitemplate` `ExposedProp`
//! declarations, selecting `Size x State` Variant Set options, and executing live clickable
//! `.aeuiflow` (`Push`, `Replace`, `Pop`, `Back`) transitions without entering Play mode.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::designer_audit::{label_text, side_pane_style};
use super::live_debug_pane::section_title;
use super::types::UiDesignerState;
use crate::ui::panel_layout::PanelId;
use ae_uidesign::{
    UiFlowPrototypeState, UiTemplateCatalogEntry, UiTemplateCatalogState, flow_outcome_label,
    nav_mode_label,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

const PROTO_PANE_WIDTH: f32 = 264.0;

/// Tag for the toolbar button toggling the Template Catalog & Flow Prototype pane.
pub const UI_DESIGNER_TAG_PROTO_TOGGLE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.proto").raw();
/// Tag for the Prototype & Variant Catalog side pane root container.
pub const UI_DESIGNER_TAG_PROTO_PANEL: u64 = UiTag::from_str("ui_designer.proto.panel").raw();
/// Tag for starting or stopping live clickable Screen Flow preview mode.
pub const UI_DESIGNER_TAG_PROTO_RUN_BTN: u64 = UiTag::from_str("ui_designer.proto.run").raw();
/// Tag for triggering `Back` / `Pop` inside the live prototype stack.
pub const UI_DESIGNER_TAG_PROTO_BACK_BTN: u64 = UiTag::from_str("ui_designer.proto.back").raw();
/// Tag for resetting the prototype stack back to `initial_screen`.
pub const UI_DESIGNER_TAG_PROTO_RESET_BTN: u64 = UiTag::from_str("ui_designer.proto.reset").raw();
/// Tag for the scrollable content area inside the Prototype pane.
pub const UI_DESIGNER_TAG_PROTO_SCROLL: u64 = UiTag::from_str("ui_designer.proto.scroll").raw();

const UI_DESIGNER_TAG_PROTO_ROUTE_BASE: UiTag = UiTag::from_str("ui_designer.proto.route");
const UI_DESIGNER_TAG_PROTO_VARIANT_BASE: UiTag = UiTag::from_str("ui_designer.proto.variant");

/// Constructs a deterministic tag for a clickable `.aeuiflow` route button.
#[inline]
#[must_use]
pub const fn make_proto_route_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_PROTO_ROUTE_BASE.indexed(idx as u64).raw()
}

/// Constructs a deterministic tag for a clickable `(axis, option)` variant button.
#[inline]
#[must_use]
pub const fn make_proto_variant_tag(axis_idx: usize, opt_idx: usize) -> u64 {
    UI_DESIGNER_TAG_PROTO_VARIANT_BASE
        .indexed((axis_idx as u64) * 64 + (opt_idx as u64))
        .raw()
}

#[must_use]
const fn toggle_run_label(active: bool) -> &'static str {
    if active { "Stop" } else { "Start Preview" }
}

fn emit_flow_controls(
    s: &mut UiScope<'_>,
    flow: &mut UiFlowPrototypeState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    section_title(s, "UiProtoFlowHdr", "SCREEN FLOW PROTOTYPE");
    s.row(|r| {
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
}

fn toggle_flow_active(flow: &mut UiFlowPrototypeState) {
    if flow.active {
        flow.exit();
    } else {
        flow.enter().ok();
    }
}

fn emit_flow_stack_status(s: &mut UiScope<'_>, flow: &UiFlowPrototypeState) {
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
    label_text(
        s,
        "UiProtoAxisLabel",
        axis_name,
        9.5,
        Color::rgba(0.68, 0.76, 0.88, 0.95),
    );
    s.row(|r| {
        for (opt_idx, opt) in options.iter().enumerate() {
            emit_variant_option_btn(r, axis_idx, opt_idx, axis_name, opt, entry, notifier);
        }
    });
}

fn emit_catalog_section(
    s: &mut UiScope<'_>,
    catalog: &mut UiTemplateCatalogState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    section_title(s, "UiProtoCatHdr", "TEMPLATE VARIANTS");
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
        emit_catalog_entry(s, entry, notifier);
    });
}

fn emit_catalog_entry(
    s: &mut UiScope<'_>,
    entry: &mut UiTemplateCatalogEntry,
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
}

fn emit_prototype_scroll_body(
    scroll: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_flow_controls(scroll, &mut state.flow_prototype, notifier);
    emit_flow_stack_status(scroll, &state.flow_prototype);
    emit_flow_routes(scroll, &mut state.flow_prototype, notifier);
    scroll.divider_themed();
    emit_catalog_section(scroll, &mut state.template_catalog, notifier);
}

/// Renders the right-hand Template Catalog & Clickable Screen Flow Prototype pane when
/// `state.show_prototype_pane` is `true`.
pub fn build_prototype_pane(
    scope: &mut UiScope<'_>,
    state: &mut UiDesignerState,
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
                |scroll| emit_prototype_scroll_body(scroll, state, notifier),
            );
        },
    );
}
