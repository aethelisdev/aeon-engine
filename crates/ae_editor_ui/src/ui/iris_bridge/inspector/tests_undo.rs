// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Inspector Numeric Commit & Engine Undo/Redo Regression Tests
//!
//! Verifies end-to-end separation between transient text editing (`TextUndoStack`),
//! continuous pointer drags (`LiveUpdate*` / `ModifyComponent`), and finalized engine
//! undo history commits (`ModifyPosition` / `CommitComponentModify`).

use ae_plugin_api::{Name, Position, RigidBody, Rotation, Scale, engine_component_registry};
use irisui::core::event::{KeyCode as IrisKeyCode, UiEvent};
use irisui::prelude::*;
use irisui::widgets::declarative::property_vec3_axis_tag;
use irisui::workbench::ActionBus;

#[test]
fn test_transform_card_enter_commit_emits_modify_position_and_ctrl_z_not_swallowed() {
    let mut tree = UiTree::new();
    tree.set_numeric_undo_enabled(false);
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        Name("Cube".to_string()),
        Position::new(1.0, 2.0, 3.0),
        Rotation::identity(),
        Scale::one(),
    ));

    let pos_base_tag = {
        let root = tree.create_root().expect("root");
        let scope = UiScope::new(&mut tree, root);
        scope.tag_for("Position")
    };
    let pos_x_tag = property_vec3_axis_tag(pos_base_tag, 0);

    // 1. Render once and seed box rect for Position X pill.
    tree.clear();
    let root = tree.create_root().expect("root");
    let mut bus = ActionBus::new();
    super::transform::build_transform_card(
        &mut UiScope::new(&mut tree, root),
        &world,
        entity,
        &mut bus,
    );
    assert!(bus.drain().next().is_none());
    let pos_x_rect = tree
        .iter()
        .find(|(_, n)| n.tag == pos_x_tag)
        .map(|(_, n)| n.computed_rect)
        .unwrap_or(Rect::new(0.0, 0.0, 54.0, 20.0));
    tree.tag_rects
        .insert(pos_x_tag, Rect::new(pos_x_rect.x, pos_x_rect.y, 54.0, 20.0));

    // 2. Click Position X pill to enter inline numeric edit session.
    tree.clear();
    let root = tree.create_root().expect("root");
    tree.event_state.frame_clicked_tag = Some(pos_x_tag);
    super::transform::build_transform_card(
        &mut UiScope::new(&mut tree, root),
        &world,
        entity,
        &mut bus,
    );
    tree.event_state.frame_clicked_tag = None;
    assert!(tree.event_state.has_text_input_focus());
    assert!(bus.drain().next().is_none());

    // 3. Type "42" (dispatch on active tree before rebuild, matching Workbench loop).
    for (k, ch) in [
        (IrisKeyCode::Character('4'), "4"),
        (IrisKeyCode::Character('2'), "2"),
    ] {
        let _ = tree.dispatch_event(&UiEvent::KeyboardInput {
            key: k,
            text: Some(ch.to_string()),
            is_pressed: true,
            ctrl_held: false,
            shift_held: false,
        });
        tree.clear();
        let r = tree.create_root().expect("root");
        super::transform::build_transform_card(
            &mut UiScope::new(&mut tree, r),
            &world,
            entity,
            &mut bus,
        );
    }
    assert_eq!(tree.event_state.text_edit_buffer(pos_x_tag), Some("42"));
    assert!(bus.drain().next().is_none());

    // Ctrl+Z before Enter must stay inside TextUndoStack without emitting ModifyPosition.
    let text_undo_res = tree.dispatch_event(&UiEvent::KeyboardInput {
        key: IrisKeyCode::Character('z'),
        text: None,
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    });
    assert!(
        text_undo_res.consumed,
        "Ctrl+Z while typing inside numeric pill must be handled by TextUndoStack"
    );
    tree.clear();
    let r = tree.create_root().expect("root");
    super::transform::build_transform_card(
        &mut UiScope::new(&mut tree, r),
        &world,
        entity,
        &mut bus,
    );
    assert_eq!(tree.event_state.text_edit_buffer(pos_x_tag), Some("4"));
    assert!(bus.drain().next().is_none());

    // Second Ctrl+Z inside numeric pill restores the initial "1.0" text buffer.
    let second_text_undo = tree.dispatch_event(&UiEvent::KeyboardInput {
        key: IrisKeyCode::Character('z'),
        text: None,
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    });
    assert!(second_text_undo.consumed);
    tree.clear();
    let r = tree.create_root().expect("root");
    super::transform::build_transform_card(
        &mut UiScope::new(&mut tree, r),
        &world,
        entity,
        &mut bus,
    );
    assert_eq!(tree.event_state.text_edit_buffer(pos_x_tag), Some("1.0"));
    assert!(bus.drain().next().is_none());

    // 4. Select-all (Ctrl+A), type "42", and press Enter -> must commit ModifyPosition(1.0, 42.0) & release Ctrl+Z.
    let _ = tree.dispatch_event(&UiEvent::KeyboardInput {
        key: IrisKeyCode::Character('a'),
        text: None,
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    });
    tree.clear();
    let r = tree.create_root().expect("root");
    super::transform::build_transform_card(
        &mut UiScope::new(&mut tree, r),
        &world,
        entity,
        &mut bus,
    );
    for (k, ch) in [
        (IrisKeyCode::Character('4'), "4"),
        (IrisKeyCode::Character('2'), "2"),
    ] {
        let _ = tree.dispatch_event(&UiEvent::KeyboardInput {
            key: k,
            text: Some(ch.to_string()),
            is_pressed: true,
            ctrl_held: false,
            shift_held: false,
        });
        tree.clear();
        let r = tree.create_root().expect("root");
        super::transform::build_transform_card(
            &mut UiScope::new(&mut tree, r),
            &world,
            entity,
            &mut bus,
        );
    }
    let _ = tree.dispatch_event(&UiEvent::KeyboardInput {
        key: IrisKeyCode::Enter,
        text: None,
        is_pressed: true,
        ctrl_held: false,
        shift_held: false,
    });
    tree.clear();
    let r = tree.create_root().expect("root");
    super::transform::build_transform_card(
        &mut UiScope::new(&mut tree, r),
        &world,
        entity,
        &mut bus,
    );

    let actions: Vec<_> = bus.drain().collect();
    assert_eq!(actions.len(), 1);
    let crate::ui::types::EngineUiAction::CommitComponentModify(
        e,
        "Position",
        old_bytes,
        new_bytes,
    ) = &actions[0]
    else {
        panic!(
            "expected CommitComponentModify(Position), got {:?}",
            actions[0]
        );
    };
    let old_p: Position = postcard::from_bytes(old_bytes).expect("decode old Position");
    let new_p: Position = postcard::from_bytes(new_bytes).expect("decode new Position");
    assert_eq!(*e, entity);
    assert!((old_p.x - 1.0).abs() < 1e-4, "old_p = {old_p:?}");
    assert!((new_p.x - 42.0).abs() < 1e-4, "new_p = {new_p:?}");
    assert!(
        !tree.event_state.has_text_input_focus(),
        "Enter submit must exit text edit mode"
    );

    // 5. Ctrl+Z after Enter must NOT be swallowed by IrisUI NumericUndoStack.
    let post_enter_ctrl_z = tree.dispatch_event(&UiEvent::KeyboardInput {
        key: IrisKeyCode::Character('z'),
        text: None,
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    });
    assert!(
        !post_enter_ctrl_z.consumed,
        "Ctrl+Z after committing numeric edit must propagate to editor UndoStack"
    );
}

