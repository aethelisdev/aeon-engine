// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Text UI Asset Visual Diff Preview Pane
//!
//! Renders a pure declarative line-level diff summary (`+added` / `-removed` / context) for
//! versioned text UI assets (`.aeuitree`, `.aeuitemplate`, `.aeuistyle`, `.aeuitheme`, etc.).
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::super::types::{UiDesignerHostAction, UiDesignerState};
use super::audit::{label_text, side_card_style, side_pane_style, side_status_well_style};
use super::live_debug::section_title;
use super::splitter::emit_vertical_pane_splitter;
use crate::ui::iris_bridge::ui_designer::tags::UI_DESIGNER_TAG_SPLIT_DIFF;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{UiDiffLine, UiDiffLineKind, UiTextDiffReport};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_DIFF_CLEAR_BTN, UI_DESIGNER_TAG_DIFF_OPEN_BTN, UI_DESIGNER_TAG_DIFF_PANEL,
    UI_DESIGNER_TAG_DIFF_SCROLL, UI_DESIGNER_TAG_DIFF_TOGGLE_BTN,
};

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
    pane.row_with().gap(6.0).show(|r| {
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

fn emit_diff_pane_body(
    pane: &mut UiScope<'_>,
    report: &mut UiTextDiffReport,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    pane.container(side_card_style(), |card| {
        emit_diff_header(card, report, action_bus, notifier);
    });
    pane.container(side_status_well_style(), |well| {
        well.scroll_area(
            "UiDesignerDiffScroll",
            UI_DESIGNER_TAG_DIFF_SCROLL,
            None,
            |scroll| emit_diff_lines(scroll, report),
        );
    });
}

/// Renders the right-hand Visual Git Diff preview pane when `state.show_diff_pane` is `true`.
pub fn build_diff_preview_pane(
    scope: &mut UiScope<'_>,
    state: &mut UiDesignerState,
    pane_width: &mut f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if !state.show_diff_pane {
        return;
    }
    emit_vertical_pane_splitter(
        scope,
        UI_DESIGNER_TAG_SPLIT_DIFF,
        pane_width,
        true,
        notifier,
    );
    scope.container_tagged(
        "UiDesignerDiffPane",
        side_pane_style(*pane_width),
        WidgetRole::Default,
        UI_DESIGNER_TAG_DIFF_PANEL,
        |pane| emit_diff_pane_body(pane, &mut state.asset_diff_preview, action_bus, notifier),
    );
}
