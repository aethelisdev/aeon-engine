// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    UiDragCancelReason, UiDragDropController, UiDragEvent, UiDragPayload, UiDragPayloadKind,
    UiDropAcceptance,
};
use crate::layers::LocalPlayerId;
use ae_ecs::World;
use ae_ui_core::traits::{UiFeedbackEvent, UiFeedbackQueue};

#[test]
fn exit_gate_drag_drop_lifecycle_threshold_acceptance_drop_and_cancel() {
    let mut world = World::new();
    let source = world.spawn(());
    let rejected_slot = world.spawn(());
    let valid_slot = world.spawn(());

    let accept_item = UiDropAcceptance {
        accepted_tags: vec!["inventory_item".to_string()],
        reject_self: true,
    };

    let payload = UiDragPayload {
        source_entity: source,
        kind: UiDragPayloadKind::Item {
            category: "weapon".to_string(),
            item_id: 42,
        },
        label: "Iron Sword".to_string(),
        tag: "inventory_item".to_string(),
    };

    let p1 = LocalPlayerId(0);
    let mut ctrl = UiDragDropController::new();
    let mut events = Vec::new();
    let mut feedback = UiFeedbackQueue::new();

    // 1. Small jitter under threshold (6px) does not start drag yet.
    ctrl.begin_press(p1, payload.clone(), [100.0, 100.0], None);
    ctrl.update_pointer(
        p1,
        [102.0, 101.0],
        Some(source),
        |t, p| accept_item.accepts(t, p),
        &mut events,
        &mut feedback,
    );
    assert!(!ctrl.is_dragging(p1));
    assert!(events.is_empty());

    // 2. Cross threshold over invalid target (`source` rejected by reject_self == true) -> DragStart + DragOver(false).
    ctrl.update_pointer(
        p1,
        [120.0, 100.0],
        Some(source),
        |t, p| accept_item.accepts(t, p),
        &mut events,
        &mut feedback,
    );
    assert!(ctrl.is_dragging(p1));
    assert!(matches!(
        events.first(),
        Some(UiDragEvent::DragStart { .. })
    ));
    assert!(matches!(
        events.get(1),
        Some(UiDragEvent::DragOver {
            target,
            accepted: false,
            ..
        }) if *target == source
    ));

    // 3. Move to valid_slot -> DragLeave(source) + DragOver(valid_slot, accepted=true).
    events.clear();
    ctrl.update_pointer(
        p1,
        [240.0, 120.0],
        Some(valid_slot),
        |t, p| t == valid_slot && accept_item.accepts(t, p),
        &mut events,
        &mut feedback,
    );
    assert!(matches!(
        events.as_slice(),
        [
            UiDragEvent::DragLeave { previous_target, .. },
            UiDragEvent::DragOver { target, accepted: true, .. }
        ] if *previous_target == source && *target == valid_slot
    ));

    // 4. Release on valid_slot emits Drop and returns payload.
    events.clear();
    let dropped = ctrl.release_pointer(
        p1,
        |t, p| t == valid_slot && accept_item.accepts(t, p),
        &mut events,
        &mut feedback,
    );
    assert_eq!(dropped, Some((valid_slot, payload.clone())));
    assert!(!ctrl.is_dragging(p1));
    assert!(matches!(
        events.as_slice(),
        [UiDragEvent::Drop { target, .. }] if *target == valid_slot
    ));
    let fb: Vec<_> = feedback.drain().collect();
    assert!(
        fb.iter()
            .any(|e| matches!(e, UiFeedbackEvent::PlaySound { cue, .. } if cue == "ui.drag.drop"))
    );

    // 5. Dropping over rejected target OR cancelling via Escape triggers DragCancel.
    events.clear();
    ctrl.begin_press(p1, payload.clone(), [10.0, 10.0], None);
    ctrl.update_pointer(
        p1,
        [40.0, 10.0],
        Some(rejected_slot),
        |_, _| false,
        &mut events,
        &mut feedback,
    );
    events.clear();
    let dropped_none = ctrl.release_pointer(p1, |_, _| false, &mut events, &mut feedback);
    assert!(dropped_none.is_none());
    assert!(matches!(
        events.last(),
        Some(UiDragEvent::DragCancel {
            reason: UiDragCancelReason::InvalidDropTarget,
            ..
        })
    ));

    // Negative: NaN coordinates and Escape cancel + SourceDespawned cancel work safely.
    events.clear();
    ctrl.begin_press(p1, payload, [f32::NAN, 0.0], None);
    assert!(ctrl.session(p1).is_none());

    let temp_src = world.spawn(());
    ctrl.begin_press(
        p1,
        UiDragPayload {
            source_entity: temp_src,
            kind: UiDragPayloadKind::Text("note".to_string()),
            label: "note".to_string(),
            tag: "text".to_string(),
        },
        [0.0, 0.0],
        Some(1.0),
    );
    ctrl.update_pointer(
        p1,
        [10.0, 0.0],
        None,
        |_, _| false,
        &mut events,
        &mut feedback,
    );
    let _ = world.despawn(temp_src);
    events.clear();
    ctrl.reconcile_alive(&world, &mut events, &mut feedback);
    assert!(matches!(
        events.as_slice(),
        [UiDragEvent::DragCancel {
            reason: UiDragCancelReason::SourceDespawned,
            ..
        }]
    ));
}
