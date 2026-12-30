// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative [`CurveEditor`] builder, `Widget` implementation, and immediate-canvas rendering.
//!
//! Renders an interactive normalized curve graph over `t ∈ [0.0, 1.0]` with draggable keyframes,
//! double-click key insertion, right-click key deletion, optional Hermite tangent previews, and
//! built-in preset buttons. Zero persistent child nodes are allocated for curve geometry or grid lines.

use std::ops::Deref;

use irisui_core::{
    AlignItems, CanvasOrigin, Color, FlexWrap, Insets, Point, Rect, Size, Style, WidgetCursor,
    WidgetResponse,
};

use super::super::button::Button;
use super::super::curve_gradient_common::{
    resolve_canvas_rect, resolve_default_widget_tag, sanitize_extent, sanitize_finite,
    sanitize_range,
};
use super::interaction::{
    CurveInteractionParams, key_to_canvas, plot_rect, process_curve_interaction,
};
use super::model::{
    CurveEditorKey, CurveEditorState, CurvePreset, sample_curve, sanitize_and_sort_keys,
};
use crate::canvas::ImmediateCanvas;
use crate::declarative::scope::{ImmediateCanvasSpec, UiScope};
use crate::declarative::types::combine_seeds;
use crate::declarative::widget::Widget;

const DEFAULT_WIDTH: f32 = 220.0;
const DEFAULT_HEIGHT: f32 = 110.0;
const DEFAULT_SAMPLE_COUNT: usize = 48;
const KEY_HANDLE_SIZE: f32 = 8.0;
const SELECTED_HANDLE_SIZE: f32 = 10.0;

/// Response payload emitted by [`CurveEditor`] on each declarative frame pass.
///
/// Implements [`Deref<Target = WidgetResponse>`] for direct access to generic widget flags.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveEditorResponse {
    /// Generic interaction response bound to the curve canvas node.
    pub response: WidgetResponse,
    /// `true` when keyframe values, positions, or count changed during this frame.
    pub changed: bool,
    /// `true` when an edit gesture completed (drag release, key insert/delete, or preset applied).
    pub committed: bool,
    /// Active selected keyframe index after sorting, if any.
    pub selected_key: Option<usize>,
    /// Preset applied by clicking a preset button this frame, if any.
    pub applied_preset: Option<CurvePreset>,
}

impl Deref for CurveEditorResponse {
    type Target = WidgetResponse;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.response
    }
}

impl CurveEditorResponse {
    /// Returns `true` if any keyframe changed during this frame.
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

/// Visual and behavioral configuration for [`CurveEditor`] rendering.
#[derive(Debug, Clone, Copy)]
struct CurvePalette {
    background: Color,
    border: Color,
    grid: Color,
    stroke: Color,
    handle: Color,
    handle_selected: Color,
    handle_border: Color,
    tangent: Color,
    label: Color,
}

impl Default for CurvePalette {
    fn default() -> Self {
        Self {
            background: Color::rgba(0.08, 0.09, 0.12, 0.96),
            border: Color::rgba(0.24, 0.28, 0.36, 0.95),
            grid: Color::rgba(0.22, 0.26, 0.34, 0.45),
            stroke: Color::rgba(0.28, 0.78, 0.98, 1.0),
            handle: Color::rgba(0.92, 0.95, 1.0, 1.0),
            handle_selected: Color::rgba(1.0, 0.78, 0.22, 1.0),
            handle_border: Color::rgba(0.06, 0.08, 0.11, 1.0),
            tangent: Color::rgba(0.95, 0.65, 0.22, 0.75),
            label: Color::rgba(0.62, 0.68, 0.78, 0.80),
        }
    }
}

/// Reusable declarative curve editor widget with draggable keyframes and preset buttons.
///
/// Designed for `LineRenderer` width curves, particle size/alpha over lifetime, trail falloff,
/// and animation envelope editing without engine-specific dependencies.
pub struct CurveEditor<'a> {
    keys: &'a mut Vec<CurveEditorKey>,
    state: &'a mut CurveEditorState,
    width: f32,
    height: f32,
    fill_width: bool,
    min_val: f32,
    max_val: f32,
    samples: usize,
    min_keys: usize,
    hit_radius: f32,
    show_presets: bool,
    presets: &'a [CurvePreset],
    palette: CurvePalette,
    tag: Option<u64>,
    name: &'static str,
}

