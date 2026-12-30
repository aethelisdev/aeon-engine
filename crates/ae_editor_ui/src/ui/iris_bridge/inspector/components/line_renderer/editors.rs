// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative `CurveEditor`, `GradientEditor`, and control-point list controls for
//! [`ae_plugin_api::LineRenderer`] with zero imperative `let` statements and flat nesting.

use ae_plugin_api::{ColorStop, LineRenderer, WidthKey};
use irisui::prelude::*;

use crate::ui::iris_bridge::inspector::fields;
use crate::ui::line_renderer_types::LineRendererEditorState;

const TAG_LINE_WIDTH_CURVE: u64 = UiTag::from_str("ae.inspector.line.width_curve").raw();
const TAG_LINE_COLOR_GRADIENT: u64 = UiTag::from_str("ae.inspector.line.color_gradient").raw();

/// Binds [`CurveEditor`] with presets onto `line.width_curve` and bumps revision on change.
pub(crate) fn draw_width_curve_editor(
    scope: &mut UiScope<'_>,
    line: &mut LineRenderer,
    ui_state: &mut LineRendererEditorState,
) {
    scope.edit_snapshot(
        &line
            .width_curve
            .keys
            .iter()
            .map(|k| CurveEditorKey::with_tangents(k.t, k.value, k.in_tangent, k.out_tangent))
            .collect::<Vec<_>>(),
        |s, draft| {
            s.add(
                CurveEditor::new(draft, &mut ui_state.curve_state)
                    .size(226.0, 96.0)
                    .value_range(0.0, 2.0)
                    .tag(TAG_LINE_WIDTH_CURVE),
            );
        },
        |_, updated| {
            line.width_curve.keys = updated
                .into_iter()
                .map(|k| WidthKey {
                    t: k.t,
                    value: k.value,
                    in_tangent: k.in_tangent,
                    out_tangent: k.out_tangent,
                })
                .collect();
            line.width_curve.sanitize();
            line.bump_revision();
        },
    );
}

/// Binds [`GradientEditor`] onto `line.color_gradient` and renders a swatch editor for the
/// currently selected stop when present.
pub(crate) fn draw_color_gradient_editor(
    scope: &mut UiScope<'_>,
    line: &mut LineRenderer,
    ui_state: &mut LineRendererEditorState,
) {
    scope.edit_snapshot(
        &line
            .color_gradient
            .stops
            .iter()
            .map(|s| GradientEditorStop::new(s.t, s.color))
            .collect::<Vec<_>>(),
        |s, draft| {
            s.add(
                GradientEditor::new(draft, &mut ui_state.gradient_state)
                    .size(226.0, 22.0)
                    .tag(TAG_LINE_COLOR_GRADIENT),
            );
        },
        |_, updated| {
            line.color_gradient.stops = updated
                .into_iter()
                .map(|st| ColorStop::new(st.t, st.color))
                .collect();
            line.color_gradient.sanitize();
            line.bump_revision();
        },
    );
    draw_selected_gradient_stop(scope, line, ui_state);
}

fn draw_selected_gradient_stop(
    scope: &mut UiScope<'_>,
    line: &mut LineRenderer,
    ui_state: &LineRendererEditorState,
) {
    scope.when_some(
        ui_state
            .gradient_state
            .selected_stop
            .and_then(|idx| line.color_gradient.stops.get_mut(idx)),
        |s, stop| {
            fields::prop_color_rgba(s, "Stop Color", &mut stop.color);
        },
    );
}

/// Renders compact control-point count readout and `+ Add Point` / `- Pop` editing controls.
pub(crate) fn draw_points_controls(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    scope
        .row_with()
        .gap(6.0)
        .align_items(AlignItems::Center)
        .show(|row| {
            draw_points_count_badge(row, line.points.len());
            row.button("+ Point##line_add_pt").on_click(|| {
                line.points.push(next_point_offset(&line.points));
                line.bump_revision();
            });
            row.button("- Pop##line_pop_pt").on_click(|| {
                if line.points.pop().is_some() {
                    line.bump_revision();
                }
            });
        });
}

fn draw_points_count_badge(scope: &mut UiScope<'_>, count: usize) {
    scope.label_styled_passive(
        "LinePointCount",
        format!("{count} pts").as_str(),
        11.0,
        scope.theme().text_muted,
        TextAlign::Left,
        Style::new().width(64.0).height(18.0),
    );
}

#[inline]
#[must_use]
fn next_point_offset(points: &[[f32; 3]]) -> [f32; 3] {
    points
        .last()
        .map_or([0.0, 0.0, 0.0], |p| [p[0] + 1.0, p[1], p[2]])
}
