// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless unit tests for [`UiStateMachineGraph`] compilation and [`UiActionGraphEditorState`]
//! rule authoring, validation, and `.aeuiaction` JSON round-trip serialization.

use crate::editors::action_graph_editor::{
    UiActionGraphEditorState, UiActionTriggerPreset, action_primary_text,
    default_toggle_visible_action,
};
use crate::editors::state_machine_editor::{
    STATE_NODE_SIZE, UiStateMachineError, UiStateMachineGraph, pick_transition_at,
};
use ae_plugin_api::EntityGuid;
use ae_ui_flow::action_graph::{UiActionTrigger, UiNoCodeAction};
use ae_ui_reactive::animation::{UiEasing, UiStateSnapshot, UiVisualState};

#[test]
fn test_state_machine_graph_edits_prune_dangling_edges_and_compile_to_runtime() {
    let mut graph = UiStateMachineGraph::default();
    let focused_idx = graph
        .add_node(
            UiVisualState::Focused,
            UiStateSnapshot {
                scale: [1.08, 1.08],
                ..UiStateSnapshot::default()
            },
            [360.0, 140.0],
        )
        .expect("add Focused node");
    assert_eq!(focused_idx, 4);

    // Duplicate state and non-finite snapshot must be rejected safely.
    assert!(matches!(
        graph.add_node(
            UiVisualState::Focused,
            UiStateSnapshot::default(),
            [0.0, 0.0]
        ),
        Err(UiStateMachineError::DuplicateState(_))
    ));
    assert!(matches!(
        graph.add_node(
            UiVisualState::Selected,
            UiStateSnapshot {
                alpha: f32::NAN,
                ..UiStateSnapshot::default()
            },
            [0.0, 0.0]
        ),
        Err(UiStateMachineError::NonFiniteSnapshot)
    ));

    // Add valid transition edge and verify negative/NaN durations are rejected.
    let tr_idx = graph
        .add_transition(
            Some(UiVisualState::Normal),
            UiVisualState::Focused,
            0.2,
            UiEasing::Linear,
        )
        .expect("add transition");
    assert!(matches!(
        graph.set_transition_duration(tr_idx, -0.5),
        Err(UiStateMachineError::InvalidDuration)
    ));
    assert!(matches!(
        graph.set_transition_duration(tr_idx, f32::INFINITY),
        Err(UiStateMachineError::InvalidDuration)
    ));

    // Compile live runtime UiStateMachine and verify transition converges cleanly.
    let mut machine = graph.compile().expect("compile valid state machine");
    assert!(machine.transition_to(UiVisualState::Focused, false));
    let settled = machine.step(0.25, false);
    assert!((settled.scale[0] - 1.08).abs() < 1e-4);

    // Removing a node prunes all dangling transitions targeting or leaving it.
    assert!(graph.remove_node(focused_idx));
    assert!(
        graph
            .transitions
            .iter()
            .all(|t| t.to != UiVisualState::Focused && t.from != Some(UiVisualState::Focused))
    );
    assert!(graph.compile().is_ok());

    // Removing Normal must fail compile with MissingNormalState.
    let normal_idx = graph
        .nodes
        .iter()
        .position(|n| n.state == UiVisualState::Normal)
        .expect("normal exists");
    assert!(graph.remove_node(normal_idx));
    assert!(matches!(
        graph.compile(),
        Err(UiStateMachineError::MissingNormalState)
    ));
}

#[test]
fn test_action_graph_editor_round_trips_and_rejects_invalid_rules() {
    let mut editor = UiActionGraphEditorState::default();
    let guid = EntityGuid(0xABCD_1234);

    let r0 = editor.add_rule(
        Some(guid),
        UiActionTriggerPreset::Click.to_trigger(),
        UiNoCodeAction::PlayAudio {
            asset_guid: None,
            cue: "ui.confirm".to_string(),
            volume: 0.8,
        },
    );
    assert_eq!(r0, 0);
    assert!(editor.add_action_to_rule(r0, default_toggle_visible_action(Some(guid))));
    assert!(editor.cycle_rule_trigger(r0) == Some(UiActionTrigger::HoverEnter));

    // Valid rule graph compiles cleanly into .aeuiaction JSON and reloads losslessly.
    let json = editor.compile_json().expect("compile valid .aeuiaction");
    let mut reloaded = UiActionGraphEditorState::default();
    reloaded.load_json(&json).expect("reload valid .aeuiaction");
    assert_eq!(reloaded.asset.rules.len(), 1);
    assert_eq!(reloaded.asset.rules[0].source_guid, Some(guid));
    assert_eq!(reloaded.asset.rules[0].trigger, UiActionTrigger::HoverEnter);
    assert_eq!(reloaded.asset.rules[0].actions.len(), 2);

    // Invalid scalar (NaN volume) fails validation and blocks compilation.
    assert!(editor.add_action_to_rule(
        r0,
        UiNoCodeAction::PlayAudio {
            asset_guid: None,
            cue: "ui.bad".to_string(),
            volume: f32::NAN,
        }
    ));
    assert!(editor.validate().is_err());
    assert!(editor.compile_json().is_err());

    // Malformed JSON fails without overwriting existing valid reloaded state.
    assert!(reloaded.load_json("{ broken").is_err());
    assert_eq!(reloaded.asset.rules.len(), 1);
}

