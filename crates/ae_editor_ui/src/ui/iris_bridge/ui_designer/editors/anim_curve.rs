// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Draggable cubic-Bezier curve preview and selected keyframe time/value inspector
//! for the `.aeuianim` timeline pane.

use super::super::panes::audit::label_text;
use super::super::types::UiDesignerHostAction;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_uidesign::{UiAnimEditorState, UiAnimValue, UiEasing, bezier_handles};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const CURVE_PREVIEW_WIDTH: f32 = 172.0;
const CURVE_VIRTUAL_SIZE: Size = Size::new(100.0, 100.0);
const HANDLE_HALF_PX: f32 = 5.5;
const UI_DESIGNER_TAG_CURVE_VP: u64 = UiTag::from_str("ui_designer.anim.curve_vp").raw();
const UI_DESIGNER_TAG_CURVE_BOARD: u64 = UiTag::from_str("ui_designer.anim.curve_board").raw();
/// Tag for dragging cubic-Bezier control handle `P1`.
pub const UI_DESIGNER_TAG_CURVE_H1: u64 = UiTag::from_str("ui_designer.anim.curve_h1").raw();
/// Tag for dragging cubic-Bezier control handle `P2`.
pub const UI_DESIGNER_TAG_CURVE_H2: u64 = UiTag::from_str("ui_designer.anim.curve_h2").raw();

fn to_canvas(nx: f32, ny: f32) -> [f32; 2] {
    [10.0 + nx * 80.0, 90.0 - ny * 80.0]
}

fn draw_curve_polyline(pz: &mut PanZoomScope<'_, '_>, pts: &[[f32; 2]]) {
    pts.windows(2).for_each(|seg| {
        pz.draw_line_virtual(
            to_canvas(seg[0][0], seg[0][1]),
            to_canvas(seg[1][0], seg[1][1]),
            Color::rgba(0.26, 0.85, 0.96, 1.0),
            2.0,
        );
    });
}

fn handle_box_bounds(pos: [f32; 2]) -> [f32; 4] {
    [
        pos[0] - HANDLE_HALF_PX,
        pos[1] - HANDLE_HALF_PX,
        pos[0] + HANDLE_HALF_PX,
        pos[1] + HANDLE_HALF_PX,
    ]
}

fn draw_bezier_handle(
    pz: &mut PanZoomScope<'_, '_>,
    name: &'static str,
    tag: u64,
    anchor: [f32; 2],
    pos: [f32; 2],
    on_drag: impl FnOnce(Point),
) {
    pz.draw_line_virtual(anchor, pos, Color::rgba(0.95, 0.48, 0.78, 0.85), 1.0);
    pz.draw_filled_rect_virtual(
        handle_box_bounds(pos),
        Color::rgba(0.95, 0.48, 0.78, 0.95),
        Some(Color::WHITE),
        1.0,
        3.0,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        name,
        tag,
        handle_box_bounds(pos),
        false,
    ))
    .on_drag_virtual(on_drag);
}

fn shift_p1(h: [f32; 4], d: Point) -> [f32; 4] {
    [
        (h[0] + d.x / 80.0).clamp(0.0, 1.0),
        h[1] - d.y / 80.0,
        h[2],
        h[3],
    ]
}

fn shift_p2(h: [f32; 4], d: Point) -> [f32; 4] {
    [
        h[0],
        h[1],
        (h[2] + d.x / 80.0).clamp(0.0, 1.0),
        h[3] - d.y / 80.0,
    ]
}

fn draw_curve_handles(
    pz: &mut PanZoomScope<'_, '_>,
    h: [f32; 4],
    next_bezier: &mut Option<[f32; 4]>,
) {
    draw_bezier_handle(
        pz,
        "UiAnimBezierH1",
        UI_DESIGNER_TAG_CURVE_H1,
        [10.0, 90.0],
        to_canvas(h[0], h[1]),
        |d| *next_bezier = Some(shift_p1(h, d)),
    );
    draw_bezier_handle(
        pz,
        "UiAnimBezierH2",
        UI_DESIGNER_TAG_CURVE_H2,
        [90.0, 10.0],
        to_canvas(h[2], h[3]),
        |d| *next_bezier = Some(shift_p2(h, d)),
    );
}

fn draw_curve_guides(
    pz: &mut PanZoomScope<'_, '_>,
    easing: UiEasing,
    next_bezier: &mut Option<[f32; 4]>,
) {
    pz.draw_line_virtual(
        [10.0, 90.0],
        [90.0, 90.0],
        Color::rgba(0.32, 0.36, 0.44, 0.70),
        1.0,
    );
    pz.draw_line_virtual(
        [10.0, 10.0],
        [10.0, 90.0],
        Color::rgba(0.32, 0.36, 0.44, 0.70),
        1.0,
    );
    bezier_handles(easing)
        .into_iter()
        .for_each(|h| draw_curve_handles(pz, h, next_bezier));
}

