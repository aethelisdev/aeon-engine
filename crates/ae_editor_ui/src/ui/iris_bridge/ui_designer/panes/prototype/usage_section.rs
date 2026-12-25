// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! External UI asset importer toolbar and interactive dependency/orphan usage scanner list.

use super::super::super::types::{UiAssetImportKind, UiDesignerHostAction};
use super::super::audit::label_text;
use super::view::{emit_asset_btn, proto_card_style, proto_section_header};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{UiUsageFilterMode, UiUsageScanSummary};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::path::{Path, PathBuf};

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_PROTO_SCAN_USAGE, UI_DESIGNER_TAG_USAGE_FILTER_ALL,
    UI_DESIGNER_TAG_USAGE_FILTER_EDGES, UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS,
    UI_DESIGNER_TAG_USAGE_PAGE_NEXT, UI_DESIGNER_TAG_USAGE_PAGE_PREV, make_ui_import_tag,
    make_usage_edge_tag, make_usage_orphan_tag,
};

const MAX_USAGE_ROWS_SHOWN: usize = 512;

struct ImportButtonSpec {
    label: &'static str,
    idx: usize,
    kind: UiAssetImportKind,
}

const IMPORT_BUTTONS: &[ImportButtonSpec] = &[
    ImportButtonSpec {
        label: "Design",
        idx: 0,
        kind: UiAssetImportKind::DesignJson,
    },
    ImportButtonSpec {
        label: "PSD",
        idx: 1,
        kind: UiAssetImportKind::Psd,
    },
    ImportButtonSpec {
        label: "SVG",
        idx: 2,
        kind: UiAssetImportKind::Svg,
    },
    ImportButtonSpec {
        label: "Anim",
        idx: 3,
        kind: UiAssetImportKind::VectorAnimJson,
    },
    ImportButtonSpec {
        label: "AEVS",
        idx: 4,
        kind: UiAssetImportKind::VectorStateMachine,
    },
];

#[must_use]
fn display_leaf(raw: &str) -> &str {
    Path::new(raw)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(raw)
}

#[must_use]
const fn usage_max_len(rep: &UiUsageScanSummary, filter: UiUsageFilterMode) -> usize {
    match filter {
        UiUsageFilterMode::All => {
            if rep.edges.len() > rep.orphans.len() {
                rep.edges.len()
            } else {
                rep.orphans.len()
            }
        }
        UiUsageFilterMode::Edges => rep.edges.len(),
        UiUsageFilterMode::Orphans => rep.orphans.len(),
    }
}

#[must_use]
const fn usage_total_pages(total: usize) -> usize {
    if total == 0 {
        1
    } else {
        total.div_ceil(MAX_USAGE_ROWS_SHOWN)
    }
}