#[test]
fn state_machine_persistence_and_edge_picking() {
    let graph = UiStateMachineGraph::default();
    let json = graph.to_json().expect("serialize valid state machine");
    let mut loaded = UiStateMachineGraph::default();
    loaded.nodes.clear();
    loaded.load_json(&json).expect("reload state machine");
    assert_eq!(loaded.nodes.len(), graph.nodes.len());
    assert_eq!(loaded.transitions.len(), graph.transitions.len());

    // Malformed JSON preserves existing graph.
    assert!(loaded.load_json("{ not valid").is_err());
    assert_eq!(loaded.nodes.len(), graph.nodes.len());

    // Midpoint of first transition hits index 0; NaN and distant clicks return None.
    let src = [12.0_f32, 80.0];
    let dst = [
        loaded.nodes[1].position[0] + STATE_NODE_SIZE[0] * 0.5,
        loaded.nodes[1].position[1] + STATE_NODE_SIZE[1] * 0.5,
    ];
    let mid = [(src[0] + dst[0]) * 0.5, (src[1] + dst[1]) * 0.5];
    assert_eq!(
        pick_transition_at(&loaded.nodes, &loaded.transitions, mid, 8.0),
        Some(0)
    );
    assert!(pick_transition_at(&loaded.nodes, &loaded.transitions, [f32::NAN, 0.0], 8.0).is_none());
    assert!(pick_transition_at(&loaded.nodes, &loaded.transitions, [900.0, 900.0], 8.0).is_none());
}

#[test]
fn action_graph_edits_payload_and_removes_single_action() {
    let mut editor = UiActionGraphEditorState::default();
    let r0 = editor.add_rule(
        None,
        UiActionTriggerPreset::Click.to_trigger(),
        UiNoCodeAction::PlayAudio {
            asset_guid: None,
            cue: "ui.click".to_string(),
            volume: 1.0,
        },
    );
    assert!(editor.set_selected_action_text("ui.hover"));
    assert!(editor.set_selected_action_scalar(1.5));
    assert!(!editor.set_selected_action_scalar(f32::NAN));
    assert_eq!(
        action_primary_text(editor.selected_action().expect("action")),
        Some("ui.hover")
    );
    assert!(editor.add_action_to_rule(r0, default_toggle_visible_action(None)));
    assert!(editor.toggle_selected_action_flag());
    assert!(editor.remove_action_from_rule(r0, 1));
    assert_eq!(editor.asset.rules[r0].actions.len(), 1);
    assert_eq!(editor.selected_action_idx, Some(0));
}

#[test]
fn sm_source_selector_and_action_graph_triggers_vm_value_editing() {
    // State machine edge source cycles Any -> node 0 -> ... and clears if node removed.
    let mut sm = UiStateMachineGraph::default();
    assert_eq!(sm.edge_from_label(), "Any");
    assert_eq!(sm.cycle_edge_from_node(), Some(0));
    assert_eq!(sm.edge_from_label(), "Normal");
    let last_idx = sm.nodes.len() - 1;
    sm.edge_from_node_idx = Some(last_idx);
    assert!(sm.remove_node(last_idx));
    assert_eq!(sm.edge_from_node_idx, None);

    // ActionGraph trigger presets cover ValueChanged, ScreenEntered, and Custom.
    assert_eq!(
        UiActionTriggerPreset::from_trigger(&UiActionTriggerPreset::ValueChanged.to_trigger()),
        UiActionTriggerPreset::ValueChanged
    );
    assert_eq!(
        UiActionTriggerPreset::from_trigger(&UiActionTriggerPreset::ScreenEntered.to_trigger()),
        UiActionTriggerPreset::ScreenEntered
    );
    assert_eq!(
        UiActionTriggerPreset::from_trigger(&UiActionTriggerPreset::Custom.to_trigger()),
        UiActionTriggerPreset::Custom
    );

    // SetViewModelProp supports property_path edits and non-bool literal values.
    use crate::{UiNoCodeActionPreset, action_param_summary};
    let mut ag = UiActionGraphEditorState::default();
    ag.add_rule(
        None,
        UiActionTriggerPreset::ValueChanged.to_trigger(),
        UiNoCodeActionPreset::SetViewModelProp.build_default(None),
    );
    assert!(ag.set_selected_action_property_path("hud.score"));
    assert!(!ag.set_selected_action_property_path("   "));
    assert!(ag.set_selected_action_vm_value_text("42"));
    assert!(action_param_summary(ag.selected_action().expect("action")).contains("hud.score = 42"));
    assert!(ag.set_selected_action_vm_value_text("1.25"));
    assert!(
        action_param_summary(ag.selected_action().expect("action")).contains("hud.score = 1.25")
    );
    assert!(ag.set_selected_action_vm_value_text("Ready"));
    assert!(
        action_param_summary(ag.selected_action().expect("action"))
            .contains("hud.score = \"Ready\"")
    );
    assert!(!ag.set_selected_action_vm_value_text("  "));
}
