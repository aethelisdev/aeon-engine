// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animation Timeline Interactive F-Curve Editor (`TimelineViewMode::FCurve`)
//!
//! Renders normalized `[0.0, 1.0]` custom [`FloatCurveAsset`] splines inside an interactive
//! [`PanZoomViewport`] powered by [`ae_animator::CompiledFloatCurve::sample`] (`Auto`, `Linear`,
//! `Constant`, and `Free` tangent interpolation), directional tangent slope handles, and draggable
//! keyframe control boxes using zero production `let` statements.

use super::types::{
    CurveViewportCamera, TIMELINE_TAG_CURVE_CANVAS, TIMELINE_TAG_CURVE_VIEWPORT,
    TimelinePanelState, TimelineSelection, timeline_tag,
};
use crate::ui::iris_bridge::animator::AnimatorUiAction;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animation::AnimationClipAsset;
use ae_animator::{CompiledFloatCurve, CurveId, TangentMode};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const CURVE_VIRTUAL_SIZE: Size = Size::new(1000.0, 480.0);
const PAD_LEFT: f32 = 64.0;
const PAD_RIGHT: f32 = 44.0;
const PAD_TOP: f32 = 40.0;
const PAD_BOTTOM: f32 = 44.0;
const VALUE_MIN: f32 = -1.0;
const VALUE_MAX: f32 = 2.0;

#[inline]
fn curve_to_virtual(time_norm: f32, value: f32) -> [f32; 2] {
    [
        PAD_LEFT + time_norm.clamp(0.0, 1.0) * (CURVE_VIRTUAL_SIZE.width - PAD_LEFT - PAD_RIGHT),
        PAD_TOP
            + (1.0 - ((value.clamp(VALUE_MIN, VALUE_MAX) - VALUE_MIN) / (VALUE_MAX - VALUE_MIN)))
                * (CURVE_VIRTUAL_SIZE.height - PAD_TOP - PAD_BOTTOM),
    ]
}

#[inline]
fn virtual_delta_to_curve(delta_virtual: Point) -> (f32, f32) {
    (
        delta_virtual.x / (CURVE_VIRTUAL_SIZE.width - PAD_LEFT - PAD_RIGHT).max(1.0),
        -delta_virtual.y * (VALUE_MAX - VALUE_MIN)
            / (CURVE_VIRTUAL_SIZE.height - PAD_TOP - PAD_BOTTOM).max(1.0),
    )
}

#[inline]
fn tangent_color(mode: TangentMode) -> Color {
    match mode {
        TangentMode::Auto => Color::rgba(0.24, 0.85, 0.98, 1.0),
        TangentMode::Linear => Color::rgba(0.32, 0.92, 0.56, 1.0),
        TangentMode::Constant => Color::rgba(0.96, 0.68, 0.24, 1.0),
        TangentMode::Free => Color::rgba(0.95, 0.42, 0.78, 1.0),
    }
}

/// Renders the custom `FloatCurve` channel list alongside an interactive [`PanZoomViewport`] spline canvas.
pub fn build_fcurve_editor_view(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    playhead_norm: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_named(
        "TimelineFCurveBody",
        Style::new()
            .flex_row()
            .flex_grow(1.0)
            .min_height(0.0)
            .min_width(0.0)
            .gap(4.0),
        |row| {
            render_curve_channel_sidebar(row, state, action_bus, notifier);
            render_curve_viewport_split(
                row,
                &mut state.curve_cam,
                &mut CurveCanvasDoc {
                    clip_asset: &mut state.clip_asset,
                    selected_curve_idx: state.selected_curve_idx,
                    selection: &mut state.selection,
                    playhead_norm,
                    author_revision: &mut state.author_revision,
                    action_bus,
                    notifier,
                },
            );
        },
    );
}

