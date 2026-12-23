// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exit-gate integration tests verifying 2-player split-screen viewport partitioning, device
//! ownership, pointer isolation, and per-player directional focus isolation (`U4.4a`).

use ae_plugin_api::{UiAnchor, UiButton, UiCanvas, UiElement};
use ae_ui_core::layout_solver::SafeAreaInsets;
use ae_ui_core::split_screen::{
    UiSplitScreenLayout, compute_split_screen_viewports, resolve_canvas_viewport,
};
use ae_ui_core::traits::MonospaceMockTextMeasurer;
use ae_ui_flow::layers::{LocalPlayerId, UiFocusManager, UiLayerStack};
use ae_ui_flow::navigation::{UiNavDirection, UiNavStepOutcome};
use ae_ui_flow::split_input::{UiInputDeviceId, UiPlayerInputRouter, UiPlayerNavContext};
use ae_ui_test::test_driver::UiTestDriver;

fn spawn_two_buttons(
    driver: &mut UiTestDriver,
    canvas: ae_ecs::Entity,
    prefix: &str,
) -> (ae_ecs::Entity, ae_ecs::Entity) {
    let top = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(0),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [180.0, 48.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert_one(top, UiButton::new(format!("{prefix}_top")));

    let bottom = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(1),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 100.0], [180.0, 48.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert_one(bottom, UiButton::new(format!("{prefix}_bottom")));
    (top, bottom)
}

#[test]
fn exit_gate_two_player_split_screen_focus_and_input_routing_isolation() {
    let screen = [1280.0, 720.0];
    let outer_safe = SafeAreaInsets {
        left: 24.0,
        top: 16.0,
        right: 24.0,
        bottom: 16.0,
    };
    let viewports =
        compute_split_screen_viewports(UiSplitScreenLayout::Horizontal2, screen, outer_safe);
    assert_eq!(viewports.len(), 2);

    let p0 = LocalPlayerId(0);
    let p1 = LocalPlayerId(1);
    let pad0 = UiInputDeviceId::Gamepad(0);
    let pad1 = UiInputDeviceId::Gamepad(1);
    let unbound_pad = UiInputDeviceId::Gamepad(9);

    let mut router = UiPlayerInputRouter::new();
    router.bind_gamepad(0, p0);
    router.bind_gamepad(1, p1);

    // Pointer isolation across the split seam at x = 640.
    let p0_hit = router
        .route_pointer_to_player(pad0, [100.0, 50.0], &viewports)
        .expect("P0 pointer inside left viewport must route");
    assert_eq!(p0_hit.player, p0);
    assert_eq!(p0_hit.local_pos, [100.0, 50.0]);
    assert!(
        router
            .route_pointer_to_player(pad0, [700.0, 50.0], &viewports)
            .is_none(),
        "P0 device must not click inside P1 viewport"
    );

    let p1_hit = router
        .route_pointer_to_player(pad1, [700.0, 50.0], &viewports)
        .expect("P1 pointer inside right viewport must route");
    assert_eq!(p1_hit.player, p1);
    assert_eq!(p1_hit.local_pos, [60.0, 50.0]);
    assert!(
        router
            .route_pointer_to_player(pad1, [300.0, 50.0], &viewports)
            .is_none(),
        "P1 device must not click inside P0 viewport"
    );
    assert!(
        router
            .route_pointer_to_player(unbound_pad, [100.0, 50.0], &viewports)
            .is_none(),
        "unbound device must be rejected"
    );

    // Two independent per-player canvases + one shared overlay canvas.
    let mut driver = UiTestDriver::new(640.0, 720.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas_p0 = driver.spawn_canvas(UiCanvas {
        player_index: Some(0),
        ..UiCanvas::default()
    });
    let canvas_p1 = driver.spawn_canvas(UiCanvas {
        player_index: Some(1),
        ..UiCanvas::default()
    });
    let canvas_shared = driver.spawn_canvas(UiCanvas {
        player_index: None,
        ..UiCanvas::default()
    });
    let (p0_top, p0_bottom) = spawn_two_buttons(&mut driver, canvas_p0, "p0");
    let (p1_top, p1_bottom) = spawn_two_buttons(&mut driver, canvas_p1, "p1");
    let (shared_top, shared_bottom) = spawn_two_buttons(&mut driver, canvas_shared, "shared");

    let full_rect = ae_plugin_api::UiRect::new(0.0, 0.0, screen[0], screen[1]);
    let (_, p0_safe) = resolve_canvas_viewport(Some(0), &viewports, full_rect, outer_safe);
    let (_, p1_safe) = resolve_canvas_viewport(Some(1), &viewports, full_rect, outer_safe);
    assert_eq!(p0_safe.right, 0.0);
    assert_eq!(p1_safe.left, 0.0);

    let layout_p0 = driver.step_layout(canvas_p0, &measurer).clone();
    let layout_p1 = driver.step_layout(canvas_p1, &measurer).clone();
    let layout_shared = driver.step_layout(canvas_shared, &measurer).clone();

    let layers = UiLayerStack::new();
    let mut focus = UiFocusManager::new();
    assert_eq!(
        focus.set_focus(p0, Some(p0_top), driver.world(), &layout_p0, &layers),
        Some(p0_top)
    );
    assert_eq!(
        focus.set_focus(p1, Some(p1_top), driver.world(), &layout_p1, &layers),
        Some(p1_top)
    );

    // Cross-canvas dispatch must be blocked without mutating either player's focus.
    assert!(
        router
            .dispatch_nav_direction(
                pad0,
                canvas_p1,
                UiNavDirection::Down,
                UiPlayerNavContext {
                    world: driver.world(),
                    layout: &layout_p1,
                    layers: &layers,
                    focus: &mut focus,
                    virtual_list: None,
                },
            )
            .is_none()
    );
    assert_eq!(focus.focused_entity(p0), Some(p0_top));
    assert_eq!(focus.focused_entity(p1), Some(p1_top));

    // Unbound device and non-canvas entity must be rejected cleanly.
    assert!(
        router
            .dispatch_nav_direction(
                unbound_pad,
                canvas_p0,
                UiNavDirection::Down,
                UiPlayerNavContext {
                    world: driver.world(),
                    layout: &layout_p0,
                    layers: &layers,
                    focus: &mut focus,
                    virtual_list: None,
                },
            )
            .is_none()
    );
    assert!(
        router
            .dispatch_nav_direction(
                pad0,
                p0_top,
                UiNavDirection::Down,
                UiPlayerNavContext {
                    world: driver.world(),
                    layout: &layout_p0,
                    layers: &layers,
                    focus: &mut focus,
                    virtual_list: None,
                },
            )
            .is_none(),
        "entity without UiCanvas must be rejected instead of treated as shared canvas"
    );

    // Authorized P0 move advances only P0 focus.
    let outcome_p0 = router
        .dispatch_nav_direction(
            pad0,
            canvas_p0,
            UiNavDirection::Down,
            UiPlayerNavContext {
                world: driver.world(),
                layout: &layout_p0,
                layers: &layers,
                focus: &mut focus,
                virtual_list: None,
            },
        )
        .expect("P0 owns canvas_p0");
    assert_eq!(outcome_p0, UiNavStepOutcome::Moved(p0_bottom));
    assert_eq!(focus.focused_entity(p0), Some(p0_bottom));
    assert_eq!(focus.focused_entity(p1), Some(p1_top));

    // Authorized P1 move advances only P1 focus.
    let outcome_p1 = router
        .dispatch_nav_direction(
            pad1,
            canvas_p1,
            UiNavDirection::Down,
            UiPlayerNavContext {
                world: driver.world(),
                layout: &layout_p1,
                layers: &layers,
                focus: &mut focus,
                virtual_list: None,
            },
        )
        .expect("P1 owns canvas_p1");
    assert_eq!(outcome_p1, UiNavStepOutcome::Moved(p1_bottom));
    assert_eq!(focus.focused_entity(p0), Some(p0_bottom));
    assert_eq!(focus.focused_entity(p1), Some(p1_bottom));

    // Shared canvas (player_index == None) accepts bound devices.
    assert!(router.can_device_control_canvas(pad0, None));
    assert!(router.can_device_control_canvas(pad1, None));
    assert!(!router.can_device_control_canvas(unbound_pad, None));
    assert_eq!(
        focus.set_focus(
            p0,
            Some(shared_top),
            driver.world(),
            &layout_shared,
            &layers
        ),
        Some(shared_top)
    );
    let shared_step = router.dispatch_nav_direction(
        pad0,
        canvas_shared,
        UiNavDirection::Down,
        UiPlayerNavContext {
            world: driver.world(),
            layout: &layout_shared,
            layers: &layers,
            focus: &mut focus,
            virtual_list: None,
        },
    );
    assert_eq!(shared_step, Some(UiNavStepOutcome::Moved(shared_bottom)));
}
