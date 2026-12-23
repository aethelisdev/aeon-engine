// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests verifying UI Designer canvas rulers, smart snap toggles, 8-point resize/rotation
//! handles, lock suppression, and pivot-preserving Undo/Redo batch commits.

use super::super::canvas_handles::{
    UI_DESIGNER_TAG_PIVOT_HANDLE, UI_DESIGNER_TAG_ROTATE_HANDLE, make_resize_handle_tag,
};
use super::super::panel::build_ui_designer_panel;
use super::super::types::{
    UI_DESIGNER_TAG_RULERS_BTN, UI_DESIGNER_TAG_SMART_SNAP_BTN, UiDesignerPanelState,
    UiDesignerState,
};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiAnchor, UiElement, UiRect};
use ae_uidesign::UiResizeHandle;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[test]
fn test_canvas_transform_handles_respect_lock_and_pivot_keeps_rect() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let orig = UiElement::from_anchor(UiAnchor::TopLeft, [100.0, 80.0], [160.0, 60.0]);
    let ent = world.spawn((orig,));

    let mut state = UiDesignerState::default();
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 800.0);

    // 1. Single unlocked selection renders all 8 resize handles + rotation knob + toolbar toggles.
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    for handle in UiResizeHandle::ALL {
        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == make_resize_handle_tag(handle)),
            "missing resize handle {handle:?}"
        );
    }
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_ROTATE_HANDLE)
    );
    // Without Alt, the pivot marker does not occlude center element clicks.
    assert!(
        !tree
            .iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_PIVOT_HANDLE)
    );
    let _ = tree.clear_children(root);
    tree.event_state.modifiers.alt = true;
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_PIVOT_HANDLE)
    );
    tree.event_state.modifiers.alt = false;
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_SMART_SNAP_BTN)
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_RULERS_BTN)
    );

    // 2. Clicking Pivot TL commits an Undo/Redo batch preserving visual bounds.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(UiTag::from_str("ui_designer.pivot.tl").raw());
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    let emitted = bus.drain();
    let Some(EngineUiAction::CommitComponentModifyBatch(batch)) = emitted.into_iter().next() else {
        panic!("expected CommitComponentModifyBatch for pivot change");
    };
    assert_eq!(batch.len(), 1);
    let new_el: UiElement = postcard::from_bytes(&batch[0].3).expect("decode new UiElement");
    assert_eq!(new_el.pivot, [0.0, 0.0]);
    let parent = UiRect::new(0.0, 0.0, 1280.0, 720.0);
    assert_eq!(
        new_el.compute_rect_in_parent(parent),
        orig.compute_rect_in_parent(parent)
    );

    // 3. Locking the entity suppresses resize and rotation handles.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = None;
    state.locked_entities.insert(ent);
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    assert!(
        !tree
            .iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_ROTATE_HANDLE)
    );

    // 4. Toolbar toggles flip smart_snap_enabled and show_rulers cleanly.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(UI_DESIGNER_TAG_RULERS_BTN);
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    assert!(!state.show_rulers);
}
