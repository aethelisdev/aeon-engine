// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless unit tests for [`UiTemplateCatalogState`] variant matrices and
//! [`UiFlowPrototypeState`] in-editor Screen Flow prototyping.

use crate::preview::flow_prototype::{UiFlowPrototypeState, flow_outcome_label, nav_mode_label};
use crate::preview::template_catalog::UiTemplateCatalogState;
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_flow::action_graph::{UiActionGraphAsset, UiActionRule, UiActionTrigger, UiNoCodeAction};
use ae_ui_flow::screen_flow::{UiFlowNavMode, UiFlowOpOutcome};
use ae_ui_reactive::template::{UiExposedPropValue, UiTemplateError};

#[test]
fn test_template_catalog_variant_matrix_and_validation() {
    let mut catalog = UiTemplateCatalogState::default_seeded();
    let entry = catalog.selected().expect("seeded template");
    assert_eq!(entry.asset.name, "PrimaryButton");

    // 3 Sizes x 3 States = 9 Cartesian matrix combinations.
    let matrix = entry.variant_matrix_combinations();
    assert_eq!(matrix.len(), 9);

    // Default Medium / Normal preview resolves font_size == 14.0 and label == "Play".
    let default_prev = entry.resolve_preview().expect("default preview");
    let root_guid = entry.asset.root_node_guid;
    let default_node = default_prev.nodes.get(&root_guid).expect("root node");
    assert_eq!(
        default_node
            .components
            .get("UiText")
            .and_then(|c| c.get("font_size")),
        Some(&UiPropertyValue::Float(14.0))
    );

    // Switching to Large + Disabled applies both variant rules cleanly.
    catalog.select_variant("Size", "Large").expect("Large ok");
    catalog
        .select_variant("State", "Disabled")
        .expect("Disabled ok");
    catalog
        .selected_mut()
        .expect("entry")
        .set_exposed_value("label", UiExposedPropValue::Text("Locked".to_string()))
        .expect("label override ok");

    let updated = catalog
        .selected()
        .expect("entry")
        .resolve_preview()
        .expect("ok");
    let updated_node = updated.nodes.get(&root_guid).expect("root node");
    assert_eq!(
        updated_node
            .components
            .get("UiText")
            .and_then(|c| c.get("font_size")),
        Some(&UiPropertyValue::Float(18.0))
    );
    assert_eq!(
        updated_node
            .components
            .get("UiText")
            .and_then(|c| c.get("text")),
        Some(&UiPropertyValue::Text("Locked".to_string()))
    );

    // Negative cases: unknown variant axis/option and wrong exposed prop kind rejected safely.
    assert!(matches!(
        catalog.select_variant("Size", "Gigantic"),
        Err(UiTemplateError::InvalidVariantSelection { .. })
    ));
    assert!(matches!(
        catalog
            .selected_mut()
            .expect("entry")
            .set_exposed_value("label", UiExposedPropValue::Bool(false)),
        Err(UiTemplateError::ExposedPropKindMismatch { .. })
    ));
}

#[test]
fn test_flow_prototype_push_replace_pop_without_play_mode() {
    let mut proto = UiFlowPrototypeState::default();
    assert!(!proto.active);
    assert!(proto.stack_screen_ids().is_empty());

    // Enter preview mode: root main_menu becomes active immediately.
    proto.enter().expect("enter flow prototype");
    assert!(proto.active);
    assert_eq!(proto.current_screen(), Some("main_menu"));
    assert_eq!(proto.stack_screen_ids(), vec!["main_menu"]);
    assert_eq!(proto.available_routes().len(), 1);
    assert_eq!(nav_mode_label(UiFlowNavMode::Push), "Push");

    // Root disallows back navigation.
    assert_eq!(proto.back(true), UiFlowOpOutcome::RejectedBackDisallowed);
    assert_eq!(
        flow_outcome_label(UiFlowOpOutcome::RejectedBackDisallowed),
        "Rejected (Back Disallowed)"
    );

    // Push main_menu -> settings.
    assert_eq!(
        proto.trigger_route("open_settings", true),
        UiFlowOpOutcome::Executed
    );
    assert_eq!(proto.stack_screen_ids(), vec!["main_menu", "settings"]);

    // Replace settings -> confirm_reset.
    assert_eq!(
        proto.trigger_route("switch_to_confirm", true),
        UiFlowOpOutcome::Executed
    );
    assert_eq!(proto.stack_screen_ids(), vec!["main_menu", "confirm_reset"]);

    // Pop confirm_reset -> main_menu.
    assert_eq!(
        proto.trigger_route("close", true),
        UiFlowOpOutcome::Executed
    );
    assert_eq!(proto.stack_screen_ids(), vec!["main_menu"]);

    // Unknown trigger rejected cleanly without corrupting stack.
    assert_eq!(
        proto.trigger_route("does_not_exist", true),
        UiFlowOpOutcome::RejectedUnknownScreen
    );
    assert_eq!(proto.stack_screen_ids(), vec!["main_menu"]);

    // Reset and exit clear transient state cleanly.
    proto.reset().expect("reset");
    assert_eq!(proto.current_screen(), Some("main_menu"));
    proto.exit();
    assert!(!proto.active);
    assert!(proto.stack_screen_ids().is_empty());
}

#[test]
fn prototype_runner_executes_action_graph_without_play_mode() {
    let mut proto = UiFlowPrototypeState::default();
    let mut graph = UiActionGraphAsset::new("ProtoActions");
    graph.add_rule(UiActionRule {
        id: "open_settings_rule".to_string(),
        enabled: true,
        source_guid: None,
        trigger: UiActionTrigger::Click,
        actions: vec![
            UiNoCodeAction::PushScreen {
                screen_id: "settings".to_string(),
                transition: None,
            },
            UiNoCodeAction::PlayAudio {
                asset_guid: None,
                cue: "ui.open".to_string(),
                volume: 1.0,
            },
        ],
    });
    graph.add_rule(UiActionRule {
        id: "disabled_pop".to_string(),
        enabled: false,
        source_guid: None,
        trigger: UiActionTrigger::Click,
        actions: vec![UiNoCodeAction::PopScreen { transition: None }],
    });

    // Inactive prototype ignores action graph cleanly.
    assert_eq!(
        proto.fire_action_graph(&graph, &UiActionTrigger::Click, None, true),
        0
    );

    proto.enter().expect("enter prototype");
    assert_eq!(
        proto.fire_action_graph(&graph, &UiActionTrigger::Click, None, true),
        2
    );
    assert_eq!(proto.current_screen(), Some("settings"));
    assert_eq!(proto.action_log.len(), 2);
}
