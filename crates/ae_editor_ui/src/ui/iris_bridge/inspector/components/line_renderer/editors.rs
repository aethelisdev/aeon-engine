// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative `CurveEditor`, `GradientEditor`, HDR/sRGB stop editing, and control-point list
//! controls for [`ae_plugin_api::LineRenderer`] with zero `let` statements and `<= 16` spaces.

use ae_plugin_api::{ColorStop, LineRenderer, WidthKey};
use irisui::core::StackString;
use irisui::prelude::*;

use crate::ui::iris_bridge::inspector::fields;
use crate::ui::line_renderer_types::LineRendererEditorState;

const TAG_LINE_WIDTH_CURVE: u64 = UiTag::from_str("ae.inspector.line.width_curve").raw();
const TAG_LINE_COLOR_GRADIENT: u64 = UiTag::from_str("ae.inspector.line.color_gradient").raw();
const MAX_INLINE_POINT_ROWS: usize = 16;

/// Binds responsive [`CurveEditor`] with presets onto `line.width_curve` and bumps revision on edit.
///
/// Dynamically expands the upper visual bound when any key exceeds `2.0` so tall curves never
/// clip inside the canvas.
pub(crate) fn draw_width_curve_editor(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    line: &mut LineRenderer,
    ui_state: &mut LineRendererEditorState,
) {
    scope.edit_snapshot(
        &collect_curve_keys_from(&line.width_curve.keys),
        |s, draft| {
            draw_curve_widget(
                s,
                TAG_LINE_WIDTH_CURVE ^ entity.to_bits().get(),
                width_curve_upper_bound(draft),
                true,
                draft,
                &mut ui_state.curve_state,
            );
        },
        |_, updated| {
            apply_curve_keys_to(&mut line.width_curve.keys, updated);
            line.width_curve.sanitize();
            line.bump_revision();
        },
    );
}

#[inline]
#[must_use]
fn width_curve_upper_bound(keys: &[CurveEditorKey]) -> (f32, f32) {
    (
        0.0,
        keys.iter()
            .map(|k| k.value)
            .filter(|v| v.is_finite())
            .fold(2.0_f32, f32::max)
            .max(2.0),
    )
}

/// Renders a reusable [`CurveEditor`] bound onto a keyframe slice with custom `tag`, `range`,
/// and preset strip visibility.
pub(crate) fn draw_curve_widget(
    scope: &mut UiScope<'_>,
    tag: u64,
    range: (f32, f32),
    show_presets: bool,
    draft: &mut Vec<CurveEditorKey>,
    state: &mut CurveEditorState,
) {
    scope.add(
        CurveEditor::new(draft, state)
            .fill_width(96.0)
            .value_range(range.0, range.1)
            .show_presets(show_presets)
            .tag(tag),
    );
}

/// Converts [`WidthKey`] entries into widget [`CurveEditorKey`] values.
#[inline]
pub(crate) fn collect_curve_keys_from(keys: &[WidthKey]) -> Vec<CurveEditorKey> {
    keys.iter()
        .map(|k| CurveEditorKey::with_tangents(k.t, k.value, k.in_tangent, k.out_tangent))
        .collect()
}

/// Writes edited [`CurveEditorKey`] values back into a [`WidthKey`] vector.
pub(crate) fn apply_curve_keys_to(target: &mut Vec<WidthKey>, updated: Vec<CurveEditorKey>) {
    *target = updated
        .into_iter()
        .map(|k| WidthKey {
            t: k.t,
            value: k.value,
            in_tangent: k.in_tangent,
            out_tangent: k.out_tangent,
        })
        .collect();
}

/// Binds responsive [`GradientEditor`] onto `line.color_gradient` and renders sRGB-aligned color,
/// HDR intensity, and alpha controls for the currently selected stop.
pub(crate) fn draw_color_gradient_editor(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    line: &mut LineRenderer,
    ui_state: &mut LineRendererEditorState,
) {
    scope.edit_snapshot(
        &collect_gradient_stops(line),
        |s, draft| draw_gradient_widget(s, entity, draft, ui_state),
        |_, updated| apply_gradient_stops(line, updated),
    );
    draw_selected_gradient_stop(scope, line, ui_state);
}

fn draw_gradient_widget(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    draft: &mut Vec<GradientEditorStop>,
    ui_state: &mut LineRendererEditorState,
) {
    scope.add(
        GradientEditor::new(draft, &mut ui_state.gradient_state)
            .fill_width(22.0)
            .tag(TAG_LINE_COLOR_GRADIENT ^ entity.to_bits().get()),
    );
}

#[inline]
fn collect_gradient_stops(line: &LineRenderer) -> Vec<GradientEditorStop> {
    line.color_gradient
        .stops
        .iter()
        .map(|s| GradientEditorStop::new(s.t, s.color))
        .collect()
}

