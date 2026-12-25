// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Draggable vertical splitter handles resizing UI Designer side panes declaratively.

use crate::ui::panel_layout::PanelId;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

pub(crate) const SPLITTER_WIDTH_PX: f32 = 6.0;
pub(crate) const MIN_SIDE_PANE_WIDTH: f32 = 180.0;
pub(crate) const MAX_SIDE_PANE_WIDTH: f32 = 520.0;

#[must_use]
fn splitter_style() -> Style {
    Style::new()
        .width(SPLITTER_WIDTH_PX)
        .flex_shrink(0.0)
        .background(Color::rgba(0.11, 0.13, 0.17, 0.30))
        .hover_background(Color::rgba(0.16, 0.72, 0.66, 0.85))
}

/// Applies horizontal pointer drag delta onto `width`, clamping within `[MIN_SIDE_PANE_WIDTH, MAX_SIDE_PANE_WIDTH]`.
#[must_use]
pub(crate) fn apply_pane_resize_delta(width: f32, delta_x: f32, grow_on_left_drag: bool) -> f32 {
    if !width.is_finite() || !delta_x.is_finite() {
        return if width.is_finite() {
            width.clamp(MIN_SIDE_PANE_WIDTH, MAX_SIDE_PANE_WIDTH)
        } else {
            MIN_SIDE_PANE_WIDTH
        };
    }
    if grow_on_left_drag {
        (width - delta_x).clamp(MIN_SIDE_PANE_WIDTH, MAX_SIDE_PANE_WIDTH)
    } else {
        (width + delta_x).clamp(MIN_SIDE_PANE_WIDTH, MAX_SIDE_PANE_WIDTH)
    }
}

fn handle_splitter_interaction(
    interaction: (bool, bool, Option<Point>),
    width: &mut f32,
    grow_on_left_drag: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    interaction.2.into_iter().for_each(|delta| {
        if delta.x.abs() > f32::EPSILON && delta.x.is_finite() {
            *width = apply_pane_resize_delta(*width, delta.x, grow_on_left_drag);
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
}

fn apply_splitter_from_id(
    id: WidgetId,
    scope: &UiScope<'_>,
    width: &mut f32,
    grow_on_left_drag: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    handle_splitter_interaction(
        scope.check_interaction(id),
        width,
        grow_on_left_drag,
        notifier,
    );
}

/// Emits a 6px `ColResize` drag bar resizing one adjacent side pane declaratively.
pub(crate) fn emit_vertical_pane_splitter(
    scope: &mut UiScope<'_>,
    tag: u64,
    width: &mut f32,
    grow_on_left_drag: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    apply_splitter_from_id(
        scope.canvas_named(
            "UiDesignerPaneSplitter",
            splitter_style(),
            WidgetRole::Default,
            tag,
            Some(WidgetCursor::ColResize),
        ),
        scope,
        width,
        grow_on_left_drag,
        notifier,
    );
}
