// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{LocalPlayerId, UiFocusChangeReason, UiFocusManager, UiLayerKind, UiLayerStack};
use ae_plugin_api::{UiAnchor, UiButton, UiCanvas, UiElement};
use ae_ui_core::traits::MonospaceMockTextMeasurer;
use ae_ui_test::test_driver::UiTestDriver;

#[test]
fn per_player_focus_isolates_local_players_and_enforces_modal_trap() {
    let mut driver = UiTestDriver::new(1280.0, 720.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let hud_btn = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(0),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [140.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert_one(hud_btn, UiButton::new("HUD"));

    let p2_btn = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(1),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [680.0, 20.0], [140.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert_one(p2_btn, UiButton::new("P2"));

    let modal_root = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [100.0, 100.0], [300.0, 200.0])
        },
    );
    let modal_ok = driver.spawn_element(
        modal_root,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(0),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [100.0, 36.0])
        },
    );
    let _ = driver.world_mut().insert_one(modal_ok, UiButton::new("OK"));

    let layout = driver.step_layout(canvas, &measurer).clone();
    let p1 = LocalPlayerId(0);
    let p2 = LocalPlayerId(1);
    let mut stack = UiLayerStack::new();
    let mut focus = UiFocusManager::new();

    focus.set_focus(p1, Some(hud_btn), driver.world(), &layout, &stack);
    focus.set_focus(p2, Some(p2_btn), driver.world(), &layout, &stack);
    assert_eq!(focus.focused_entity(p1), Some(hud_btn));
    assert_eq!(focus.focused_entity(p2), Some(p2_btn));

    // Player 1 opens a per-player Modal with dismiss_on_outside_click = true.
    let modal_id = stack.push_layer(UiLayerKind::Modal, modal_root, Some(p1), 0, true);
    let trapped = focus.enter_modal_trap(p1, modal_root, driver.world(), &layout);
    assert_eq!(trapped, Some(modal_ok));

    // Trying to focus HUD button outside Player 1's modal trap is refused, while Player 2 is unaffected.
    focus.set_focus(p1, Some(hud_btn), driver.world(), &layout, &stack);
    assert_eq!(focus.focused_entity(p1), Some(modal_ok));
    assert_eq!(focus.focused_entity(p2), Some(p2_btn));

    // Clicking outside modal_root dismisses Player 1's modal and restores HUD button focus.
    let dismissed = stack.dismiss_outside_clicked_layers(driver.world(), p1, Some(hud_btn));
    assert_eq!(dismissed.len(), 1);
    assert_eq!(dismissed[0].layer_id, modal_id);

    let restored = focus.on_layer_closed(p1, modal_root, driver.world(), &layout, &stack);
    assert_eq!(restored, Some(hud_btn));
    assert_eq!(
        focus.player_state(p1).and_then(|s| s.last_reason),
        Some(UiFocusChangeReason::ModalRestored)
    );
}

#[test]
fn fallback_focus_recovers_nearest_neighbor_on_despawn_and_rejects_disabled_nodes() {
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let primary = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(0),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [50.0, 50.0], [80.0, 30.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert_one(primary, UiButton::new("Primary"));

    let disabled_closer = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(1),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [60.0, 90.0], [80.0, 30.0])
        },
    );
    let _ = driver.world_mut().insert_one(
        disabled_closer,
        UiButton {
            is_enabled: false,
            ..UiButton::new("Disabled")
        },
    );

    let near_valid = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(2),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [150.0, 50.0], [80.0, 30.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert_one(near_valid, UiButton::new("Near"));

    let far_valid = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(3),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [500.0, 400.0], [80.0, 30.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert_one(far_valid, UiButton::new("Far"));

    let layout = driver.step_layout(canvas, &measurer).clone();
    let p1 = LocalPlayerId(0);
    let stack = UiLayerStack::new();
    let mut focus = UiFocusManager::new();

    focus.set_focus(p1, Some(primary), driver.world(), &layout, &stack);
    assert_eq!(focus.focused_entity(p1), Some(primary));

    // Despawn primary and re-solve layout -> FallbackFocus skips disabled_closer and picks near_valid.
    let _ = driver.world_mut().despawn(primary);
    let layout2 = driver.step_layout(canvas, &measurer).clone();
    let recovered = focus.reconcile_focus_or_fallback(p1, driver.world(), &layout2, &stack);
    assert_eq!(recovered, Some(near_valid));
    assert_eq!(
        focus.player_state(p1).and_then(|s| s.last_reason),
        Some(UiFocusChangeReason::FallbackNearest)
    );

    // Explicitly focusing disabled button leaves current focus intact.
    let still_near = focus.set_focus(p1, Some(disabled_closer), driver.world(), &layout2, &stack);
    assert_eq!(still_near, Some(near_valid));
}
