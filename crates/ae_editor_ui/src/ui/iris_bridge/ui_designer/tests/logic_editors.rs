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
    // Cycle action kind preset (ToggleVisible -> PushScreen), Save/Open emit host actions.
    h.bus.drain();
    h.click_and_render(UI_DESIGNER_TAG_AG_CYCLE_ACTION_KIND, &world, &[ent]);
    assert_eq!(
        h.state.action_graph_editor.next_action_preset,
        ae_uidesign::UiNoCodeActionPreset::PushScreen
    );
    h.click_and_render(UI_DESIGNER_TAG_AG_ADD_ACTION, &world, &[ent]);
    assert_eq!(h.state.action_graph_editor.asset.rules[0].actions.len(), 2);
    h.click_and_render(UI_DESIGNER_TAG_AG_SAVE, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_AG_OPEN, &world, &[ent]);
    let ag_actions: Vec<_> = h.bus.drain().collect();
    assert!(ag_actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenSaveDialog(
            UiDesignerAssetKind::ActionGraph
        ))
    )));
    assert!(ag_actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenLoadDialog(
            UiDesignerAssetKind::ActionGraph
        ))
    )));

    // State Machine Compile emits host compile action and transition easing cycles cleanly.
    h.click_and_render(UI_DESIGNER_TAG_LOGIC_TAB_STATES, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_SM_TR_EASING, &world, &[ent]);
    assert_eq!(
        h.state.state_machine_editor.transitions[0].easing,
        ae_uidesign::UiEasing::CubicInOut
    );
    h.click_and_render(UI_DESIGNER_TAG_SM_COMPILE, &world, &[ent]);
    let sm_actions: Vec<_> = h.bus.drain().collect();
    assert!(sm_actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::CompileStateMachine)
    )));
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

    // Negative case: empty draft fields must not insert hardcoded placeholder bindings/locale keys.
    h.click_and_render(UI_DESIGNER_TAG_BIND_ADD, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_LOC_SET, &world, &[ent]);
    assert!(h.state.binding_editor.bindings.is_empty());
    assert!(h.state.theme_loc_editor.locale.entries.is_empty());

    // Editable draft inputs drive bindings and localization entries directly.
    h.designer.drafts.bind_view_model.set_text("InventoryVM");
    h.designer.drafts.bind_source_path.set_text("items.count");
    h.click_and_render(UI_DESIGNER_TAG_BIND_ADD, &world, &[ent]);
    assert_eq!(h.state.binding_editor.bindings.len(), 1);
    assert_eq!(h.state.binding_editor.bindings[0].view_model, "InventoryVM");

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

    h.designer.drafts.locale_key.set_text("hud.gold");
    h.designer.drafts.locale_value.set_text("Gold");
    h.click_and_render(UI_DESIGNER_TAG_LOC_SET, &world, &[ent]);
    assert_eq!(
        h.state
            .theme_loc_editor
            .resolve_locale_pattern("hud.gold", ""),
        "Gold"
    );

    h.bus.drain();
    h.click_and_render(UI_DESIGNER_TAG_TOKENS_APPLY_WORLD, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_THEME_SAVE, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_LOC_LOAD, &world, &[ent]);
    let actions: Vec<_> = h.bus.drain().collect();
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::ApplyTokensToWorld)
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenSaveDialog(
            UiDesignerAssetKind::Theme
        ))
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenLoadDialog(
            UiDesignerAssetKind::Locale
        ))
    )));

    // Locale exchange buttons emit typed CSV/PO/XLIFF dialog actions.
    h.click_and_render(UI_DESIGNER_TAG_LOC_EXP_CSV, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_LOC_IMP_PO, &world, &[ent]);
    h.click_and_render(UI_DESIGNER_TAG_LOC_EXP_XLIFF, &world, &[ent]);
    let loc_actions: Vec<_> = h.bus.drain().collect();
    assert!(loc_actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(
            UiDesignerHostAction::LocaleExchangeExportDialog(ae_assets::LocaleExchangeFormat::Csv)
        )
    )));
    assert!(loc_actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(
            UiDesignerHostAction::LocaleExchangeImportDialog(ae_assets::LocaleExchangeFormat::Po)
        )
    )));
    assert!(loc_actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(
            UiDesignerHostAction::LocaleExchangeExportDialog(
                ae_assets::LocaleExchangeFormat::Xliff
            )
        )
    )));
}

