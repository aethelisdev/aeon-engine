// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI integration tests for the declarative State Machine and `.aeuiaction` rule graph editors.

use super::super::*;
use super::timeline::DesignerTestHarness;
use ae_plugin_api::{EntityGuid, UiElement};
use ae_uidesign::{
    UiActionTrigger, UiBindingMode, UiConverterPreset, UiLogicEditorTab, UiThemeMode,
};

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

#[test]
fn test_data_tokens_tab_adds_binding_cycles_mode_converter_theme_and_locale() {
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((UiElement::default(), EntityGuid(0x7777)));
    let mut h = DesignerTestHarness::new();
    let initial_rev = h.state.theme_loc_editor.dirty_revision;

    h.click_and_render(UI_DESIGNER_TAG_LOGIC_TOGGLE_BTN, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_LOGIC_TAB_DATA, &world, &[ent]);
    assert_eq!(h.state.active_logic_tab, UiLogicEditorTab::DataAndTokens);

    h.click_and_render(UI_DESIGNER_TAG_BIND_ADD, &world, &[ent]);
    assert_eq!(h.state.binding_editor.bindings.len(), 1);

    h.click_and_render(UI_DESIGNER_TAG_BIND_MODE, &world, &[ent]);
    assert_eq!(
        h.state.binding_editor.bindings[0].mode,
        UiBindingMode::TwoWay
    );

    h.click_and_render(UI_DESIGNER_TAG_BIND_CONV, &world, &[ent]);
    assert_eq!(
        UiConverterPreset::from_chain(&h.state.binding_editor.bindings[0].converters),
        UiConverterPreset::NegateBool
    );

    h.click_and_render(UI_DESIGNER_TAG_THEME_CYCLE, &world, &[ent]);
    assert_eq!(h.state.theme_loc_editor.theme.mode, UiThemeMode::Light);
    assert!(h.state.theme_loc_editor.dirty_revision > initial_rev);

    h.click_and_render(UI_DESIGNER_TAG_LOC_ADD_SAMPLE, &world, &[ent]);
    assert_eq!(
        h.state
            .theme_loc_editor
            .resolve_locale_pattern("menu.title", ""),
        "Title"
    );
}