fn render_curve_channel_sidebar(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "TimelineCurveSidebar",
        Style::new()
            .width(182.0)
            .flex_col()
            .min_height(0.0)
            .padding(8.0)
            .gap(5.0)
            .background(scope.theme().panel_bg)
            .border(1.0, scope.theme().card_border),
        WidgetRole::Default,
        timeline_tag("timeline.curve.sidebar", 1),
        |panel| {
            panel.row(|r| {
                r.subheading("Float Curves");
                r.empty_box(Style::new().flex_grow(1.0));
                r.add(
                    ToolbarButton::new("+ Curve")
                        .tag(timeline_tag("timeline.curve.sidebar_add", 1)),
                )
                .on_click(|| {
                    state.add_float_curve(action_bus);
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            });

            panel.row(|r| {
                r.add(ToolbarButton::new("+ Key").tag(timeline_tag("timeline.curve.add_key", 1)))
                    .on_click(|| {
                        state.add_curve_key(action_bus);
                        notifier.tag_redraw(PanelId::AnimationTimeline);
                    });
                r.add(ToolbarButton::new("- Key").tag(timeline_tag("timeline.curve.del_key", 1)))
                    .on_click(|| {
                        state.remove_selected_curve_key(action_bus);
                        notifier.tag_redraw(PanelId::AnimationTimeline);
                    });
            });
            panel.divider_themed();

            panel.when(state.clip_asset.float_curves.is_empty(), |s| {
                s.empty_notice("EmptyCurves", "No FloatCurve channels.");
            });

            ScrollAreaView::new("TimelineCurveChannelList")
                .scroll_key(timeline_tag("timeline.curve.scroll", 1))
                .show_scrolled(panel, |list| {
                    (0..state.clip_asset.float_curves.len()).for_each(|idx| {
                        list.with_id(idx as u64 + 1, |rs| {
                            render_curve_channel_item(rs, state, idx, notifier);
                        });
                    });
                });
        },
    );
}

fn render_curve_channel_item(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    idx: usize,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope
        .add(
            ToolbarButton::new(state.clip_asset.float_curves[idx].name.as_str())
                .active(state.selected_curve_idx == idx)
                .tag(timeline_tag("timeline.curve.select", idx as u64)),
        )
        .on_click(|| {
            state.selected_curve_idx = idx;
            state.selection = TimelineSelection::CurveKey {
                curve_idx: idx,
                key_idx: 0,
            };
            state.bump_revision();
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
}

struct CurveCanvasDoc<'a> {
    clip_asset: &'a mut AnimationClipAsset,
    selected_curve_idx: usize,
    selection: &'a mut TimelineSelection,
    playhead_norm: f32,
    author_revision: &'a mut u64,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

fn render_curve_viewport_split(
    scope: &mut UiScope<'_>,
    cam: &mut CurveViewportCamera,
    doc: &mut CurveCanvasDoc<'_>,
) {
    scope
        .pan_zoom_viewport(
            PanZoomSpec::new(
                TIMELINE_TAG_CURVE_VIEWPORT,
                TIMELINE_TAG_CURVE_CANVAS,
                CURVE_VIRTUAL_SIZE,
                &mut cam.zoom,
                &mut cam.pan,
            )
            .with_names("TimelineCurveViewport", "TimelineCurveCanvas")
            .themed(&scope.theme())
            .grid(true, 48.0)
            .show_dimensions_badge(false),
            |pz| {
                render_curve_axes_and_splines(pz, doc);
                render_curve_key_handles(pz, doc);
            },
        )
        .on_view_changed(|| doc.notifier.tag_redraw(PanelId::AnimationTimeline));
}

fn render_curve_axes_and_splines(pz: &mut PanZoomScope<'_, '_>, doc: &CurveCanvasDoc<'_>) {
    pz.draw_canvas_virtual(
        "TimelineCurveSplineOverlay",
        timeline_tag("timeline.curve.overlay", 1),
        |canvas, tf| {
            draw_curve_grid_guides(canvas, tf, doc.playhead_norm);

            doc.clip_asset
                .float_curves
                .get(doc.selected_curve_idx)
                .into_iter()
                .for_each(|curve| {
                    draw_compiled_curve_polyline(
                        canvas,
                        tf,
                        &CompiledFloatCurve {
                            curve_id: CurveId::INVALID,
                            keys: curve.keys.clone(),
                        },
                    );
                    draw_key_tangent_handles(canvas, tf, &curve.keys);
                    draw_curve_key_markers(
                        canvas,
                        tf,
                        doc.selected_curve_idx,
                        doc.selection,
                        &curve.keys,
                    );
                });
        },
    );
}

fn draw_curve_grid_guides(
    canvas: &mut irisui::widgets::canvas::ImmediateCanvas,
    tf: &PanZoomTransform,
    playhead_norm: f32,
) {
    [0.0_f32, 0.25, 0.5, 0.75, 1.0].iter().for_each(|&t| {
        canvas.draw_line(
            tf.virtual_to_local(Point::new(
                curve_to_virtual(t, VALUE_MIN)[0],
                curve_to_virtual(t, VALUE_MIN)[1],
            )),
            tf.virtual_to_local(Point::new(
                curve_to_virtual(t, VALUE_MAX)[0],
                curve_to_virtual(t, VALUE_MAX)[1],
            )),
            Color::rgba(
                1.0,
                1.0,
                1.0,
                if t == 0.0 || t == 1.0 { 0.22 } else { 0.08 },
            ),
            1.0,
        );
    });
    [-1.0_f32, 0.0, 0.5, 1.0, 2.0].iter().for_each(|&v| {
        canvas.draw_line(
            tf.virtual_to_local(Point::new(
                curve_to_virtual(0.0, v)[0],
                curve_to_virtual(0.0, v)[1],
            )),
            tf.virtual_to_local(Point::new(
                curve_to_virtual(1.0, v)[0],
                curve_to_virtual(1.0, v)[1],
            )),
            Color::rgba(
                1.0,
                1.0,
                1.0,
                if (v - 0.0).abs() < 1e-4 { 0.26 } else { 0.09 },
            ),
            1.0,
        );
    });
    canvas.draw_line(
        tf.virtual_to_local(Point::new(
            curve_to_virtual(playhead_norm, VALUE_MIN)[0],
            curve_to_virtual(playhead_norm, VALUE_MIN)[1],
        )),
        tf.virtual_to_local(Point::new(
            curve_to_virtual(playhead_norm, VALUE_MAX)[0],
            curve_to_virtual(playhead_norm, VALUE_MAX)[1],
        )),
        Color::rgba(1.0, 0.45, 0.22, 0.92),
        1.8,
    );
}

fn draw_compiled_curve_polyline(
    canvas: &mut irisui::widgets::canvas::ImmediateCanvas,
    tf: &PanZoomTransform,
    compiled: &CompiledFloatCurve,
) {
    if compiled.keys.is_empty() {
        return;
    }
    (0..64).for_each(|step| {
        canvas.draw_line(
            tf.virtual_to_local(Point::new(
                curve_to_virtual(step as f32 / 64.0, compiled.sample(step as f32 / 64.0))[0],
                curve_to_virtual(step as f32 / 64.0, compiled.sample(step as f32 / 64.0))[1],
            )),
            tf.virtual_to_local(Point::new(
                curve_to_virtual(
                    (step + 1) as f32 / 64.0,
                    compiled.sample((step + 1) as f32 / 64.0),
                )[0],
                curve_to_virtual(
                    (step + 1) as f32 / 64.0,
                    compiled.sample((step + 1) as f32 / 64.0),
                )[1],
            )),
            Color::rgba(0.24, 0.88, 0.98, 0.95),
            2.2,
        );
    });
}

fn draw_key_tangent_handles(
    canvas: &mut irisui::widgets::canvas::ImmediateCanvas,
    tf: &PanZoomTransform,
    keys: &[ae_animator::FloatCurveKey],
) {
    keys.iter().for_each(|k| {
        if matches!(k.tangent_mode, TangentMode::Auto | TangentMode::Free) {
            canvas.draw_line(
                tf.virtual_to_local(Point::new(
                    curve_to_virtual(k.time_norm, k.value)[0],
                    curve_to_virtual(k.time_norm, k.value)[1],
                )),
                tf.virtual_to_local(Point::new(
                    curve_to_virtual((k.time_norm - 0.08).max(0.0), k.value - k.in_tangent * 0.08)
                        [0],
                    curve_to_virtual((k.time_norm - 0.08).max(0.0), k.value - k.in_tangent * 0.08)
                        [1],
                )),
                Color::rgba(0.96, 0.72, 0.28, 0.85),
                1.4,
            );
            canvas.draw_line(
                tf.virtual_to_local(Point::new(
                    curve_to_virtual(k.time_norm, k.value)[0],
                    curve_to_virtual(k.time_norm, k.value)[1],
                )),
                tf.virtual_to_local(Point::new(
                    curve_to_virtual(
                        (k.time_norm + 0.08).min(1.0),
                        k.value + k.out_tangent * 0.08,
                    )[0],
                    curve_to_virtual(
                        (k.time_norm + 0.08).min(1.0),
                        k.value + k.out_tangent * 0.08,
                    )[1],
                )),
                Color::rgba(0.95, 0.45, 0.78, 0.85),
                1.4,
            );
        }
    });
}

fn draw_curve_key_markers(
    canvas: &mut irisui::widgets::canvas::ImmediateCanvas,
    tf: &PanZoomTransform,
    curve_idx: usize,
    selection: &TimelineSelection,
    keys: &[ae_animator::FloatCurveKey],
) {
    keys.iter().enumerate().for_each(|(key_idx, k)| {
        canvas.fill_styled_rect(
            Rect::new(
                tf.virtual_to_local(Point::new(
                    curve_to_virtual(k.time_norm, k.value)[0],
                    curve_to_virtual(k.time_norm, k.value)[1],
                ))
                .x - 6.0,
                tf.virtual_to_local(Point::new(
                    curve_to_virtual(k.time_norm, k.value)[0],
                    curve_to_virtual(k.time_norm, k.value)[1],
                ))
                .y - 6.0,
                12.0,
                12.0,
            ),
            tangent_color(k.tangent_mode),
            if *selection == (TimelineSelection::CurveKey { curve_idx, key_idx }) {
                Color::WHITE
            } else {
                Color::rgba(0.10, 0.12, 0.16, 0.95)
            },
            1.5,
            2.0,
        );
    });
}

fn render_curve_key_handles(pz: &mut PanZoomScope<'_, '_>, doc: &mut CurveCanvasDoc<'_>) {
    (0..doc
        .clip_asset
        .float_curves
        .get(doc.selected_curve_idx)
        .map_or(0, |c| c.keys.len()))
        .for_each(|key_idx| {
            render_single_curve_key_box(pz, doc, key_idx);
        });
}

fn render_single_curve_key_box(
    pz: &mut PanZoomScope<'_, '_>,
    doc: &mut CurveCanvasDoc<'_>,
    key_idx: usize,
) {
    pz.draggable_box(PanZoomBoxSpec::new(
        "TimelineCurveKey",
        timeline_tag(
            "timeline.curve.key",
            ((doc.selected_curve_idx as u64) << 16) | (key_idx as u64 + 1),
        ),
        [
            curve_to_virtual(
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].time_norm,
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].value,
            )[0] - 11.0,
            curve_to_virtual(
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].time_norm,
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].value,
            )[1] - 11.0,
            curve_to_virtual(
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].time_norm,
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].value,
            )[0] + 11.0,
            curve_to_virtual(
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].time_norm,
                doc.clip_asset.float_curves[doc.selected_curve_idx].keys[key_idx].value,
            )[1] + 11.0,
        ],
        *doc.selection
            == TimelineSelection::CurveKey {
                curve_idx: doc.selected_curve_idx,
                key_idx,
            },
    ))
    .on_click(|| {
        *doc.selection = TimelineSelection::CurveKey {
            curve_idx: doc.selected_curve_idx,
            key_idx,
        };
        *doc.author_revision = doc.author_revision.wrapping_add(1);
        doc.notifier.tag_redraw(PanelId::AnimationTimeline);
    })
    .on_drag_virtual(|delta_v| {
        apply_curve_key_drag(doc, key_idx, delta_v);
    });
}

