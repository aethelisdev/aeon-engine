// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! External UI asset importer toolbar and interactive dependency/orphan usage scanner list.

use super::super::super::types::{UiAssetImportKind, UiDesignerHostAction};
use super::super::audit::label_text;
use super::super::live_debug::section_title;
use super::view::emit_asset_btn;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{UiUsageFilterMode, UiUsageScanSummary};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::path::{Path, PathBuf};

/// Tag triggering a cross-asset UI reference and orphan usage scan.
pub const UI_DESIGNER_TAG_PROTO_SCAN_USAGE: u64 =
    UiTag::from_str("ui_designer.proto.scan_usage").raw();
/// Tag selecting the `All` filter inside the usage scanner list.
pub const UI_DESIGNER_TAG_USAGE_FILTER_ALL: u64 =
    UiTag::from_str("ui_designer.proto.usage_filter.all").raw();
/// Tag selecting the `Refs` filter inside the usage scanner list.
pub const UI_DESIGNER_TAG_USAGE_FILTER_EDGES: u64 =
    UiTag::from_str("ui_designer.proto.usage_filter.edges").raw();
/// Tag selecting the `Orphans` filter inside the usage scanner list.
pub const UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS: u64 =
    UiTag::from_str("ui_designer.proto.usage_filter.orphans").raw();

const UI_DESIGNER_TAG_IMPORT_BASE: UiTag = UiTag::from_str("ui_designer.import");
const UI_DESIGNER_TAG_USAGE_EDGE_BASE: UiTag = UiTag::from_str("ui_designer.proto.usage_edge");
const UI_DESIGNER_TAG_USAGE_ORPHAN_BASE: UiTag = UiTag::from_str("ui_designer.proto.usage_orphan");

const MAX_USAGE_ROWS_SHOWN: usize = 512;

/// Deterministic semantic tag for an external UI importer button (`idx` in `0..5`).
#[inline]
#[must_use]
pub const fn make_ui_import_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_IMPORT_BASE.indexed(idx as u64).raw()
}

/// Deterministic semantic tag for a clickable dependency edge row.
#[inline]
#[must_use]
pub const fn make_usage_edge_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_USAGE_EDGE_BASE.indexed(idx as u64).raw()
}

/// Deterministic semantic tag for a clickable orphan document row.
#[inline]
#[must_use]
pub const fn make_usage_orphan_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_USAGE_ORPHAN_BASE.indexed(idx as u64).raw()
}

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

fn emit_filter_btn(
    r: &mut UiScope<'_>,
    label: &'static str,
    tag: u64,
    mode: UiUsageFilterMode,
    active_filter: &mut UiUsageFilterMode,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    r.add(
        ToolbarButton::new(label)
            .active(*active_filter == mode)
            .tag(tag),
    )
    .on_click(|| {
        *active_filter = mode;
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

fn emit_usage_lists(
    scroll: &mut UiScope<'_>,
    rep: &UiUsageScanSummary,
    active_filter: UiUsageFilterMode,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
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
            .take(MAX_USAGE_ROWS_SHOWN)
            .enumerate()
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
            .take(MAX_USAGE_ROWS_SHOWN)
            .enumerate()
            .for_each(|(idx, path)| emit_orphan_row(s, idx, path, action_bus, notifier));
    });
}

fn emit_usage_report(
    scroll: &mut UiScope<'_>,
    rep: &UiUsageScanSummary,
    active_filter: &mut UiUsageFilterMode,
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
            notifier,
        );
        emit_filter_btn(
            r,
            "Refs",
            UI_DESIGNER_TAG_USAGE_FILTER_EDGES,
            UiUsageFilterMode::Edges,
            active_filter,
            notifier,
        );
        emit_filter_btn(
            r,
            "Orphans",
            UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS,
            UiUsageFilterMode::Orphans,
            active_filter,
            notifier,
        );
    });
    emit_usage_lists(scroll, rep, *active_filter, action_bus, notifier);
}

/// Emits the external UI importers row and interactive dependency/orphan reference scanner.
pub(super) fn emit_import_and_usage_section(
    scroll: &mut UiScope<'_>,
    usage: Option<&UiUsageScanSummary>,
    active_filter: &mut UiUsageFilterMode,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    section_title(scroll, "UiProtoImportHdr", "IMPORT & REFERENCES");
    scroll.row(|r| {
        IMPORT_BUTTONS.iter().for_each(|spec| {
            emit_asset_btn(
                r,
                spec.label,
                make_ui_import_tag(spec.idx),
                UiDesignerHostAction::ImportUiAssetDialog(spec.kind),
                action_bus,
                notifier,
            )
        });
    });
    emit_asset_btn(
        scroll,
        "Scan Refs",
        UI_DESIGNER_TAG_PROTO_SCAN_USAGE,
        UiDesignerHostAction::ScanUiAssetUsage,
        action_bus,
        notifier,
    );
    usage.into_iter().for_each(|rep| {
        emit_usage_report(scroll, rep, active_filter, action_bus, notifier);
    });
}
