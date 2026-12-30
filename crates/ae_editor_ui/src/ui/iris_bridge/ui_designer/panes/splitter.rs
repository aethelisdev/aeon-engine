// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Draggable vertical splitter handles resizing UI Designer side panes declaratively.

use crate::ui::panel_layout::PanelId;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;

pub(crate) const SPLITTER_WIDTH_PX: f32 = 6.0;
pub(crate) const SPLITTER_HEIGHT_PX: f32 = 6.0;
pub(crate) const MIN_SIDE_PANE_WIDTH: f32 = 180.0;
pub(crate) const MAX_SIDE_PANE_WIDTH: f32 = 520.0;
pub(crate) const MIN_DRAWER_HEIGHT: f32 = 140.0;
pub(crate) const MAX_DRAWER_HEIGHT: f32 = 520.0;

#[must_use]
fn splitter_style() -> Style {
    Style::new()
        .width(SPLITTER_WIDTH_PX)
        .flex_shrink(0.0)
        .background(Color::rgba(0.11, 0.13, 0.17, 0.30))
        .hover_background(Color::rgba(0.16, 0.72, 0.66, 0.85))
}

#[must_use]
fn horizontal_splitter_style() -> Style {
    Style::new()
        .height(SPLITTER_HEIGHT_PX)
        .flex_shrink(0.0)
        .background(Color::rgba(0.11, 0.13, 0.17, 0.45))
        .hover_background(Color::rgba(0.16, 0.72, 0.66, 0.85))
}

/// Applies vertical pointer drag delta onto a bottom drawer height (dragging up increases height).
#[must_use]
pub(crate) fn apply_drawer_resize_delta(height: f32, delta_y: f32) -> f32 {
    if !height.is_finite() || !delta_y.is_finite() {
        return if height.is_finite() {
            height.clamp(MIN_DRAWER_HEIGHT, MAX_DRAWER_HEIGHT)
        } else {
            MIN_DRAWER_HEIGHT
        };
    }
    (height - delta_y).clamp(MIN_DRAWER_HEIGHT, MAX_DRAWER_HEIGHT)
}

/// Applies horizontal pointer drag delta onto `width`, clamping within `[min_width, max_width]`.
#[must_use]
pub(crate) fn apply_pane_resize_delta_clamped(
    width: f32,
    delta_x: f32,
    grow_on_left_drag: bool,
    min_width: f32,
    max_width: f32,
) -> f32 {
    if !width.is_finite() || !delta_x.is_finite() {
        return if width.is_finite() {
            width.clamp(min_width, max_width)
        } else {
            min_width
        };
    }
    if grow_on_left_drag {
        (width - delta_x).clamp(min_width, max_width)
    } else {
        (width + delta_x).clamp(min_width, max_width)
    }
}

/// Applies horizontal pointer drag delta onto `width`, clamping within `[MIN_SIDE_PANE_WIDTH, MAX_SIDE_PANE_WIDTH]`.
#[cfg(test)]
#[must_use]
pub(crate) fn apply_pane_resize_delta(width: f32, delta_x: f32, grow_on_left_drag: bool) -> f32 {
    apply_pane_resize_delta_clamped(
        width,
        delta_x,
        grow_on_left_drag,
        MIN_SIDE_PANE_WIDTH,
        MAX_SIDE_PANE_WIDTH,
    )
}

/// Configuration for a shared 6px draggable vertical pane splitter.
pub(crate) struct PaneSplitterSpec {
    /// Debug widget name placed in the UI tree.
    pub(crate) name: &'static str,
    /// Persistent semantic tag tracking pointer capture across rebuilds.
    pub(crate) tag: u64,
    /// Minimum allowed pane width in logical pixels.
    pub(crate) min_width: f32,
    /// Maximum allowed pane width in logical pixels.
    pub(crate) max_width: f32,
    /// When `true`, dragging left increases width (right-hand side panes).
    pub(crate) grow_on_left_drag: bool,
    /// Dock panel invalidated when drag delta changes pane width.
    pub(crate) panel_id: PanelId,
}

fn handle_splitter_interaction(
    interaction: (bool, bool, Option<Point>),
    width: &mut f32,
    spec: &PaneSplitterSpec,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    interaction.2.into_iter().for_each(|delta| {
        if delta.x.abs() > f32::EPSILON && delta.x.is_finite() {
            *width = apply_pane_resize_delta_clamped(
                *width,
                delta.x,
                spec.grow_on_left_drag,
                spec.min_width,
                spec.max_width,
            );
            notifier.tag_redraw(spec.panel_id);
        }
    });
}

fn apply_splitter_from_id(
    id: WidgetId,
    scope: &UiScope<'_>,
    width: &mut f32,
    spec: &PaneSplitterSpec,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    handle_splitter_interaction(scope.check_interaction(id), width, spec, notifier);
}

/// Emits a 6px `ColResize` drag bar resizing one adjacent side pane for any dock panel.
pub(crate) fn emit_vertical_pane_splitter_for_panel(
    scope: &mut UiScope<'_>,
    spec: PaneSplitterSpec,
    width: &mut f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    apply_splitter_from_id(
        scope.canvas_named(
            spec.name,
            splitter_style(),
            WidgetRole::Default,
            spec.tag,
            Some(WidgetCursor::ColResize),
        ),
        scope,
        width,
        &spec,
        notifier,
    );
}

/// Emits a 6px `ColResize` drag bar resizing one adjacent UI Designer side pane declaratively.
pub(crate) fn emit_vertical_pane_splitter(
    scope: &mut UiScope<'_>,
    tag: u64,
    width: &mut f32,
    grow_on_left_drag: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_vertical_pane_splitter_for_panel(
        scope,
        PaneSplitterSpec {
            name: "UiDesignerPaneSplitter",
            tag,
            min_width: MIN_SIDE_PANE_WIDTH,
            max_width: MAX_SIDE_PANE_WIDTH,
            grow_on_left_drag,
            panel_id: PanelId::UiDesigner,
        },
        width,
        notifier,
    );
}

fn handle_horizontal_splitter_interaction(
    interaction: (bool, bool, Option<Point>),
    height: &mut f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    interaction.2.into_iter().for_each(|delta| {
        if delta.y.abs() > f32::EPSILON && delta.y.is_finite() {
            *height = apply_drawer_resize_delta(*height, delta.y);
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
}

fn apply_horizontal_splitter_from_id(
    id: WidgetId,
    scope: &UiScope<'_>,
    height: &mut f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    handle_horizontal_splitter_interaction(scope.check_interaction(id), height, notifier);
}

/// Emits a 6px `RowResize` drag bar resizing a bottom UI Designer drawer declaratively.
pub(crate) fn emit_horizontal_drawer_splitter(
    scope: &mut UiScope<'_>,
    tag: u64,
    height: &mut f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    apply_horizontal_splitter_from_id(
        scope.canvas_named(
            "UiDesignerDrawerSplitter",
            horizontal_splitter_style(),
            WidgetRole::Default,
            tag,
            Some(WidgetCursor::RowResize),
        ),
        scope,
        height,
        notifier,
    );
}
