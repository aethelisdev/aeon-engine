// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Live UI Debugger & Per-Widget Profiler Pane
//!
//! Renders the declarative right-hand runtime UI inspection pane surfacing dirty invalidation
//! reasons (`DirtyReason`), stylesheet cascade provenance (`StyleSourceTrace`), hit-test and
//! touch-slop overlay toggles, binding diagnostics, DOM event propagation history, and per-widget
//! CPU microsecond timings.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::audit::{
    label_text, side_card_style, side_pane_style, side_section_header, side_status_well_style,
};
use super::splitter::emit_vertical_pane_splitter;
use crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_SPLIT_DEBUG;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_ui::{
    UiDebuggerState, UiHitTestProbe, UiNodeDebugReport, UiWidgetCpuCost, format_dirty_reason,
    format_event_phase, format_reject_reason, format_style_origin_summary,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const TOP_COST_LIMIT: usize = 5;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_DEBUG_CLEAR_BTN, UI_DESIGNER_TAG_DEBUG_HIT_OVERLAY_BTN,
    UI_DESIGNER_TAG_DEBUG_PANEL, UI_DESIGNER_TAG_DEBUG_SCROLL, UI_DESIGNER_TAG_DEBUG_TOGGLE_BTN,
    make_debug_cost_row_tag,
};

/// Draws visual `rect` and touch-slop `hit_test_rect` debug outlines for the latest hit-test
/// probe path when debugger overlays are enabled.
pub fn draw_hit_test_overlay(pz: &mut PanZoomScope<'_, '_>, debugger: &UiDebuggerState) {
    if !debugger.enabled || !debugger.show_hit_test_overlay {
        return;
    }
    debugger
        .inspector_trace
        .last_hit_test_path
        .iter()
        .for_each(|probe| draw_single_probe_overlay(pz, probe));
}

fn draw_single_probe_overlay(pz: &mut PanZoomScope<'_, '_>, probe: &UiHitTestProbe) {
    pz.draw_filled_rect_virtual(
        [
            probe.hit_test_rect.min_x,
            probe.hit_test_rect.min_y,
            probe.hit_test_rect.max_x,
            probe.hit_test_rect.max_y,
        ],
        Color::rgba(0.96, 0.72, 0.18, 0.08),
        Some(Color::rgba(0.96, 0.72, 0.18, 0.78)),
        1.0,
        0.0,
    );
    pz.draw_filled_rect_virtual(
        [
            probe.rect.min_x,
            probe.rect.min_y,
            probe.rect.max_x,
            probe.rect.max_y,
        ],
        if probe.matched {
            Color::rgba(0.24, 0.88, 0.56, 0.14)
        } else {
            Color::rgba(0.22, 0.78, 0.96, 0.06)
        },
        Some(if probe.matched {
            Color::rgba(0.24, 0.88, 0.56, 0.95)
        } else {
            Color::rgba(0.22, 0.78, 0.96, 0.75)
        }),
        if probe.matched { 2.0 } else { 1.0 },
        0.0,
    );
}

#[must_use]
fn cost_row_style() -> Style {
    Style::new()
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::SpaceBetween)
        .padding_insets(Insets::new(3.0, 5.0, 3.0, 5.0))
        .border_radius(3.0)
        .background(Color::rgba(0.11, 0.13, 0.17, 0.85))
        .hover_background(Color::rgba(0.18, 0.22, 0.29, 0.95))
}

pub(in crate::ui::iris_bridge::ui_designer) fn section_title(
    s: &mut UiScope<'_>,
    name: &str,
    title: &str,
) {
    side_section_header(s, name, title);
}