impl<'a> CurveEditor<'a> {
    /// Creates a new curve editor bound to `keys` and persistent interaction `state`.
    #[must_use]
    pub fn new(keys: &'a mut Vec<CurveEditorKey>, state: &'a mut CurveEditorState) -> Self {
        Self {
            keys,
            state,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            fill_width: false,
            min_val: 0.0,
            max_val: 1.0,
            samples: DEFAULT_SAMPLE_COUNT,
            min_keys: 1,
            hit_radius: 10.0,
            show_presets: true,
            presets: CurvePreset::ALL,
            palette: CurvePalette::default(),
            tag: None,
            name: "CurveEditor",
        }
    }

    /// Sets the logical canvas dimensions `(width, height)`, clamped against tiny/non-finite inputs.
    #[must_use]
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = sanitize_extent(width, 48.0, DEFAULT_WIDTH);
        self.height = sanitize_extent(height, 36.0, DEFAULT_HEIGHT);
        self.fill_width = false;
        self
    }

    /// Expands the curve editor horizontally to fit its parent container width cleanly.
    #[must_use]
    pub fn fill_width(mut self, height: f32) -> Self {
        self.fill_width = true;
        self.height = sanitize_extent(height, 36.0, DEFAULT_HEIGHT);
        self
    }

    /// Configures the vertical value range `[min_val, max_val]`. Inverted or equal bounds are normalized.
    #[must_use]
    pub fn value_range(mut self, min_val: f32, max_val: f32) -> Self {
        let (lo, hi) = sanitize_range(min_val, max_val);
        self.min_val = lo;
        self.max_val = hi;
        self
    }

    /// Controls the curve polyline sampling resolution (`8..=192`).
    #[must_use]
    pub fn samples(mut self, count: usize) -> Self {
        self.samples = count.clamp(8, 192);
        self
    }

    /// Enforces a minimum number of keyframes kept when right-clicking to delete.
    #[must_use]
    pub fn min_keys(mut self, min_keys: usize) -> Self {
        self.min_keys = min_keys;
        self
    }

    /// Sets the pointer hit-test radius around keyframe handles in logical pixels.
    #[must_use]
    pub fn hit_radius(mut self, radius: f32) -> Self {
        self.hit_radius = sanitize_finite(radius, 10.0).max(4.0);
        self
    }

    /// Toggles visibility of the built-in preset button strip beneath the canvas.
    #[must_use]
    pub fn show_presets(mut self, show: bool) -> Self {
        self.show_presets = show;
        self
    }

    /// Overrides the list of preset buttons displayed when [`Self::show_presets`] is enabled.
    #[must_use]
    pub fn presets(mut self, presets: &'a [CurvePreset]) -> Self {
        self.presets = presets;
        self
    }

    /// Overrides the rendered curve polyline stroke color.
    #[must_use]
    pub fn stroke_color(mut self, color: Color) -> Self {
        self.palette.stroke = color;
        self
    }

    /// Overrides the canvas background color.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.palette.background = color;
        self
    }

    /// Assigns an explicit 64-bit semantic tag for deterministic hit-testing and child seeds.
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

/// Grouped parameters passed to [`draw_curve_canvas`] to keep argument count compact.
struct CurveDrawParams<'a> {
    local_outer: Rect,
    keys: &'a [CurveEditorKey],
    state: CurveEditorState,
    min_val: f32,
    max_val: f32,
    samples: usize,
    palette: CurvePalette,
}

/// Draws one Hermite tangent whisker from `key` preserving exact visual slope at plot bounds.
fn draw_tangent_whisker(
    canvas: &mut ImmediateCanvas<'_>,
    key: CurveEditorKey,
    dir_dt: f32,
    slope: f32,
    plot: Rect,
    params: &CurveDrawParams<'_>,
) {
    if slope.abs() <= 1e-4 {
        return;
    }
    let target_t = (key.t + dir_dt).clamp(0.0, 1.0);
    let mut dt = target_t - key.t;
    if dt.abs() <= 1e-5 {
        return;
    }
    let mut dv = slope * dt;
    let target_val = key.value + dv;
    if target_val > params.max_val && dv.abs() > 1e-6 {
        let scale = ((params.max_val - key.value) / dv).clamp(0.0, 1.0);
        dt *= scale;
        dv *= scale;
    } else if target_val < params.min_val && dv.abs() > 1e-6 {
        let scale = ((params.min_val - key.value) / dv).clamp(0.0, 1.0);
        dt *= scale;
        dv *= scale;
    }
    let start = key_to_canvas(key.t, key.value, plot, params.min_val, params.max_val);
    let end = key_to_canvas(
        key.t + dt,
        key.value + dv,
        plot,
        params.min_val,
        params.max_val,
    );
    canvas.draw_line(start, end, params.palette.tangent, 1.25);
}