fn emit_curve_viewport(
    wrap: &mut UiScope<'_>,
    zoom: &mut f32,
    pan: &mut [f32; 2],
    easing: UiEasing,
    curve_pts: &[[f32; 2]],
    next_bezier: &mut Option<[f32; 4]>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    wrap.pan_zoom_viewport(
        PanZoomSpec::new(
            UI_DESIGNER_TAG_CURVE_VP,
            UI_DESIGNER_TAG_CURVE_BOARD,
            CURVE_VIRTUAL_SIZE,
            zoom,
            pan,
        )
        .with_names("UiAnimCurveViewport", "UiAnimCurveBoard")
        .grid(false, 20.0)
        .show_dimensions_badge(false),
        |pz| {
            draw_curve_guides(pz, easing, next_bezier);
            draw_curve_polyline(pz, curve_pts);
        },
    )
    .on_view_changed(|| notifier.tag_redraw(PanelId::UiDesigner));
}

fn emit_value_controls(
    row: &mut UiScope<'_>,
    val: UiAnimValue,
    editor: &mut UiAnimEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    match val {
        UiAnimValue::Float(v) => row.prop_f32_val("Val", v, -1000.0..=1000.0, 0.02, |next| {
            apply_key_value(editor, UiAnimValue::Float(next), action_bus, notifier)
        }),
        UiAnimValue::Bool(b) => {
            row.prop_toggle("Val", b, || {
                apply_key_value(editor, UiAnimValue::Bool(!b), action_bus, notifier)
            });
        }
        UiAnimValue::Color(c) => row.prop_color_rgba_val("Col", c, |next| {
            apply_key_value(editor, UiAnimValue::Color(next), action_bus, notifier)
        }),
        UiAnimValue::Vec2([x, y]) => {
            row.prop_f32_val("X", x, -4096.0..=4096.0, 0.5, |nx| {
                apply_key_value(editor, UiAnimValue::Vec2([nx, y]), action_bus, notifier)
            });
            row.prop_f32_val("Y", y, -4096.0..=4096.0, 0.5, |ny| {
                apply_key_value(editor, UiAnimValue::Vec2([x, ny]), action_bus, notifier)
            });
        }
    }
}

fn apply_key_value(
    editor: &mut UiAnimEditorState,
    value: UiAnimValue,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if editor.set_selected_key_value(value) {
        action_bus.emit(EngineUiAction::UiDesigner(
            UiDesignerHostAction::ApplyAnimPreview,
        ));
        notifier.tag_redraw(PanelId::UiDesigner);
    }
}

fn apply_key_time(
    editor: &mut UiAnimEditorState,
    time_sec: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor
        .set_selected_key_time(time_sec)
        .into_iter()
        .for_each(|_| {
            action_bus.emit(EngineUiAction::UiDesigner(
                UiDesignerHostAction::ApplyAnimPreview,
            ));
            notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn emit_key_edit_row(
    row: &mut UiScope<'_>,
    t: f32,
    val: UiAnimValue,
    editor: &mut UiAnimEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    label_text(
        row,
        "UiAnimKeyEditLabel",
        "Key:",
        10.0,
        Color::rgba(0.68, 0.78, 0.90, 0.95),
    );
    row.prop_f32_val(
        "t(s)",
        t,
        0.0..=editor.clip.duration_sec.max(0.1),
        0.01,
        |next| apply_key_time(editor, next, action_bus, notifier),
    );
    emit_value_controls(row, val, editor, action_bus, notifier);
}

/// Renders the time and value editors for the currently selected keyframe.
pub(super) fn emit_selected_key_editor(
    center: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor
        .selected_keyframe()
        .map(|k| (k.time_sec, k.value))
        .into_iter()
        .for_each(|(t, val)| {
            center.row(|row| emit_key_edit_row(row, t, val, editor, action_bus, notifier));
        });
}

/// Renders the interactive Bezier curve viewport and applies dragged handle coordinates.
pub(super) fn emit_curve_preview(
    body: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    body.container_named(
        "UiAnimCurvePreviewWrap",
        Style::new()
            .width(CURVE_PREVIEW_WIDTH)
            .flex_shrink(0.0)
            .flex_col()
            .padding_insets(Insets::new(4.0, 4.0, 4.0, 4.0)),
        |wrap| emit_curve_preview_inner(wrap, editor, &mut None, notifier),
    );
}

fn emit_curve_preview_inner(
    wrap: &mut UiScope<'_>,
    editor: &mut UiAnimEditorState,
    next_bezier: &mut Option<[f32; 4]>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    editor.with_curve_preview(20, |zoom, pan, easing, pts| {
        emit_curve_viewport(wrap, zoom, pan, easing, pts, next_bezier, notifier)
    });
    next_bezier.take().into_iter().for_each(|[x1, y1, x2, y2]| {
        if editor.set_selected_key_bezier(x1, y1, x2, y2) {
            notifier.tag_redraw(PanelId::UiDesigner);
        }
    });
}
