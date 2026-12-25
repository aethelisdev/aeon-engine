// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end integration test driving `ae-ui-flow::UiScreenFlowController` alongside
//! `ae-ui-test::UiTestDriver` (kept in `ae_ui` to preserve the strict headless crate DAG).

use ae_plugin_api::{UiAnchor, UiCanvas, UiElement, UiText};
use ae_ui::core::MonospaceMockTextMeasurer;
use ae_ui::flow::{
    TransitionInputPolicy, UiFlowAsset, UiFlowNavMode, UiFlowOpOutcome, UiFlowRoute,
    UiFlowTransitionSpec, UiLayerKind, UiScreenDescriptor, UiScreenFlowController,
};
use ae_ui::reactive::animation::UiEasing;
use ae_ui_test::UiTestDriver;

#[test]
fn screen_flow_controller_drives_driver_layout_stack_transitions() {
    let measurer = MonospaceMockTextMeasurer::default();
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let canvas = driver.spawn_canvas(UiCanvas::default());
    let menu_btn = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [160.0, 48.0]),
    );
    let _ = driver
        .world_mut()
        .insert(menu_btn, (UiText::new("Start", 16.0),));

    let mut asset = UiFlowAsset::new(
        "main_menu",
        vec![
            UiScreenDescriptor::new("main_menu", UiLayerKind::Menu),
            UiScreenDescriptor::new("settings", UiLayerKind::Modal),
            UiScreenDescriptor::new("audio", UiLayerKind::Modal),
        ],
        vec![
            UiFlowRoute {
                from_screen: "main_menu".to_string(),
                trigger: "open_settings".to_string(),
                to_screen: "settings".to_string(),
                mode: UiFlowNavMode::Push,
                transition: None,
            },
            UiFlowRoute {
                from_screen: "settings".to_string(),
                trigger: "open_audio".to_string(),
                to_screen: "audio".to_string(),
                mode: UiFlowNavMode::Replace,
                transition: None,
            },
        ],
    );
    asset.default_transition = UiFlowTransitionSpec {
        duration_sec: 0.0,
        easing: UiEasing::Linear,
        input_policy: TransitionInputPolicy::BlockDuringTransition,
    };

    let mut flow = UiScreenFlowController::from_asset(asset).expect("valid flow asset");
    assert_eq!(flow.current_screen(), Some("main_menu"));

    assert_eq!(
        flow.trigger_route("open_settings"),
        UiFlowOpOutcome::Executed
    );
    assert_eq!(flow.current_screen(), Some("settings"));
    assert_eq!(flow.stack().len(), 2);

    assert_eq!(flow.trigger_route("open_audio"), UiFlowOpOutcome::Executed);
    assert_eq!(flow.current_screen(), Some("audio"));
    assert_eq!(flow.stack().len(), 2);

    assert_eq!(flow.back(None), UiFlowOpOutcome::Executed);
    assert_eq!(flow.current_screen(), Some("main_menu"));
    assert_eq!(flow.stack().len(), 1);

    // Negative cases: popping root screen and triggering unknown route are safely rejected.
    assert_eq!(flow.pop(None), UiFlowOpOutcome::RejectedRootPop);
    assert_eq!(
        flow.trigger_route("missing_route"),
        UiFlowOpOutcome::RejectedUnknownScreen
    );
    assert_eq!(flow.current_screen(), Some("main_menu"));

    driver.step_layout(canvas, &measurer);
    assert_eq!(driver.click_at([40.0, 40.0]), Some(menu_btn));
}