/// Returns `true` when `keys` currently match `preset` within floating-point tolerance (0 heap allocs).
fn preset_matches(
    keys: &[CurveEditorKey],
    preset: CurvePreset,
    min_val: f32,
    max_val: f32,
) -> bool {
    let (expected, len) = preset.keys_stack(min_val, max_val);
    if keys.len() != len {
        return false;
    }
    keys.iter().zip(expected[..len].iter()).all(|(a, b)| {
        (a.t - b.t).abs() <= 1e-3
            && (a.value - b.value).abs() <= 1e-3
            && (a.in_tangent - b.in_tangent).abs() <= 1e-2
            && (a.out_tangent - b.out_tangent).abs() <= 1e-2
    })
}

/// Grouped layout and domain configuration for [`render_preset_strip`].
struct PresetStripParams<'a> {
    base_tag: u64,
    width: f32,
    presets: &'a [CurvePreset],
    min_val: f32,
    max_val: f32,
}

/// Renders the optional wrapping preset button row and returns the clicked preset, if any.
fn render_preset_strip(
    col_scope: &mut UiScope<'_>,
    params: &PresetStripParams<'_>,
    keys: &mut Vec<CurveEditorKey>,
    state: &mut CurveEditorState,
) -> Option<CurvePreset> {
    if params.presets.is_empty() {
        return None;
    }
    let mut applied = None;
    let preset_row_style = Style::new()
        .flex_row()
        .flex_wrap(FlexWrap::Wrap)
        .align_items(AlignItems::Center)
        .gap(3.0)
        .width(params.width);
    col_scope.container(preset_row_style, |row| {
        for (idx, &preset) in params.presets.iter().enumerate() {
            let p_tag = combine_seeds(params.base_tag, 100 + idx as u64);
            let is_active = preset_matches(keys, preset, params.min_val, params.max_val);
            let resp = row.add(
                Button::new(preset.label())
                    .tag(p_tag)
                    .active(is_active)
                    .small()
                    .height(18.0)
                    .padding(Insets::symmetric(5.0, 1.0)),
            );
            if resp.clicked() {
                preset.apply(params.min_val, params.max_val, keys);
                state.reset_interaction();
                applied = Some(preset);
            }
        }
    });
    applied
}

/// Renders the curve grid, polyline, optional Hermite tangent whiskers, and keyframe handles.
fn draw_curve_canvas(canvas: &mut ImmediateCanvas<'_>, params: &CurveDrawParams<'_>) {
    let CurveDrawParams {
        local_outer,
        keys,
        state,
        min_val,
        max_val,
        samples,
        palette,
    } = *params;
    let plot = plot_rect(local_outer);
    canvas.fill_styled_rect(local_outer, palette.background, palette.border, 1.0, 4.0);

    // Subtle 4×4 normalized grid lines.
    for step in 1..4 {
        let f = step as f32 * 0.25;
        let gx = plot.x + plot.width * f;
        let gy = plot.y + plot.height * f;
        canvas.draw_line(
            Point::new(gx, plot.y),
            Point::new(gx, plot.y + plot.height),
            palette.grid,
            1.0,
        );
        canvas.draw_line(
            Point::new(plot.x, gy),
            Point::new(plot.x + plot.width, gy),
            palette.grid,
            1.0,
        );
    }

    // Min/max range labels inside top-left and bottom-left corners (hidden on tiny plots).
    if plot.height >= 28.0 {
        canvas.draw_text(
            Point::new(plot.x + 2.0, plot.y + 1.0),
            format!("{max_val:.2}"),
            9.5,
            palette.label,
        );
        canvas.draw_text(
            Point::new(plot.x + 2.0, (plot.y + plot.height - 11.0).max(plot.y)),
            format!("{min_val:.2}"),
            9.5,
            palette.label,
        );
    }

    // Sampled curve polyline.
    let step_count = samples.max(2);
    let mut prev: Option<Point> = None;
    for i in 0..step_count {
        let t = i as f32 / (step_count - 1) as f32;
        let v = sample_curve(keys, t, min_val, max_val);
        let pt = key_to_canvas(t, v, plot, min_val, max_val);
        if let Some(p0) = prev {
            canvas.draw_line(p0, pt, palette.stroke, 2.0);
        }
        prev = Some(pt);
    }

    // Tangent preview whiskers for the currently selected key when non-zero slopes exist.
    if let Some(sel) = state.selected_key.filter(|&i| i < keys.len()) {
        let key = keys[sel];
        draw_tangent_whisker(canvas, key, -0.10, key.in_tangent, plot, params);
        draw_tangent_whisker(canvas, key, 0.10, key.out_tangent, plot, params);
    }

    // Keyframe handles drawn last so they stay legible over grid and curve strokes.
    for (idx, key) in keys.iter().enumerate() {
        let is_selected = state.selected_key == Some(idx) || state.dragging_key == Some(idx);
        let size = if is_selected {
            SELECTED_HANDLE_SIZE
        } else {
            KEY_HANDLE_SIZE
        };
        let center = key_to_canvas(key.t, key.value, plot, min_val, max_val);
        let half = size * 0.5;
        canvas.fill_styled_rect(
            Rect::new(center.x - half, center.y - half, size, size),
            if is_selected {
                palette.handle_selected
            } else {
                palette.handle
            },
            palette.handle_border,
            1.25,
            size * 0.5,
        );
    }
}

