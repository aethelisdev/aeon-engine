// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Text UI Asset Visual Diff Preview Pane
//!
//! Renders a pure declarative line-level diff summary (`+added` / `-removed` / context) for
//! versioned text UI assets (`.aeuitree`, `.aeuitemplate`, `.aeuistyle`, `.aeuitheme`, etc.).
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::types::{UiDesignerHostAction, UiDesignerState};
use super::audit::{label_text, side_pane_style};
use super::live_debug::section_title;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{UiDiffLine, UiDiffLineKind, UiTextDiffReport};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const DIFF_PANE_WIDTH: f32 = 280.0;

/// Tag for the toolbar button toggling the Visual Diff Preview pane.
pub const UI_DESIGNER_TAG_DIFF_TOGGLE_BTN: u64 = UiTag::from_str("ui_designer.toolbar.diff").raw();
/// Tag for the Visual Diff Preview side pane root container.
pub const UI_DESIGNER_TAG_DIFF_PANEL: u64 = UiTag::from_str("ui_designer.diff.panel").raw();
/// Tag for clearing the active diff preview snapshot.
pub const UI_DESIGNER_TAG_DIFF_CLEAR_BTN: u64 = UiTag::from_str("ui_designer.diff.clear").raw();
/// Tag for opening a text UI asset file picker to compute its live `HEAD` git diff.
pub const UI_DESIGNER_TAG_DIFF_OPEN_BTN: u64 = UiTag::from_str("ui_designer.diff.open").raw();
/// Tag for the scrollable diff lines area.
pub const UI_DESIGNER_TAG_DIFF_SCROLL: u64 = UiTag::from_str("ui_designer.diff.scroll").raw();

#[must_use]
const fn diff_line_prefix(kind: UiDiffLineKind) -> &'static str {
    match kind {
        UiDiffLineKind::Context => " ",
        UiDiffLineKind::Added => "+",
        UiDiffLineKind::Removed => "-",
    }
}

#[must_use]
const fn diff_line_color(kind: UiDiffLineKind) -> Color {
    match kind {
        UiDiffLineKind::Context => Color::rgba(0.76, 0.80, 0.88, 0.85),
        UiDiffLineKind::Added => Color::rgba(0.36, 0.88, 0.56, 0.98),
        UiDiffLineKind::Removed => Color::rgba(0.96, 0.44, 0.44, 0.98),
    }
}

fn emit_diff_header(
    pane: &mut UiScope<'_>,
    report: &mut UiTextDiffReport,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    section_title(pane, "UiDiffHeader", "VISUAL GIT DIFF");
    pane.row(|r| {
        label_text(
            r,
            "UiDiffCounts",
            StackString::<48>::from_args(format_args!(
                "+{}  -{}  ={}",
                report.added_count, report.removed_count, report.unchanged_count
            ))
            .as_str(),
            9.5,
            Color::rgba(0.84, 0.88, 0.94, 0.95),
        );
        r.add(
            ToolbarButton::new("Git Diff")
                .tag(UI_DESIGNER_TAG_DIFF_OPEN_BTN)
                .tooltip("Pick a text UI asset file and compare working tree against HEAD"),
        )
        .on_click(|| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::OpenGitDiffDialog,
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
        r.add(
            ToolbarButton::new("Clear")
                .tag(UI_DESIGNER_TAG_DIFF_CLEAR_BTN)
                .tooltip("Clear the active text UI diff summary"),
        )
        .on_click(|| {
            *report = UiTextDiffReport::default();
            notifier.tag_redraw(PanelId::UiDesigner);
        });
    });
}

fn emit_diff_line(scroll: &mut UiScope<'_>, line: &UiDiffLine) {
    label_text(
        scroll,
        "UiDiffLine",
        StackString::<128>::from_args(format_args!(
            "{} {}",
            diff_line_prefix(line.kind),
            line.text
        ))
        .as_str(),
        9.0,
        diff_line_color(line.kind),
    );
}

fn emit_diff_lines(scroll: &mut UiScope<'_>, report: &UiTextDiffReport) {
    scroll.when(report.lines.is_empty(), |s| {
        label_text(
            s,
            "UiDiffEmpty",
            "No diff loaded.",
            10.0,
            Color::rgba(0.58, 0.62, 0.70, 0.90),
        );
    });
    for line in &report.lines {
        emit_diff_line(scroll, line);
    }
}

/// Renders the right-hand Visual Git Diff preview pane when `state.show_diff_pane` is `true`.
pub fn build_diff_preview_pane(
    scope: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !state.show_diff_pane {
        return;
    }
    scope.container_tagged(
        "UiDesignerDiffPane",
        side_pane_style(DIFF_PANE_WIDTH),
        WidgetRole::Default,
        UI_DESIGNER_TAG_DIFF_PANEL,
        |pane| {
            emit_diff_header(pane, &mut state.asset_diff_preview, action_bus, notifier);
            pane.divider_themed();
            pane.scroll_area(
                "UiDesignerDiffScroll",
                UI_DESIGNER_TAG_DIFF_SCROLL,
                None,
                |scroll| emit_diff_lines(scroll, &state.asset_diff_preview),
            );
        },
    );
}
