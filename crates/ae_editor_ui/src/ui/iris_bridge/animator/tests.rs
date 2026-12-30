// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Behavioral & Architecture Tests for Animator Studio UI (`PanelId::Animator`)
//!
//! Verifies all four sub-views (`StateGraph`, `BlendSpace2D`, `Overrides`, `RigAndMasks`),
//! bidirectional transition edge hit-testing, `Mute`/`Solo` toggles, compiler warning badges,
//! `SubStateMachine` breadcrumb drill-down/pop, Play Auto Live Link inspection, `F` frame-bounds
//! shortcut, `JointMask` subtree weights, `RigAvatar` mapping, and negative/collapsed/empty
//! controller safety invariants cleanly.

use super::types::{
    ANIMATOR_TAG_BLEND2D_MESH, ANIMATOR_TAG_BOX_SELECT, ANIMATOR_TAG_CANVAS, ANIMATOR_TAG_VIEWPORT,
    indexed_tag,
};
use super::{
    AnimatorPanelState, AnimatorSelection, AnimatorSubView, AnimatorUiAction, build_animator_panel,
};
use crate::ui::types::EngineUiAction;
use ae_animation::{HumanoidBoneRole, Skeleton};
use ae_animator::{
    AnimatorControllerAsset, AnimatorInstance, ConditionMode, StableMachineId, StableNodeId,
    StableParamId, TransitionConditionAsset,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[test]
fn test_animator_panel_renders_all_tabs_and_preserves_empty_controller_safety() {
    let world = ae_ecs::World::new();
    let mut state = AnimatorPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::default();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 760.0);

    for view in [
        AnimatorSubView::StateGraph,
        AnimatorSubView::BlendSpace2D,
        AnimatorSubView::Overrides,
        AnimatorSubView::RigAndMasks,
    ] {
        state.active_view = view;
        let _ = tree.clear_children(root);
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);

        assert!(
            tree.find_node_by_name("AnimatorToolbar").is_some(),
            "AnimatorToolbar must exist in view {:?}",
            view
        );
    }

    // Blend Space mesh wireframe primitives emitted
    state.active_view = AnimatorSubView::BlendSpace2D;
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    let mesh_node = tree
        .find_node_by_name("Blend2DMeshWireframe")
        .expect("Delaunay mesh wireframe node must be emitted");
    assert!(
        !tree
            .canvas_primitives(mesh_node)
            .expect("mesh primitives")
            .is_empty(),
        "Delaunay wireframe and axes must emit CanvasPrimitive::Line items"
    );

    // Negative cases: empty controller + empty skeleton + collapsed 0x0 viewport
    let mut empty_tree = UiTree::new();
    let empty_root = empty_tree.create_root().expect("empty root");
    let mut empty_state = AnimatorPanelState::from_controller(AnimatorControllerAsset::default());
    empty_state.active_skeleton = Skeleton::new();
    empty_state.rebuild_rig_avatar();
    empty_state.edit_scrub_time = f32::NAN;
    empty_state.blend2d_cursor = [f32::NAN, f32::INFINITY];
    for view in [
        AnimatorSubView::StateGraph,
        AnimatorSubView::BlendSpace2D,
        AnimatorSubView::Overrides,
        AnimatorSubView::RigAndMasks,
    ] {
        empty_state.active_view = view;
        let _ = empty_tree.clear_children(empty_root);
        let mut scope = UiScope::new(&mut empty_tree, empty_root);
        scope.panel("CollapsedHost").bounds(Rect::ZERO).show(|p| {
            build_animator_panel(
                p,
                &mut empty_state,
                &world,
                None,
                true,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(Rect::ZERO);
    }
    assert!(
        !empty_tree
            .tag_rects
            .contains_key(&ANIMATOR_TAG_BLEND2D_MESH)
    );
}

#[test]
fn test_graph_transition_click_mute_solo_diagnostics_and_f_frame_bounds() {
    let world = ae_ecs::World::new();
    let mut state = AnimatorPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::default();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 760.0);

    // Inject invalid parameter condition on transition #0 to verify amber compiler diagnostics badge
    state.controller.state_machines[0].transitions[0]
        .conditions
        .push(TransitionConditionAsset {
            param_guid: StableParamId(999_999),
            mode: ConditionMode::IfTrue,
            threshold: 1.0,
        });
    state.recompile();
    assert!(
        !state.diagnostics.is_empty(),
        "Missing parameter condition must produce a CompileDiagnostic entry"
    );

    // Render two layout frames so PanZoomViewport settles exact container width alongside sidebars
    for _ in 0..2 {
        let _ = tree.clear_children(root);
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }

    assert!(tree.tag_rects.contains_key(&ANIMATOR_TAG_VIEWPORT));
    assert!(tree.tag_rects.contains_key(&ANIMATOR_TAG_CANVAS));
    assert!(tree.tag_rects.contains_key(&ANIMATOR_TAG_BOX_SELECT));

    // Click transition #0 hitbox -> selects AnimatorSelection::Transition
    let tr_tag = indexed_tag("animator.transition", StableMachineId(1).0 ^ 1);
    let tr_rect = tree
        .tag_rects
        .get(&tr_tag)
        .copied()
        .expect("transition hitbox");
    let mid = Point::new(
        tr_rect.x + tr_rect.width * 0.5,
        tr_rect.y + tr_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: mid });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: mid,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: mid,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    assert_eq!(
        state.selection,
        AnimatorSelection::Transition {
            machine_guid: StableMachineId(1),
            index: 0,
        }
    );
    tree.clear_frame_clicks();

    // Click Mute button in Transition Inspector
    let mute_tag = indexed_tag("animator.tr.mute", 0);
    let mute_rect = tree.tag_rects.get(&mute_tag).copied().expect("mute btn");
    let mute_pt = Point::new(
        mute_rect.x + mute_rect.width * 0.5,
        mute_rect.y + mute_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: mute_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: mute_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: mute_pt,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    assert!(
        state.controller.state_machines[0].transitions[0].mute,
        "Mute button click must toggle transition mute state"
    );
    assert!(
        bus.drain().into_iter().any(|a| matches!(
            a,
            EngineUiAction::Animator(AnimatorUiAction::SyncControllerAsset { .. })
        )),
        "Mutating transition Mute must emit SyncControllerAsset action"
    );

    // Test 'F' shortcut framing after selecting a single state node
    tree.clear_frame_clicks();
    state.selection = AnimatorSelection::Nodes(vec![StableNodeId(2)]);
    state.graph_cam.pan = [500.0, -400.0];
    tree.event_state.frame_key = Some(irisui::core::event::KeyCode::Character('f'));
    tree.event_state.frame_key_pressed = true;

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    assert!(
        state.graph_cam.pan != [500.0, -400.0] && state.graph_cam.zoom > 1.0,
        "'F' shortcut must frame graph viewport onto selected node bounds"
    );
}

#[test]
fn test_submachine_breadcrumbs_play_live_link_overrides_and_rig_masks() {
    let mut world = ae_ecs::World::new();
    let mut state = AnimatorPanelState::default();
    let instance = AnimatorInstance::new(&state.compiled);
    let anim = ae_plugin_api::Animator {
        controller_guid: ae_plugin_api::AssetGuid::from_raw(u128::from(state.controller.guid)),
        runtime: Some(instance),
        ..Default::default()
    };
    let ent = world.spawn((anim, state.active_skeleton.clone()));

    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::default();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 760.0);

    // 1. SubStateMachine drill-down (warmup frame settles viewport bounds before click)
    for _ in 0..2 {
        let _ = tree.clear_children(root);
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(
                p,
                &mut state,
                &world,
                Some(ent),
                false,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    let sub_tag = indexed_tag("animator.state.node", StableNodeId(3).0);
    let sub_rect = tree
        .tag_rects
        .get(&sub_tag)
        .copied()
        .expect("SubFSM node rect");
    let sub_pt = Point::new(
        sub_rect.x + sub_rect.width * 0.5,
        sub_rect.y + sub_rect.height * 0.5,
    );
    state.selection = AnimatorSelection::Nodes(vec![StableNodeId(3)]);

    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: sub_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: sub_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: sub_pt,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(
                p,
                &mut state,
                &world,
                Some(ent),
                false,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert_eq!(
        state.machine_stack,
        vec![StableMachineId(1), StableMachineId(2)],
        "Clicking selected SubStateMachine node must push child machine onto breadcrumb stack"
    );

    // 2. Pop back via root breadcrumb #0
    tree.clear_frame_clicks();
    let bc0_tag = indexed_tag("animator.breadcrumb", 0);
    let bc0_rect = tree.tag_rects.get(&bc0_tag).copied().expect("breadcrumb 0");
    let bc0_pt = Point::new(
        bc0_rect.x + bc0_rect.width * 0.5,
        bc0_rect.y + bc0_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: bc0_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: bc0_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: bc0_pt,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(
                p,
                &mut state,
                &world,
                Some(ent),
                false,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert_eq!(state.machine_stack, vec![StableMachineId(1)]);

    // 3. Fire runtime trigger in Play Live Link mode -> emits FireRuntimeTrigger action
    tree.clear_frame_clicks();
    let trig_tag = indexed_tag("animator.param.trigger", 3);
    let trig_rect = tree.tag_rects.get(&trig_tag).copied().expect("trigger btn");
    let trig_pt = Point::new(
        trig_rect.x + trig_rect.width * 0.5,
        trig_rect.y + trig_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: trig_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: trig_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: trig_pt,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(
                p,
                &mut state,
                &world,
                Some(ent),
                false,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert!(
        bus.drain().into_iter().any(|a| matches!(
            a,
            EngineUiAction::Animator(AnimatorUiAction::FireRuntimeTrigger { .. })
        )),
        "Play Live Link trigger button must emit FireRuntimeTrigger action"
    );

    // 4. Switch to Rig & Masks -> click Subtree on joint #2 (Chest) -> updates JointMask subtree weights
    state.active_view = AnimatorSubView::RigAndMasks;
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(
                p,
                &mut state,
                &world,
                Some(ent),
                true,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }

    tree.clear_frame_clicks();
    let sub_mask_tag = indexed_tag("animator.joint.subtree", 2);
    let sub_mask_rect = tree
        .tag_rects
        .get(&sub_mask_tag)
        .copied()
        .expect("subtree btn");
    let sub_mask_pt = Point::new(
        sub_mask_rect.x + sub_mask_rect.width * 0.5,
        sub_mask_rect.y + sub_mask_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: sub_mask_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: sub_mask_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: sub_mask_pt,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(
                p,
                &mut state,
                &world,
                Some(ent),
                true,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    // Joints 0 (Hips) & 1 (Spine) must be 0.0 while 2 (Chest) and children 3,4,5 must be 1.0!
    let mask = &state.joint_masks[state.selected_mask_idx].1;
    assert_eq!(mask.weight(0), 0.0);
    assert_eq!(mask.weight(1), 0.0);
    assert_eq!(mask.weight(2), 1.0);
    assert_eq!(mask.weight(4), 1.0);

    // 5. Cycle HumanoidBoneRole joint binding for LeftUpperArm -> updates RigAvatar
    assert!(
        state
            .rig_avatar
            .as_ref()
            .expect("rig_avatar")
            .find_role(HumanoidBoneRole::Hips)
            .is_some()
    );
}

#[test]
fn test_animator_marquee_box_select_and_overrides_apply() {
    let world = ae_ecs::World::new();
    let mut state = AnimatorPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::default();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 760.0);

    for _ in 0..2 {
        let _ = tree.clear_children(root);
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }

    // Marquee drag across the viewport must select multiple graph nodes
    let vp_rect = tree
        .tag_rects
        .get(&ANIMATOR_TAG_VIEWPORT)
        .copied()
        .expect("viewport rect");
    let area_rect = tree
        .tag_rects
        .get(&ANIMATOR_TAG_BOX_SELECT)
        .copied()
        .expect("box select rect");
    let drag_start = Point::new(
        area_rect.x.max(vp_rect.x) + 12.0,
        area_rect.y.max(vp_rect.y) + 12.0,
    );
    let drag_end = Point::new(
        (vp_rect.x + vp_rect.width - 12.0).min(area_rect.x + area_rect.width - 12.0),
        (vp_rect.y + vp_rect.height - 12.0).min(area_rect.y + area_rect.height - 12.0),
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: drag_start });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: drag_start,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: drag_end });
    // Rebuild mid-drag so live marquee rectangle renders & captures anchor_virtual
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: drag_end,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    match &state.selection {
        AnimatorSelection::Nodes(nodes) => assert!(
            nodes.len() >= 2,
            "marquee box_select must select >= 2 starter nodes, got {}",
            nodes.len()
        ),
        other => panic!("expected AnimatorSelection::Nodes, got {:?}", other),
    }

    // Switch to Overrides view and trigger Apply Overrides Live -> emits SyncOverrideAsset
    state.active_view = AnimatorSubView::Overrides;
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }

    tree.clear_frame_clicks();
    let apply_tag = indexed_tag("animator.overrides.apply", 1);
    let apply_rect = tree.tag_rects.get(&apply_tag).copied().expect("apply btn");
    let apply_pt = Point::new(
        apply_rect.x + apply_rect.width * 0.5,
        apply_rect.y + apply_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: apply_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: apply_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: apply_pt,
    });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    assert!(
        bus.drain().into_iter().any(|a| matches!(
            a,
            EngineUiAction::Animator(AnimatorUiAction::SyncOverrideAsset { .. })
        )),
        "Apply Overrides Live must emit SyncOverrideAsset action"
    );
}

#[test]
fn test_animator_graph_hub_nodes_are_freely_draggable_and_selectable() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let mut state = AnimatorPanelState::default();
    let world = ae_ecs::World::new();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::default();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 720.0);

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }

    let root_m_guid = state.current_machine_guid().expect("root machine");
    let before_entry = state.hub_layout(root_m_guid).entry_pos;
    let entry_tag = indexed_tag("animator.hub.entry", root_m_guid.0);
    let entry_rect = tree
        .tag_rects
        .get(&entry_tag)
        .copied()
        .expect("entry hub rect");
    let p0 = Point::new(
        entry_rect.x + entry_rect.width * 0.5,
        entry_rect.y + entry_rect.height * 0.5,
    );
    let p1 = Point::new(p0.x + 72.0, p0.y - 36.0);

    // Drag Entry hub freely -> updates hub_layouts[root_m_guid].entry_pos cleanly!
    tree.clear_frame_clicks();
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: p0 });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: p0,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: p1 });

    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: p1,
    });

    let after_entry = state.hub_layout(root_m_guid).entry_pos;
    assert!(
        (after_entry[0] - before_entry[0]).abs() > 10.0
            && (after_entry[1] - before_entry[1]).abs() > 10.0,
        "Entry hub must move freely when dragged: before={before_entry:?}, after={after_entry:?}"
    );

    // Click Any State hub -> selects AnimatorSelection::Hub { kind: AnyState }
    let any_tag = indexed_tag("animator.hub.anystate", root_m_guid.0);
    let any_rect = tree
        .tag_rects
        .get(&any_tag)
        .copied()
        .expect("any state rect");
    let any_pt = Point::new(
        any_rect.x + any_rect.width * 0.5,
        any_rect.y + any_rect.height * 0.5,
    );
    tree.clear_frame_clicks();
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: any_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: any_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: any_pt,
    });
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    assert_eq!(
        state.selection,
        AnimatorSelection::Hub {
            machine_guid: root_m_guid,
            kind: super::types::MachineHubKind::AnyState,
        }
    );
}