fn apply_gradient_stops(line: &mut LineRenderer, updated: Vec<GradientEditorStop>) {
    line.color_gradient.stops = updated
        .into_iter()
        .map(|st| ColorStop::new(st.t, st.color))
        .collect();
    line.color_gradient.sanitize();
    line.bump_revision();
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
        draw_stop_color_hdr_alpha,
    );
}

fn draw_stop_color_hdr_alpha(scope: &mut UiScope<'_>, stop: &mut ColorStop) {
    draw_hdr_rgba_fields(scope, "Stop", &mut stop.color);
}

/// Renders sRGB-aligned base color picker (preserving popup alpha edits), HDR intensity gain,
/// and direct alpha slider for a linear HDR RGBA color value.
pub(crate) fn draw_hdr_rgba_fields(scope: &mut UiScope<'_>, prefix: &str, rgba: &mut [f32; 4]) {
    edit_rgba_srgb_base(scope, prefix, rgba, linear_peak(*rgba));
    scope.edit_snapshot(
        &linear_peak(*rgba),
        |s, draft| {
            fields::prop_f32(
                s,
                format_hdr_label(prefix, "HDR").as_str(),
                draft,
                0.0..=20.0,
                0.05,
            );
        },
        |old_peak, new_peak| scale_rgba_peak(rgba, *old_peak, new_peak),
    );
    fields::prop_f32(
        scope,
        format_hdr_label(prefix, "Alpha").as_str(),
        &mut rgba[3],
        0.0..=1.0,
        0.01,
    );
}

fn format_hdr_label(prefix: &str, suffix: &str) -> StackString<24> {
    StackString::from_args(format_args!("{prefix} {suffix}"))
}

fn edit_rgba_srgb_base(scope: &mut UiScope<'_>, prefix: &str, rgba: &mut [f32; 4], peak: f32) {
    scope.edit_snapshot(
        &linear_to_srgb_arr(*rgba, peak.max(1.0)),
        |s, draft| fields::prop_color_rgba(s, format_hdr_label(prefix, "Color").as_str(), draft),
        |_, next| apply_srgb_base_to_linear(rgba, next, peak.max(1.0)),
    );
}

#[inline]
#[must_use]
fn linear_peak(c: [f32; 4]) -> f32 {
    c[0].max(c[1]).max(c[2]).max(0.0)
}

#[inline]
#[must_use]
fn linear_to_srgb_arr(c: [f32; 4], scale: f32) -> [f32; 4] {
    [
        Color::rgba(
            (c[0] / scale).clamp(0.0, 1.0),
            (c[1] / scale).clamp(0.0, 1.0),
            (c[2] / scale).clamp(0.0, 1.0),
            c[3].clamp(0.0, 1.0),
        )
        .to_srgb()
        .r,
        Color::rgba(0.0, (c[1] / scale).clamp(0.0, 1.0), 0.0, 1.0)
            .to_srgb()
            .g,
        Color::rgba(0.0, 0.0, (c[2] / scale).clamp(0.0, 1.0), 1.0)
            .to_srgb()
            .b,
        c[3].clamp(0.0, 1.0),
    ]
}

fn apply_srgb_base_to_linear(rgba: &mut [f32; 4], srgb: [f32; 4], scale: f32) {
    rgba[0] = Color::rgba(srgb[0], srgb[1], srgb[2], srgb[3])
        .to_linear()
        .r
        * scale;
    rgba[1] = Color::rgba(srgb[0], srgb[1], srgb[2], srgb[3])
        .to_linear()
        .g
        * scale;
    rgba[2] = Color::rgba(srgb[0], srgb[1], srgb[2], srgb[3])
        .to_linear()
        .b
        * scale;
    rgba[3] = srgb[3].clamp(0.0, 1.0);
}

fn scale_rgba_peak(rgba: &mut [f32; 4], old_peak: f32, new_peak: f32) {
    if old_peak > 1e-5 {
        rgba[0] = (rgba[0] / old_peak * new_peak).max(0.0);
        rgba[1] = (rgba[1] / old_peak * new_peak).max(0.0);
        rgba[2] = (rgba[2] / old_peak * new_peak).max(0.0);
    } else {
        rgba[0] = new_peak.max(0.0);
        rgba[1] = new_peak.max(0.0);
        rgba[2] = new_peak.max(0.0);
    }
}

#[inline]
#[must_use]
fn clamped_page_slice(total: usize, page_size: usize, page: &mut usize) -> (usize, usize, usize) {
    *page = (*page).min(total.saturating_sub(1) / page_size.max(1));
    (
        *page * page_size,
        ((*page + 1) * page_size).min(total),
        total.div_ceil(page_size.max(1)).max(1),
    )
}

#[inline]
fn fmt_page_label(start: usize, end: usize, total: usize) -> StackString<32> {
    StackString::from_args(format_args!("{}-{} / {total}", start + 1, end))
}