#[test]
fn test_mock_vm_crud_and_template_override_commit() {
    let mut world = ae_ecs::World::new();
    let mut h = DesignerTestHarness::new();
    let tpl_guid = h.state.template_catalog.entries[0].asset.asset_guid;
    let ent = world.spawn((
        UiElement::default(),
        ae_plugin_api::UiText::new("player.name", 14.0),
        ae_plugin_api::UiPrefabInstanceLink::new(tpl_guid),
    ));

    h.click_and_render(UI_DESIGNER_TAG_AUDIT_TOGGLE_BTN, &world, &[ent]);
    h.designer.drafts.mock_key.set_text("player.name");
    h.designer.drafts.mock_value.set_text("Ada");
    h.click_and_render(UI_DESIGNER_TAG_MOCK_SET_BTN, &world, &[ent]);
    assert_eq!(
        h.state
            .mock_vm
            .values
            .get("player.name")
            .map(String::as_str),
        Some("Ada")
    );

    h.click_and_render(UI_DESIGNER_TAG_MOCK_VM_BTN, &world, &[ent]);
    assert!(h.state.mock_vm.enabled);
    assert_eq!(
        h.state.mock_vm.resolve_text("player.name", "fallback"),
        "Ada"
    );

    // Apply template override and verify undoable CommitComponentModify is emitted.
    h.bus.drain();
    h.designer.drafts.override_prop_name.set_text("text");
    h.designer.drafts.override_prop_value.set_text("Custom");
    h.click_and_render(UI_DESIGNER_TAG_OV_APPLY_BTN, &world, &[ent]);
    let ov_actions: Vec<_> = h.bus.drain().collect();
    assert!(ov_actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::CommitComponentModify(e, "UiPrefabInstanceLink", _, _)
            if *e == ent
    )));

    // Delete mock entry cleanly.
    h.click_and_render(make_mock_del_tag(0), &world, &[ent]);
    assert!(h.state.mock_vm.values.is_empty());
}

#[test]
fn test_canvas_substitutes_mock_vm_for_bound_and_keyed_text() {
    let mut world = ae_ecs::World::new();
    let ent_keyed = world.spawn((
        UiElement::default(),
        ae_plugin_api::UiText::new("player.name", 14.0),
    ));
    let ent_bound = world.spawn((UiElement::default(), ae_plugin_api::UiText::new("0", 14.0)));
    let mut h = DesignerTestHarness::new();
    h.state.mock_vm.enabled = true;
    h.state.mock_vm.set_value("player.name", "Ada");
    h.state.mock_vm.set_value("player.score", "9001");
    h.state
        .binding_editor
        .add_binding(
            "HudVM",
            "player.score",
            UiBindingMode::OneWay,
            ae_uidesign::UiBindingTarget::WidgetProperty {
                entity: ent_bound,
                widget_type: "UiText".to_string(),
                property: "text".to_string(),
            },
            UiConverterPreset::None,
        )
        .expect("valid binding path");

    h.click_and_render(0, &world, &[ent_keyed, ent_bound]);
    let board_id = h
        .tree
        .find_node_by_name("UiDesignerCanvasSurface")
        .expect("canvas surface");
    let texts: Vec<String> = h
        .tree
        .get(board_id)
        .expect("board node")
        .children
        .iter()
        .filter_map(|&cid| h.tree.get(cid))
        .filter(|node| node.name.as_deref() == Some("PanZoomVirtualText"))
        .map(|node| node.text.clone().unwrap_or_default())
        .collect();
    assert!(texts.iter().any(|t| t == "Ada"), "texts={texts:?}");
    assert!(texts.iter().any(|t| t == "9001"), "texts={texts:?}");
}

#[test]
fn test_state_machine_node_drag_preserves_origin_without_exponential_drift() {
    let mut graph = ae_uidesign::UiStateMachineGraph::default();
    let initial = graph.nodes[0].position;
    graph.with_graph_viewport_mut(|_, _, mut body| {
        assert!(body.drag_node(0, [20.0, 10.0]));
        assert!(body.drag_node(0, [30.0, 15.0]));
        body.end_drag();
    });
    assert_eq!(
        graph.nodes[0].position,
        [initial[0] + 30.0, initial[1] + 15.0]
    );
    assert_eq!(graph.selected_node_idx, Some(0));
    assert!(graph.node_drag_origin.is_none());

    // Negative case: NaN drag delta must be rejected safely.
    graph.with_graph_viewport_mut(|_, _, mut body| {
        assert!(!body.drag_node(0, [f32::NAN, 5.0]));
    });
    assert_eq!(
        graph.nodes[0].position,
        [initial[0] + 30.0, initial[1] + 15.0]
    );
}