#[test]
fn test_component_drag_live_updates_and_commits_single_undo_on_release() {
    let mut tree = UiTree::new();
    tree.set_numeric_undo_enabled(false);
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        Name("Body".to_string()),
        RigidBody {
            mass: 1.0,
            ..Default::default()
        },
    ));

    let mass_tag = {
        let root = tree.create_root().expect("root");
        let s = UiScope::new(&mut tree, root);
        s.tag_for("Mass")
    };

    // 1. Live drag frame -> emits ModifyComponent only (no CommitComponentModify yet).
    tree.clear();
    let mut bus = ActionBus::new();
    tree.event_state.is_pointer_drag_active = true;
    tree.event_state.pointer_capture_tag = Some(mass_tag);
    tree.event_state.frame_drag_delta = Some(Point::new(15.0, 0.0));
    {
        let root = tree.create_root().expect("root");
        let mut scope = UiScope::new(&mut tree, root);
        super::component_edit::edit_component_with::<RigidBody>(
            &mut scope,
            &world,
            entity,
            "RigidBody",
            &mut bus,
            |card, rb| {
                card.prop_f32("Mass", &mut rb.mass, 0.0..=100.0, 0.1);
            },
        );
    }
    let live_actions: Vec<_> = bus.drain().collect();
    assert_eq!(live_actions.len(), 1);
    let live_bytes = match &live_actions[0] {
        crate::ui::types::EngineUiAction::ModifyComponent(e, name, bytes) => {
            assert_eq!(*e, entity);
            assert_eq!(*name, "RigidBody");
            bytes.clone()
        }
        other => panic!("expected live ModifyComponent, got {other:?}"),
    };
    ae_scene::components::modify_component(&mut world, entity, "RigidBody", &live_bytes);
    let mid_mass = world
        .inspect::<RigidBody, _>(entity, |rb| rb.mass)
        .expect("rigidbody exists");
    assert!(mid_mass > 1.0);

    // 2. Drag release frame -> emits CommitComponentModify with original baseline 1.0 -> mid_mass.
    tree.clear();
    let root = tree.create_root().expect("root");
    tree.event_state.is_pointer_drag_active = false;
    tree.event_state.pointer_capture_tag = None;
    tree.event_state.frame_drag_delta = None;
    tree.event_state.frame_drag_released_tag = Some(mass_tag);
    {
        let mut scope = UiScope::new(&mut tree, root);
        super::component_edit::edit_component_with::<RigidBody>(
            &mut scope,
            &world,
            entity,
            "RigidBody",
            &mut bus,
            |card, rb| {
                card.prop_f32("Mass", &mut rb.mass, 0.0..=100.0, 0.1);
            },
        );
    }
    let commit_actions: Vec<_> = bus.drain().collect();
    assert_eq!(commit_actions.len(), 1);
    let (old_bytes, new_bytes) = match &commit_actions[0] {
        crate::ui::types::EngineUiAction::CommitComponentModify(e, name, old_b, new_b) => {
            assert_eq!(*e, entity);
            assert_eq!(*name, "RigidBody");
            (old_b.clone(), new_b.clone())
        }
        other => panic!("expected CommitComponentModify on release, got {other:?}"),
    };

    // Undo command constructed from CommitComponentModify must restore original mass == 1.0.
    let mut undo_cmd = ae_editor::undo_redo::Command::Modify(
        entity,
        ae_editor::undo_redo::Property::Component {
            type_name: "RigidBody".to_string(),
            old_data: old_bytes,
            new_data: new_bytes,
        },
    );
    undo_cmd.undo(&mut world, engine_component_registry());
    let reverted = world
        .inspect::<RigidBody, _>(entity, |rb| rb.mass)
        .expect("rigidbody exists");
    assert!((reverted - 1.0).abs() < 1e-4);

    // 3. Negative case: idle unchanged frame must emit zero actions.
    tree.clear();
    let root_idle = tree.create_root().expect("root");
    tree.event_state.frame_drag_released_tag = None;
    {
        let mut scope = UiScope::new(&mut tree, root_idle);
        super::component_edit::edit_component_with::<RigidBody>(
            &mut scope,
            &world,
            entity,
            "RigidBody",
            &mut bus,
            |card, rb| {
                card.prop_f32("Mass", &mut rb.mass, 0.0..=100.0, 0.1);
            },
        );
    }
    assert!(bus.drain().next().is_none());
}