#[inline]
fn fmt_paged_btn(prefix: &str, id_suffix: &str) -> StackString<32> {
    StackString::from_args(format_args!("{prefix}##{id_suffix}"))
}

/// Renders compact `<`, `start-end / total`, `>` pagination controls when `total > page_size`,
/// clamps `*page` cleanly to valid bounds, and invokes `render_range(scope, start, end)` with
/// zero imperative `let` bindings.
pub(crate) fn draw_paginated(
    scope: &mut UiScope<'_>,
    id_prefix: &str,
    total: usize,
    page_size: usize,
    page: &mut usize,
    render_range: impl FnOnce(&mut UiScope<'_>, usize, usize),
) {
    scope.when(total > page_size, |s| {
        s.row_with()
            .gap(4.0)
            .align_items(AlignItems::Center)
            .show(|row| {
                draw_paginator_buttons(
                    row,
                    id_prefix,
                    clamped_page_slice(total, page_size, page),
                    total,
                    page,
                );
            });
    });
    render_range(
        scope,
        clamped_page_slice(total, page_size, page).0,
        clamped_page_slice(total, page_size, page).1,
    );
}

fn draw_paginator_buttons(
    row: &mut UiScope<'_>,
    id_prefix: &str,
    (start, end, page_count): (usize, usize, usize),
    total: usize,
    page: &mut usize,
) {
    row.small_button(fmt_paged_btn("< Prev", &fmt_paged_btn(id_prefix, "prev")).as_str())
        .on_click(|| *page = page.saturating_sub(1));
    row.label_styled_passive(
        id_prefix,
        fmt_page_label(start, end, total).as_str(),
        10.5,
        row.theme().text_muted,
        TextAlign::Center,
        Style::new().height(16.0).flex_grow(1.0),
    );
    row.small_button(fmt_paged_btn("Next >", &fmt_paged_btn(id_prefix, "next")).as_str())
        .on_click(|| *page = (*page + 1).min(page_count.saturating_sub(1)));
}

/// Renders compact control-point readout, `+ Point` / `- Pop` / `Clear`, paginated inline XYZ
/// editors (`16` rows per page), bumping `geometry_revision` on every mutation.
pub(crate) fn draw_points_controls(
    scope: &mut UiScope<'_>,
    line: &mut LineRenderer,
    page: &mut usize,
) {
    draw_points_toolbar(scope, line);
    draw_paginated(
        scope,
        "LinePointsPage",
        line.points.len(),
        MAX_INLINE_POINT_ROWS,
        page,
        |s, start, end| {
            line.points
                .iter_mut()
                .enumerate()
                .take(end)
                .skip(start)
                .for_each(|(idx, pt)| draw_point_row(s, idx, pt));
        },
    );
}

fn draw_points_toolbar(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    scope
        .row_with()
        .gap(4.0)
        .align_items(AlignItems::Center)
        .show(|row| draw_points_toolbar_items(row, line));
}

fn draw_points_toolbar_items(row: &mut UiScope<'_>, line: &mut LineRenderer) {
    draw_points_count_badge(row, line.points.len());
    row.button("+ Point##line_add_pt").on_click(|| {
        line.points.push(next_point_offset(&line.points));
        line.bump_revision();
    });
    row.button("- Pop##line_pop_pt").on_click(|| {
        if line.points.pop().is_some() {
            if line.point_attributes.len() > line.points.len() {
                line.point_attributes.pop();
            }
            line.bump_revision();
        }
    });
    row.button("Clear##line_clear_pt").on_click(|| {
        if !line.points.is_empty() || !line.point_attributes.is_empty() {
            line.points.clear();
            line.point_attributes.clear();
            line.bump_revision();
        }
    });
}

fn draw_point_row(scope: &mut UiScope<'_>, idx: usize, point: &mut [f32; 3]) {
    scope.with_id(idx, |s| {
        fields::prop_vec3(s, format_point_label(idx).as_str(), point, 0.05, None);
    });
}

fn draw_points_count_badge(scope: &mut UiScope<'_>, count: usize) {
    scope.label_styled_passive(
        "LinePointCount",
        format_count_label(count).as_str(),
        11.0,
        scope.theme().text_muted,
        TextAlign::Left,
        Style::new().width(56.0).height(18.0),
    );
}

#[inline]
fn format_count_label(count: usize) -> StackString<24> {
    StackString::from_args(format_args!("{count} pts"))
}

#[inline]
fn format_point_label(idx: usize) -> StackString<16> {
    StackString::from_args(format_args!("P{idx}"))
}

#[inline]
#[must_use]
fn next_point_offset(points: &[[f32; 3]]) -> [f32; 3] {
    points
        .last()
        .map_or([0.0, 0.0, 0.0], |p| [p[0] + 1.0, p[1], p[2]])
}
