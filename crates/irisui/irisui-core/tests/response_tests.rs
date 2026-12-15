// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use irisui_core::{Point, Rect, ResponseFlags, WidgetId, WidgetResponse};

#[test]
fn test_widget_response_flags_and_helpers() {
    let id = WidgetId::default();
    let rect = Rect::new(10.0, 20.0, 100.0, 30.0);
    let resp = WidgetResponse::from_flags(
        id,
        rect,
        ResponseFlags::CLICKED | ResponseFlags::HOVERED | ResponseFlags::DOUBLE_CLICKED,
    );

    assert_eq!(resp.id, id);
    assert_eq!(resp.rect(), rect);
    assert!(resp.clicked());
    assert!(resp.hovered());
    assert!(resp.double_clicked());
    assert!(!resp.changed());
    assert!(!resp.dragged());
    assert!(!resp.is_focused());
}

#[test]
fn test_widget_response_builder_pattern() {
    let id = WidgetId::default();
    let rect = Rect::new(0.0, 0.0, 50.0, 50.0);
    let resp = WidgetResponse::empty(id)
        .with_rect(rect)
        .with_clicked(true)
        .with_hovered(true)
        .with_pressed(true)
        .with_changed(true)
        .with_dragged(true)
        .with_secondary_clicked(true)
        .with_middle_clicked(true);

    assert!(resp.clicked());
    assert!(resp.hovered());
    assert!(resp.pressed());
    assert!(resp.changed());
    assert!(resp.dragged());
    assert!(resp.secondary_clicked());
    assert!(resp.middle_clicked());
    assert_eq!(resp.rect(), rect);

    let cleared = resp.with_clicked(false).with_dragged(false);
    assert!(!cleared.clicked());
    assert!(!cleared.dragged());
    assert!(cleared.changed());
}

#[test]
fn test_widget_response_focus_transitions() {
    let id = WidgetId::default();
    let resp = WidgetResponse::empty(id)
        .with_focused(true)
        .with_gained_focus(true);

    assert!(resp.is_focused());
    assert!(resp.gained_focus());
    assert!(!resp.lost_focus());

    let lost = resp.with_focused(false).with_lost_focus(true);
    assert!(!lost.is_focused());
    assert!(lost.lost_focus());
}

#[test]
fn test_widget_response_pointer_pos() {
    let id = WidgetId::default();
    let resp = WidgetResponse::empty(id);
    assert_eq!(resp.interact_pointer_pos(), None);

    let pos = Point::new(142.5, 87.0);
    let resp_with_pos = resp.with_pointer_pos(Some(pos));
    assert_eq!(resp_with_pos.interact_pointer_pos(), Some(pos));
}

#[test]
fn test_widget_response_fluent_handlers() {
    let id = WidgetId::default();
    let mut clicked = false;
    let mut double_clicked = false;
    let mut dragged = false;
    let mut changed = false;
    let mut hovered = false;
    let mut any_clicked = false;

    let resp = WidgetResponse::empty(id)
        .with_clicked(true)
        .with_hovered(true)
        .on_click(|| clicked = true)
        .on_any_click(|| any_clicked = true)
        .on_double_click(|| double_clicked = true)
        .on_drag(|| dragged = true)
        .on_change(|| changed = true)
        .on_hover(|| hovered = true);

    assert!(clicked);
    assert!(any_clicked);
    assert!(!double_clicked);
    assert!(!dragged);
    assert!(!changed);
    assert!(hovered);
    assert_eq!(resp.id, id);
    assert_eq!(resp.map_click(|| 77), Some(77));
    assert_eq!(resp.then_click(|| Some("ok")), Some("ok"));
    assert_eq!(WidgetResponse::empty(id).map_click(|| 77), None);
    assert_eq!(WidgetResponse::empty(id).then_click(|| Some("ok")), None);
}

#[test]
fn test_widget_response_on_submit_triggers_only_when_submitted() {
    let id = WidgetId::default();
    let mut not_submitted = false;
    let mut submitted = false;

    let idle = WidgetResponse::empty(id).on_submit(|| not_submitted = true);
    assert!(!not_submitted);
    assert!(!idle.submitted());

    let done = WidgetResponse::from_flags(id, Rect::ZERO, ResponseFlags::SUBMITTED)
        .on_submit(|| submitted = true);
    assert!(submitted);
    assert!(done.submitted());
}

#[test]
fn test_widget_response_drag_release() {
    let id = WidgetId::default();
    let mut released = false;

    let resp = WidgetResponse::empty(id)
        .with_drag_released(true)
        .on_drag_release(|| released = true);

    assert!(resp.drag_released());
    assert!(released);

    let cleared = resp.with_drag_released(false);
    assert!(!cleared.drag_released());
}