fn apply_curve_key_drag(doc: &mut CurveCanvasDoc<'_>, key_idx: usize, delta_virtual: Point) {
    if delta_virtual.x.abs() <= f32::EPSILON && delta_virtual.y.abs() <= f32::EPSILON {
        return;
    }
    doc.clip_asset
        .float_curves
        .get_mut(doc.selected_curve_idx)
        .and_then(|c| c.keys.get_mut(key_idx))
        .into_iter()
        .for_each(|key| {
            key.time_norm =
                (key.time_norm + virtual_delta_to_curve(delta_virtual).0).clamp(0.0, 1.0);
            key.value =
                (key.value + virtual_delta_to_curve(delta_virtual).1).clamp(VALUE_MIN, VALUE_MAX);
        });
    doc.clip_asset
        .float_curves
        .get_mut(doc.selected_curve_idx)
        .into_iter()
        .for_each(|c| c.keys.sort_by(|a, b| a.time_norm.total_cmp(&b.time_norm)));
    *doc.author_revision = doc.author_revision.wrapping_add(1);
    doc.action_bus.emit(EngineUiAction::Animator(
        AnimatorUiAction::SyncClip3DAsset {
            asset: Box::new(doc.clip_asset.clone()),
        },
    ));
    doc.notifier.tag_redraw(PanelId::AnimationTimeline);
}