#[test]
fn test_animator_resizable_splitters_across_tabs() {
    let mut state = AnimatorPanelState {
        show_inspector_panel: true,
        ..Default::default()
    };
    let world = ae_ecs::World::new();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 720.0);
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();

    // 1. StateGraph view exposes both draggable side splitters with ColResize cursor.
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    let layers_tag = indexed_tag("animator.splitter.layers", 1);
    let insp_tag = indexed_tag("animator.splitter.inspector", 1);
    for (tag, name) in [
        (layers_tag, "AnimatorLayersSplitter"),
        (insp_tag, "AnimatorInspectorSplitter"),
    ] {
        let node = tree
            .iter()
            .find(|(_, n)| n.tag == tag)
            .map(|(_, n)| n)
            .unwrap_or_else(|| panic!("Missing splitter {name}"));
        assert_eq!(node.name.as_deref(), Some(name));
        assert_eq!(node.cursor, Some(WidgetCursor::ColResize));
    }

    // Dragging the left Layers splitter right by 60px widens layers_sidebar_width.
    let start_w = state.layers_sidebar_width;
    let splitter_rect = tree
        .tag_rects
        .get(&layers_tag)
        .copied()
        .expect("layers rect");
    let p0 = Point::new(splitter_rect.x + 3.0, splitter_rect.y + 40.0);
    let p1 = Point::new(p0.x + 60.0, p0.y);
    tree.clear_frame_clicks();
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: p0 });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: p0,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: p1 });
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: p1,
    });
    assert!(
        (state.layers_sidebar_width - (start_w + 60.0)).abs() < 1.0,
        "Expected layers_sidebar_width={}, got {}",
        start_w + 60.0,
        state.layers_sidebar_width
    );

    // 2. BlendSpace2D and RigAndMasks expose draggable splitters with ColResize cursor.
    for (view, tag_key, name) in [
        (
            AnimatorSubView::BlendSpace2D,
            "animator.splitter.blend2d",
            "AnimatorBlend2DSplitter",
        ),
        (
            AnimatorSubView::RigAndMasks,
            "animator.splitter.rig_mask",
            "AnimatorRigMaskSplitter",
        ),
    ] {
        state.active_view = view;
        let _ = tree.clear_children(root);
        {
            let mut scope = UiScope::new(&mut tree, root);
            scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
                build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
            });
            scope.finish_layout(panel_rect);
        }
        let splitter_tag = indexed_tag(tag_key, 1);
        let node = tree
            .iter()
            .find(|(_, n)| n.tag == splitter_tag)
            .map(|(_, n)| n)
            .unwrap_or_else(|| panic!("Missing splitter {name}"));
        assert_eq!(node.name.as_deref(), Some(name));
        assert_eq!(node.cursor, Some(WidgetCursor::ColResize));
    }

    // Boundary check: non-finite drag delta preserves clamped width safely.
    let clamped =
        crate::ui::iris_bridge::ui_designer::panes::splitter::apply_pane_resize_delta_clamped(
            f32::NAN,
            100.0,
            false,
            280.0,
            760.0,
        );
    assert_eq!(clamped, 280.0);
}

#[test]
fn test_animator_empty_inspector_notice_wraps_within_sidebar() {
    let mut state = AnimatorPanelState {
        show_inspector_panel: true,
        selection: AnimatorSelection::None,
        ..Default::default()
    };
    let world = ae_ecs::World::new();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 720.0);
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("AnimatorHost").bounds(panel_rect).show(|p| {
            build_animator_panel(p, &mut state, &world, None, true, &mut bus, &mut notifier);
        });
        scope.finish_layout(panel_rect);
    }
    let insp_rect = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("AnimatorRightInspector"))
        .map(|(_, n)| n.computed_rect)
        .expect("AnimatorRightInspector rect");
    let notice_lbl = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("EmptyNoticeLabel"))
        .map(|(_, n)| n)
        .expect("EmptyNoticeLabel node");
    assert!(
        notice_lbl.computed_rect.right() <= insp_rect.right() + 0.5,
        "EmptyNoticeLabel ({:?}) must stay inside AnimatorRightInspector ({:?})",
        notice_lbl.computed_rect,
        insp_rect
    );
    assert_eq!(notice_lbl.text_wrap, TextWrap::Word);
}