impl<'a> Widget for CurveEditor<'a> {
    type Response = CurveEditorResponse;

    fn ui(self, scope: &mut UiScope<'_>) -> CurveEditorResponse {
        let base_tag = resolve_default_widget_tag(scope, self.name, self.tag);
        let canvas_tag = combine_seeds(base_tag, 1);
        let (min_val, max_val) = sanitize_range(self.min_val, self.max_val);
        let width = if self.fill_width {
            let avail = scope.available_rect().width;
            if avail.is_finite() && avail >= 48.0 {
                avail
            } else {
                scope
                    .tree
                    .tag_rect(canvas_tag)
                    .map_or(self.width, |r| r.width.max(48.0))
            }
        } else {
            self.width
        };
        let height = self.height;
        let samples = self.samples;
        let palette = self.palette;

        sanitize_and_sort_keys(self.keys, min_val, max_val);
        self.state.clamp_to_len(self.keys.len());

        let root_style = Style::new()
            .flex_col()
            .align_items(AlignItems::Stretch)
            .gap(4.0)
            .width(width);
        let root_id = scope.tree.create_node();
        let _ = scope.tree.add_child(scope.parent, root_id);
        if let Some(node) = scope.tree.get_mut(root_id) {
            node.set_name(self.name);
            node.tag = base_tag;
            node.set_style(root_style);
        }

        let mut col_scope = scope.child_scope(root_id);
        let canvas_style = Style::new().width(width).height(height).clip_children(true);
        let canvas_spec = ImmediateCanvasSpec::new("CurveEditorCanvas", canvas_tag, canvas_style)
            .origin(CanvasOrigin::NodeTopLeft)
            .cursor(WidgetCursor::Crosshair);
        let canvas_resp = col_scope.immediate_canvas_with(canvas_spec, |_| {});

        let outer_screen_rect = resolve_canvas_rect(
            &col_scope,
            canvas_resp.id,
            canvas_tag,
            Size::new(width, height),
        );
        let params = CurveInteractionParams {
            canvas_id: canvas_resp.id,
            canvas_tag,
            outer_rect: outer_screen_rect,
            min_val,
            max_val,
            min_keys: self.min_keys,
            hit_radius: self.hit_radius,
        };
        let outcome =
            process_curve_interaction(&col_scope, &canvas_resp, &params, self.keys, self.state);
        let mut changed = outcome.changed;
        let mut committed = outcome.committed;
        let applied_preset = if self.show_presets {
            render_preset_strip(
                &mut col_scope,
                &PresetStripParams {
                    base_tag,
                    width,
                    presets: self.presets,
                    min_val,
                    max_val,
                },
                self.keys,
                self.state,
            )
        } else {
            None
        };
        if applied_preset.is_some() {
            changed = true;
            committed = true;
        }

        if committed {
            col_scope.tree.mark_scope_committed();
        } else if changed && self.state.dragging_key.is_some() {
            col_scope.tree.mark_scope_live_drag();
        }

        let local_outer = Rect::new(0.0, 0.0, width, height);
        let state_snapshot = *self.state;
        col_scope.tree.clear_canvas_primitives_for(canvas_resp.id);
        let mut canvas = ImmediateCanvas::new(col_scope.tree, canvas_resp.id, local_outer);
        draw_curve_canvas(
            &mut canvas,
            &CurveDrawParams {
                local_outer,
                keys: self.keys.as_slice(),
                state: state_snapshot,
                min_val,
                max_val,
                samples,
                palette,
            },
        );

        CurveEditorResponse {
            response: canvas_resp,
            changed,
            committed,
            selected_key: self.state.selected_key,
            applied_preset,
        }
    }
}
