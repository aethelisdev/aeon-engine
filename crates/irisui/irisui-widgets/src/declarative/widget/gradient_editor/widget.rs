// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative [`GradientEditor`] builder, `Widget` implementation, and immediate-canvas rendering.
//!
//! Renders a live color ramp with checkerboard alpha backdrop, optional alpha preview strip,
//! clickable stop insertion, draggable stop markers, and right-click stop deletion. Uses zero
//! persistent child nodes for gradient bands or stop markers.

use std::ops::Deref;

use irisui_core::{CanvasOrigin, Color, Rect, Size, Style, WidgetCursor, WidgetResponse};

use super::super::curve_gradient_common::{
    linear_rgba_to_display_color, resolve_canvas_rect, resolve_default_widget_tag, sanitize_extent,
    sanitize_finite,
};
use super::interaction::{
    GradientInteractionParams, process_gradient_interaction, ramp_rect, stop_t_to_x,
};
use super::model::{
    GradientEditorState, GradientEditorStop, sample_gradient, sanitize_and_sort_stops,
};
use crate::canvas::ImmediateCanvas;
use crate::declarative::scope::{ImmediateCanvasSpec, UiScope};
use crate::declarative::widget::Widget;

const DEFAULT_WIDTH: f32 = 220.0;
const DEFAULT_BAR_HEIGHT: f32 = 22.0;
const ALPHA_STRIP_HEIGHT: f32 = 5.0;
const HANDLE_AREA_HEIGHT: f32 = 12.0;
const DEFAULT_SEGMENTS: usize = 48;

/// Response payload emitted by [`GradientEditor`] on each declarative frame pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientEditorResponse {
    /// Generic interaction response bound to the gradient editor canvas node.
    pub response: WidgetResponse,
    /// `true` when stops were inserted, deleted, or dragged during this frame.
    pub changed: bool,
    /// `true` when an undoable edit boundary occurred (drag release, insert, or delete).
    pub committed: bool,
    /// Currently selected stop index after sorting, if any.
    pub selected_stop: Option<usize>,
    /// Linear RGBA color of the currently selected stop (preserving HDR values), if any.
    pub selected_color: Option<[f32; 4]>,
}

impl Deref for GradientEditorResponse {
    type Target = WidgetResponse;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.response
    }
}

impl GradientEditorResponse {
    /// Returns `true` if the stop list changed during this frame.
    #[inline]
    #[must_use]
    pub const fn changed(&self) -> bool {
        self.changed
    }

    /// Returns `true` if an undoable commit boundary occurred this frame.
    #[inline]
    #[must_use]
    pub const fn committed(&self) -> bool {
        self.committed
    }
}

/// Reusable declarative color gradient strip editor widget.
///
/// Designed for `LineRenderer` color gradients, particle color-over-lifetime ramps, and trail
/// tints without engine-specific dependencies.
pub struct GradientEditor<'a> {
    stops: &'a mut Vec<GradientEditorStop>,
    state: &'a mut GradientEditorState,
    width: f32,
    bar_height: f32,
    fill_width: bool,
    segments: usize,
    min_stops: usize,
    hit_radius: f32,
    show_alpha_bar: bool,
    tag: Option<u64>,
    name: &'static str,
}

impl<'a> GradientEditor<'a> {
    /// Creates a new gradient editor bound to `stops` and persistent interaction `state`.
    #[must_use]
    pub fn new(stops: &'a mut Vec<GradientEditorStop>, state: &'a mut GradientEditorState) -> Self {
        Self {
            stops,
            state,
            width: DEFAULT_WIDTH,
            bar_height: DEFAULT_BAR_HEIGHT,
            fill_width: false,
            segments: DEFAULT_SEGMENTS,
            min_stops: 1,
            hit_radius: 9.0,
            show_alpha_bar: true,
            tag: None,
            name: "GradientEditor",
        }
    }

    /// Sets the logical width and color-ramp height (stop tabs render cleanly below the ramp).
    #[must_use]
    pub fn size(mut self, width: f32, bar_height: f32) -> Self {
        self.width = sanitize_extent(width, 48.0, DEFAULT_WIDTH);
        self.bar_height = sanitize_extent(bar_height, 14.0, DEFAULT_BAR_HEIGHT);
        self.fill_width = false;
        self
    }