fn emit_debug_controls(
    pane: &mut UiScope<'_>,
    debugger: &mut UiDebuggerState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    section_title(pane, "UiDbgHeader", "LIVE UI DEBUGGER");
    pane.row_with().gap(6.0).show(|r| {
        r.add(
            ToolbarButton::new("Hit Overlay")
                .active(debugger.show_hit_test_overlay)
                .tag(UI_DESIGNER_TAG_DEBUG_HIT_OVERLAY_BTN)
                .tooltip("Overlay visual bounds (cyan) and touch-slop hit bounds (amber)"),
        )
        .on_click(|| {
            debugger.show_hit_test_overlay = !debugger.show_hit_test_overlay;
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(
            ToolbarButton::new("Clear")
                .tag(UI_DESIGNER_TAG_DEBUG_CLEAR_BTN)
                .tooltip("Clear dirty, style, event, binding, and CPU samples"),
        )
        .on_click(|| {
            debugger.clear_frame_samples();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
}

fn emit_dirty_reasons(s: &mut UiScope<'_>, report: &UiNodeDebugReport) {
    section_title(s, "UiDbgDirtyHdr", "DIRTY REASONS");
    s.when(report.dirty_reasons.is_empty(), |inner| {
        label_text(
            inner,
            "UiDbgDirtyNone",
            "Clean (no invalidation recorded)",
            10.0,
            Color::rgba(0.45, 0.86, 0.62, 0.92),
        );
    });
    report.dirty_reasons.iter().for_each(|reason| {
        label_text(
            s,
            "UiDbgDirtyItem",
            format_dirty_reason(*reason),
            10.0,
            Color::rgba(0.96, 0.68, 0.24, 0.95),
        );
    });
}

fn emit_style_provenance(s: &mut UiScope<'_>, report: &UiNodeDebugReport) {
    section_title(s, "UiDbgStyleHdr", "STYLE CASCADE");
    s.when(report.style_trace.is_none(), |inner| {
        label_text(
            inner,
            "UiDbgStyleNone",
            "No StyleSourceTrace recorded",
            10.0,
            Color::rgba(0.58, 0.62, 0.70, 0.90),
        );
    });
    report.style_trace.iter().for_each(|trace| {
        trace.sources.iter().for_each(|(prop, origin)| {
            label_text(
                s,
                "UiDbgStyleItem",
                format!("{prop:?}: {}", format_style_origin_summary(origin)).as_str(),
                9.5,
                Color::rgba(0.76, 0.86, 0.98, 0.95),
            );
        });
    });
}

fn emit_cpu_breakdown(s: &mut UiScope<'_>, cost: UiWidgetCpuCost) {
    section_title(s, "UiDbgCpuHdr", "CPU COST (µs)");
    label_text(
        s,
        "UiDbgCpuTotal",
        StackString::<96>::from_args(format_args!(
            "Total {:.1}µs (L:{:.1} S:{:.1} B:{:.1} E:{:.1} Ev:{:.1})",
            cost.total_us(),
            cost.layout_us,
            cost.style_us,
            cost.binding_us,
            cost.draw_emit_us,
            cost.event_us
        ))
        .as_str(),
        9.5,
        Color::rgba(0.84, 0.90, 0.96, 0.95),
    );
}

fn emit_hit_probe_summary(s: &mut UiScope<'_>, probe: Option<UiHitTestProbe>) {
    probe.into_iter().for_each(|p| {
        label_text(
            s,
            "UiDbgHitProbe",
            StackString::<96>::from_args(format_args!(
                "Hit z={} matched={} {}",
                p.z_index,
                p.matched,
                p.rejection_reason.map_or("OK", format_reject_reason)
            ))
            .as_str(),
            9.5,
            Color::rgba(0.92, 0.82, 0.42, 0.95),
        );
    });
}

#[must_use]
const fn stop_suffix(stopped: bool) -> &'static str {
    if stopped { " STOP" } else { "" }
}

fn emit_event_steps(s: &mut UiScope<'_>, report: &UiNodeDebugReport) {
    section_title(s, "UiDbgEvHdr", "EVENT TRACE");
    s.when(report.event_steps.is_empty(), |inner| {
        label_text(
            inner,
            "UiDbgEvNone",
            "No events visited this node",
            10.0,
            Color::rgba(0.58, 0.62, 0.70, 0.90),
        );
    });
    report.event_steps.iter().for_each(|step| {
        label_text(
            s,
            "UiDbgEvItem",
            StackString::<80>::from_args(format_args!(
                "{:?} [{}]{}",
                step.kind,
                format_event_phase(step.phase),
                stop_suffix(step.stopped_propagation)
            ))
            .as_str(),
            9.5,
            Color::rgba(0.72, 0.92, 0.80, 0.95),
        );
    });
}

fn emit_selected_node_report(s: &mut UiScope<'_>, report: &UiNodeDebugReport) {
    label_text(
        s,
        "UiDbgSelectedId",
        StackString::<48>::from_args(format_args!("Entity #{}", report.entity.to_bits().get()))
            .as_str(),
        10.5,
        Color::rgba(0.42, 0.88, 0.98, 1.0),
    );
    emit_dirty_reasons(s, report);
    emit_style_provenance(s, report);
    emit_cpu_breakdown(s, report.cpu_cost);
    emit_hit_probe_summary(s, report.hit_probe);
    emit_event_steps(s, report);
}

fn emit_top_cost_row(
    s: &mut UiScope<'_>,
    entity_bits: u64,
    cost: UiWidgetCpuCost,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    s.container_tagged(
        "UiDbgCostRow",
        cost_row_style(),
        WidgetRole::Button,
        make_debug_cost_row_tag(entity_bits),
        |row| {
            label_text(
                row,
                "UiDbgCostId",
                StackString::<32>::from_args(format_args!("#{entity_bits}")).as_str(),
                9.5,
                Color::rgba(0.84, 0.88, 0.94, 0.95),
            );
            label_text(
                row,
                "UiDbgCostUs",
                StackString::<24>::from_args(format_args!("{:.1}µs", cost.total_us())).as_str(),
                9.5,
                Color::rgba(0.96, 0.72, 0.28, 0.95),
            );
        },
    )
    .response
    .on_click(|| {
        action_bus.emit(EngineUiAction::SelectEntity(ae_ecs::Entity::from_bits(
            entity_bits,
        )));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_budget_warnings(scroll: &mut UiScope<'_>, debugger: &UiDebuggerState) {
    section_title(scroll, "UiDbgBudgetHdr", "GPU BUDGET WARNINGS");
    scroll.when(debugger.budget_warnings.is_empty(), |s| {
        label_text(
            s,
            "UiDbgBudgetOk",
            "Within budget.",
            10.0,
            Color::rgba(0.45, 0.86, 0.62, 0.92),
        );
    });
    debugger.budget_warnings.iter().for_each(|msg| {
        label_text(
            scroll,
            "UiDbgBudgetWarn",
            msg.as_str(),
            9.5,
            Color::rgba(0.96, 0.64, 0.24, 0.95),
        );
    });
}

fn emit_dbg_empty_sel_label(s: &mut UiScope<'_>) {
    label_text(
        s,
        "UiDbgNoSel",
        "Select a UI element to inspect.",
        10.0,
        Color::rgba(0.58, 0.62, 0.70, 0.90),
    );
}

fn emit_debug_inspector_card(
    body: &mut UiScope<'_>,
    selected: &[ae_ecs::Entity],
    debugger: &UiDebuggerState,
) {
    body.container(side_card_style(), |card| {
        card.when(
            debugger.selected_entity.is_none() && selected.is_empty(),
            emit_dbg_empty_sel_label,
        );
        debugger
            .selected_entity
            .or_else(|| selected.first().copied())
            .into_iter()
            .for_each(|ent| emit_selected_node_report(card, &debugger.inspect_node(ent)));
    });
}

fn emit_dbg_binding_well(well: &mut UiScope<'_>, debugger: &UiDebuggerState) {
    well.when(debugger.binding_diagnostics.is_empty(), |s| {
        label_text(
            s,
            "UiDbgBindClean",
            "No binding diagnostics.",
            10.0,
            Color::rgba(0.45, 0.86, 0.62, 0.92),
        );
    });
    debugger.binding_diagnostics.iter().for_each(|diag| {
        label_text(
            well,
            "UiDbgBindItem",
            diag.message.as_str(),
            9.5,
            Color::rgba(0.96, 0.48, 0.42, 0.95),
        );
    });
}

fn emit_debug_binding_card(body: &mut UiScope<'_>, debugger: &UiDebuggerState) {
    body.container(side_card_style(), |card| {
        section_title(card, "UiDbgBindHdr", "BINDING DIAGNOSTICS");
        card.container(side_status_well_style(), |well| {
            emit_dbg_binding_well(well, debugger);
        });
    });
}

fn emit_dbg_stats_well(well: &mut UiScope<'_>, debugger: &UiDebuggerState) {
    label_text(
        well,
        "UiDbgFrameStats",
        StackString::<64>::from_args(format_args!(
            "Q:{} T:{} G:{} L:{}",
            debugger.frame_stats.quad_count,
            debugger.frame_stats.triangle_count,
            debugger.frame_stats.glyph_count,
            debugger.frame_stats.layout_rebuilds,
        ))
        .as_str(),
        9.5,
        Color::rgba(0.68, 0.82, 0.96, 0.95),
    );
}

fn emit_debug_perf_card(body: &mut UiScope<'_>, debugger: &UiDebuggerState) {
    body.container(side_card_style(), |card| {
        section_title(card, "UiDbgStatsHdr", "FRAME STATS");
        card.container(side_status_well_style(), |well| {
            emit_dbg_stats_well(well, debugger);
        });
        emit_budget_warnings(card, debugger);
    });
}

fn emit_debug_scroll_body(
    scroll: &mut UiScope<'_>,
    selected: &[ae_ecs::Entity],
    debugger: &UiDebuggerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scroll.column_with().gap(8.0).show(|body| {
        emit_debug_inspector_card(body, selected, debugger);
        emit_debug_binding_card(body, debugger);
        emit_debug_perf_card(body, debugger);
        body.container(side_card_style(), |card| {
            section_title(card, "UiDbgTopHdr", "TOP WIDGET CPU");
            debugger
                .cpu_profiler
                .top_costliest(TOP_COST_LIMIT)
                .into_iter()
                .for_each(|(bits, cost)| emit_top_cost_row(card, bits, cost, action_bus, notifier));
        });
    });
}

/// Renders the right-hand Live UI Debugger side pane when `debugger.enabled` is `true`.
pub fn build_live_debugger_pane(
    scope: &mut UiScope<'_>,
    selected: &[ae_ecs::Entity],
    debugger: &mut UiDebuggerState,
    pane_width: &mut f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !debugger.enabled {
        return;
    }
    emit_vertical_pane_splitter(
        scope,
        UI_DESIGNER_TAG_SPLIT_DEBUG,
        pane_width,
        true,
        notifier,
    );
    scope.container_tagged(
        "UiLiveDebugPane",
        side_pane_style(*pane_width),
        WidgetRole::Default,
        UI_DESIGNER_TAG_DEBUG_PANEL,
        |pane| {
            pane.container(side_card_style(), |card| {
                emit_debug_controls(card, debugger, notifier);
            });
            pane.scroll_area(
                "UiLiveDebugScroll",
                UI_DESIGNER_TAG_DEBUG_SCROLL,
                None,
                |scroll| emit_debug_scroll_body(scroll, selected, debugger, action_bus, notifier),
            );
        },
    );
}