fn emit_filter_btn(
    r: &mut UiScope<'_>,
    label: &'static str,
    tag: u64,
    mode: UiUsageFilterMode,
    active_filter: &mut UiUsageFilterMode,
    usage_page: &mut usize,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    r.add(
        ToolbarButton::new(label)
            .active(*active_filter == mode)
            .tag(tag),
    )
    .on_click(|| {
        *active_filter = mode;
        *usage_page = 0;
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_edge_row(
    scroll: &mut UiScope<'_>,
    idx: usize,
    src: &str,
    dst: &str,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scroll
        .add(
            ToolbarButton::from_args(format_args!(
                "{} → {}",
                display_leaf(src),
                display_leaf(dst)
            ))
            .tag(make_usage_edge_tag(idx))
            .tooltip(src),
        )
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::ComputeFileGitDiff(PathBuf::from(src)),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_orphan_row(
    scroll: &mut UiScope<'_>,
    idx: usize,
    path: &str,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scroll
        .add(
            ToolbarButton::from_args(format_args!("○ {}", display_leaf(path)))
                .tag(make_usage_orphan_tag(idx))
                .tooltip(path),
        )
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::ComputeFileGitDiff(PathBuf::from(path)),
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_usage_page_bar(
    scroll: &mut UiScope<'_>,
    label: &'static str,
    total: usize,
    page: &mut usize,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if total <= MAX_USAGE_ROWS_SHOWN {
        return;
    }
    label_text(
        scroll,
        "UiProtoUsageOverflow",
        StackString::<96>::from_args(format_args!(
            "{label}: showing {}–{} of {total} (page {}/{})",
            (*page).saturating_mul(MAX_USAGE_ROWS_SHOWN).min(total) + 1,
            (*page)
                .saturating_add(1)
                .saturating_mul(MAX_USAGE_ROWS_SHOWN)
                .min(total),
            (*page) + 1,
            usage_total_pages(total),
        ))
        .as_str(),
        8.5,
        Color::rgba(0.95, 0.78, 0.36, 0.95),
    );
    scroll.row(|r| {
        r.add(ToolbarButton::new("Prev").tag(UI_DESIGNER_TAG_USAGE_PAGE_PREV))
            .on_click(|| {
                *page = page.saturating_sub(1);
                notifier.tag_redraw(PanelId::UiDesigner);
            });
        r.add(ToolbarButton::new("Next").tag(UI_DESIGNER_TAG_USAGE_PAGE_NEXT))
            .on_click(|| {
                *page = (*page + 1).min(usage_total_pages(total).saturating_sub(1));
                notifier.tag_redraw(PanelId::UiDesigner);
            });
    });
}

fn emit_usage_lists(
    scroll: &mut UiScope<'_>,
    rep: &UiUsageScanSummary,
    active_filter: UiUsageFilterMode,
    usage_page: &mut usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    *usage_page =
        (*usage_page).min(usage_total_pages(usage_max_len(rep, active_filter)).saturating_sub(1));
    scroll.when(active_filter != UiUsageFilterMode::Orphans, |s| {
        s.when(!rep.edges.is_empty(), |inner| {
            label_text(
                inner,
                "UiProtoUsageEdgesHdr",
                "REFERENCES",
                8.5,
                Color::rgba(0.62, 0.78, 0.92, 0.85),
            );
        });
        rep.edges
            .iter()
            .enumerate()
            .skip((*usage_page).saturating_mul(MAX_USAGE_ROWS_SHOWN))
            .take(MAX_USAGE_ROWS_SHOWN)
            .for_each(|(idx, (src, dst))| emit_edge_row(s, idx, src, dst, action_bus, notifier));
    });
    scroll.when(active_filter != UiUsageFilterMode::Edges, |s| {
        s.when(!rep.orphans.is_empty(), |inner| {
            label_text(
                inner,
                "UiProtoUsageOrphansHdr",
                "ORPHANS",
                8.5,
                Color::rgba(0.92, 0.74, 0.48, 0.90),
            );
        });
        rep.orphans
            .iter()
            .enumerate()
            .skip((*usage_page).saturating_mul(MAX_USAGE_ROWS_SHOWN))
            .take(MAX_USAGE_ROWS_SHOWN)
            .for_each(|(idx, path)| emit_orphan_row(s, idx, path, action_bus, notifier));
    });
    emit_usage_page_bar(
        scroll,
        "Rows",
        usage_max_len(rep, active_filter),
        usage_page,
        notifier,
    );
}

fn emit_usage_report(
    scroll: &mut UiScope<'_>,
    rep: &UiUsageScanSummary,
    active_filter: &mut UiUsageFilterMode,
    usage_page: &mut usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        scroll,
        "UiProtoUsageStats",
        StackString::<64>::from_args(format_args!(
            "Docs: {} · Refs: {} · Orphans: {}",
            rep.doc_count, rep.edge_count, rep.orphan_count
        ))
        .as_str(),
        9.5,
        Color::rgba(0.68, 0.86, 0.96, 0.95),
    );
    scroll.row(|r| {
        emit_filter_btn(
            r,
            "All",
            UI_DESIGNER_TAG_USAGE_FILTER_ALL,
            UiUsageFilterMode::All,
            active_filter,
            usage_page,
            notifier,
        );
        emit_filter_btn(
            r,
            "Refs",
            UI_DESIGNER_TAG_USAGE_FILTER_EDGES,
            UiUsageFilterMode::Edges,
            active_filter,
            usage_page,
            notifier,
        );
        emit_filter_btn(
            r,
            "Orphans",
            UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS,
            UiUsageFilterMode::Orphans,
            active_filter,
            usage_page,
            notifier,
        );
    });
    emit_usage_lists(
        scroll,
        rep,
        *active_filter,
        usage_page,
        action_bus,
        notifier,
    );
}

fn emit_import_button_range(
    r: &mut UiScope<'_>,
    specs: &[ImportButtonSpec],
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    specs.iter().for_each(|spec| {
        emit_asset_btn(
            r,
            spec.label,
            make_ui_import_tag(spec.idx),
            UiDesignerHostAction::ImportUiAssetDialog(spec.kind),
            action_bus,
            notifier,
        )
    });
}

/// Emits the external UI importers card with balanced 2x3 action rows and reference scanner.
pub(super) fn emit_import_and_usage_section(
    scroll: &mut UiScope<'_>,
    usage: Option<&UiUsageScanSummary>,
    active_filter: &mut UiUsageFilterMode,
    usage_page: &mut usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scroll.container(proto_card_style(), |card| {
        proto_section_header(card, "UiProtoImportHdr", "IMPORT & REFERENCES");
        card.row_with()
            .gap(6.0)
            .show(|r| emit_import_button_range(r, &IMPORT_BUTTONS[..3], action_bus, notifier));
        card.row_with().gap(6.0).show(|r| {
            emit_import_button_range(r, &IMPORT_BUTTONS[3..], action_bus, notifier);
            emit_asset_btn(
                r,
                "Scan Refs",
                UI_DESIGNER_TAG_PROTO_SCAN_USAGE,
                UiDesignerHostAction::ScanUiAssetUsage,
                action_bus,
                notifier,
            );
        });
        usage.into_iter().for_each(|rep| {
            emit_usage_report(card, rep, active_filter, usage_page, action_bus, notifier);
        });
    });
}