    /// Expands the gradient strip horizontally to fit its parent container width cleanly.
    #[must_use]
    pub fn fill_width(mut self, bar_height: f32) -> Self {
        self.fill_width = true;
        self.bar_height = sanitize_extent(bar_height, 14.0, DEFAULT_BAR_HEIGHT);
        self
    }

    /// Sets the horizontal sampling resolution (`8..=128`) used to paint the live gradient strip.
    #[must_use]
    pub fn segments(mut self, count: usize) -> Self {
        self.segments = count.clamp(8, 128);
        self
    }

    /// Enforces a minimum number of stops kept when right-clicking to delete.
    #[must_use]
    pub fn min_stops(mut self, min_stops: usize) -> Self {
        self.min_stops = min_stops;
        self
    }

    /// Sets the horizontal pointer hit-test radius around stop handles in logical pixels.
    #[must_use]
    pub fn hit_radius(mut self, radius: f32) -> Self {
        self.hit_radius = sanitize_finite(radius, 9.0).max(4.0);
        self
    }

    /// Toggles the grayscale alpha preview strip rendered beneath the RGB color ramp.
    #[must_use]
    pub fn show_alpha_bar(mut self, show: bool) -> Self {
        self.show_alpha_bar = show;
        self
    }

    /// Assigns an explicit 64-bit semantic tag for deterministic hit-testing.
    #[must_use]
    pub fn tag(mut self, tag: u64) -> Self {
        self.tag = Some(tag);
        self
    }

    /// Assigns a diagnostic node name for debugging and accessibility trees.
    #[must_use]
    pub fn name(mut self, name: &'static str) -> Self {
        self.name = name;
        self
    }
}

/// Paints the checkerboard backdrop, live RGBA strip, optional alpha bar, border, and stop handles.
fn draw_gradient_canvas(
    canvas: &mut ImmediateCanvas<'_>,
    local_outer: Rect,
    bar_height: f32,
    stops: &[GradientEditorStop],
    state: GradientEditorState,
    segments: usize,
    show_alpha_bar: bool,
) {
    let ramp = ramp_rect(local_outer);
    let color_rect = Rect::new(ramp.x, ramp.y, ramp.width, bar_height);
    let border_color = Color::rgba(0.25, 0.29, 0.38, 0.95);
    let checker_a = Color::rgba(0.28, 0.28, 0.31, 1.0);
    let checker_b = Color::rgba(0.18, 0.18, 0.21, 1.0);

    // Checkerboard backing rendered only when at least one stop carries translucency.
    if stops.iter().any(|s| s.color[3] < 0.999) {
        let cell = 6.0_f32;
        let cols = (color_rect.width / cell).ceil().max(1.0) as usize;
        let rows = (color_rect.height / cell).ceil().max(1.0) as usize;
        for r in 0..rows {
            let cy = color_rect.y + r as f32 * cell;
            let ch = (color_rect.y + color_rect.height - cy).min(cell);
            for c in 0..cols {
                let cx = color_rect.x + c as f32 * cell;
                let cw = (color_rect.x + color_rect.width - cx).min(cell);
                let bg = if (r + c) % 2 == 0 {
                    checker_a
                } else {
                    checker_b
                };
                canvas.fill_rect(Rect::new(cx, cy, cw, ch), bg, 0.0);
            }
        }
    }

    // Exact non-overlapping gradient ramp strips + optional grayscale alpha bar.
    let seg_count = segments.max(2);
    let alpha_y = color_rect.y + bar_height;
    let right_edge = color_rect.x + color_rect.width;
    for i in 0..seg_count {
        let t = (i as f32 + 0.5) / seg_count as f32;
        let sampled = sample_gradient(stops, t);
        let x0 = color_rect.x + (i as f32 / seg_count as f32) * color_rect.width;
        let x1 = if i + 1 == seg_count {
            right_edge
        } else {
            color_rect.x + ((i + 1) as f32 / seg_count as f32) * color_rect.width
        };
        let sw = (x1 - x0).max(0.0);
        canvas.fill_rect(
            Rect::new(x0, color_rect.y, sw, bar_height),
            linear_rgba_to_display_color(sampled),
            0.0,
        );
        if show_alpha_bar {
            let a = sampled[3].clamp(0.0, 1.0);
            canvas.fill_rect(
                Rect::new(x0, alpha_y, sw, ALPHA_STRIP_HEIGHT),
                Color::rgba(a, a, a, 1.0).to_srgb(),
                0.0,
            );
        }
    }

    let frame_h = if show_alpha_bar {
        bar_height + ALPHA_STRIP_HEIGHT
    } else {
        bar_height
    };
    canvas.stroke_rect(
        Rect::new(color_rect.x, color_rect.y, color_rect.width, frame_h),
        border_color,
        1.0,
        2.0,
    );

    // Draggable stop indicator tabs beneath the ramp frame.
    let tab_y = color_rect.y + frame_h + 2.0;
    let tab_w = 9.0_f32;
    let tab_h = 9.0_f32;
    for (idx, stop) in stops.iter().enumerate() {
        let is_selected = state.selected_stop == Some(idx) || state.dragging_stop == Some(idx);
        let cx = stop_t_to_x(stop.t, ramp);
        let tab_border = if is_selected {
            Color::rgba(1.0, 0.78, 0.22, 1.0)
        } else {
            Color::rgba(0.85, 0.88, 0.94, 0.90)
        };
        let fill = linear_rgba_to_display_color([stop.color[0], stop.color[1], stop.color[2], 1.0]);
        canvas.fill_styled_rect(
            Rect::new(cx - tab_w * 0.5, tab_y, tab_w, tab_h),
            fill,
            tab_border,
            if is_selected { 1.75 } else { 1.0 },
            2.0,
        );
    }
}

