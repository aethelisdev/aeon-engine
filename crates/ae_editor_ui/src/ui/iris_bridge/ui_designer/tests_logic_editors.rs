// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI integration tests for the declarative State Machine and `.aeuiaction` rule graph editors.

use super::tests_timeline::DesignerTestHarness;
use super::*;
use ae_plugin_api::{EntityGuid, UiElement};
use ae_uidesign::{UiActionTrigger, UiLogicEditorTab};

#[test]
fn test_logic_editors_toggle_tabs_mutate_states_and_action_rules() {
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((UiElement::default(), EntityGuid(0xBEEF_4242)));
    let mut h = DesignerTestHarness::new();

    // Open Logic pane on default StateMachine tab.
    h.click_and_render(UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN, &world, &[ent]);
    assert!(h.state.show_logic_pane);
    assert_eq!(h.state.active_logic_tab, UiLogicEditorTab::StateMachine);
    assert_eq!(h.state.state_machine_editor.nodes.len(), 4);

    // + State appends a new node and graph still compiles cleanly.
    h.click_and_render(UI_DESIGNER_TAG_SM_ADD_NODE, &world, &[ent]);
    assert_eq!(h.state.state_machine_editor.nodes.len(), 5);
    assert!(h.state.state_machine_editor.compile().is_ok());

    // Switch to Actions tab, add a rule bound to entity GUID, cycle trigger, and compile JSON.
    h.click_and_render(UI_DESIGNER_TAG_LOGIC_TAB_ACTIONS, &world, &[ent]);
    assert_eq!(h.state.active_logic_tab, UiLogicEditorTab::ActionGraph);

    h.click_and_render(UI_DESIGNER_TAG_AG_ADD_RULE, &world, &[ent]);
    assert_eq!(h.state.action_graph_editor.asset.rules.len(), 1);
    assert_eq!(
        h.state.action_graph_editor.asset.rules[0].source_guid,
        Some(EntityGuid(0xBEEF_4242))
    );

    h.click_and_render(UI_DESIGNER_TAG_AG_CYCLE_TRIGGER, &world, &[ent]);
    assert_eq!(
        h.state.action_graph_editor.asset.rules[0].trigger,
        UiActionTrigger::HoverEnter
    );
    assert!(h.state.action_graph_editor.compile_json().is_ok());
}