impl<'a> Widget for GradientEditor<'a> {
    type Response = GradientEditorResponse;

    fn ui(self, scope: &mut UiScope<'_>) -> GradientEditorResponse {
        let tag = resolve_default_widget_tag(scope, self.name, self.tag);
        let width = if self.fill_width {
            let avail = scope.available_rect().width;
            if avail.is_finite() && avail >= 48.0 {
                avail
            } else {
                scope
                    .tree
                    .tag_rect(tag)
                    .map_or(self.width, |r| r.width.max(48.0))
            }
        } else {
            self.width
        };
        let bar_height = self.bar_height;
        let show_alpha_bar = self.show_alpha_bar;
        let total_height = bar_height
            + if show_alpha_bar {
                ALPHA_STRIP_HEIGHT
            } else {
                0.0
            }
            + HANDLE_AREA_HEIGHT;
        let segments = self.segments;

        sanitize_and_sort_stops(self.stops);
        self.state.clamp_to_len(self.stops.len());

        let style = Style::new().width(width).height(total_height);
        let spec = ImmediateCanvasSpec::new(self.name, tag, style)
            .origin(CanvasOrigin::NodeTopLeft)
            .cursor(WidgetCursor::Crosshair);
        let resp = scope.immediate_canvas_with(spec, |_| {});

        let outer_rect = resolve_canvas_rect(scope, resp.id, tag, Size::new(width, total_height));
        let params = GradientInteractionParams {
            widget_id: resp.id,
            widget_tag: tag,
            outer_rect,
            min_stops: self.min_stops,
            hit_radius: self.hit_radius,
        };
        let outcome = process_gradient_interaction(scope, &resp, &params, self.stops, self.state);

        if outcome.committed {
            scope.tree.mark_scope_committed();
        } else if outcome.changed && self.state.dragging_stop.is_some() {
            scope.tree.mark_scope_live_drag();
        }

        let local_outer = Rect::new(0.0, 0.0, width, total_height);
        let stops_snapshot = self.stops.as_slice();
        let state_snapshot = *self.state;
        scope.tree.clear_canvas_primitives_for(resp.id);
        let mut canvas = ImmediateCanvas::new(scope.tree, resp.id, local_outer);
        draw_gradient_canvas(
            &mut canvas,
            local_outer,
            bar_height,
            stops_snapshot,
            state_snapshot,
            segments,
            show_alpha_bar,
        );

        let selected_color = self
            .state
            .selected_stop
            .and_then(|idx| self.stops.get(idx))
            .map(|stop| stop.color);

        GradientEditorResponse {
            response: resp,
            changed: outcome.changed,
            committed: outcome.committed,
            selected_stop: self.state.selected_stop,
            selected_color,
        }
    }
}
