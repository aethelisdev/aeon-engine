// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for `RuntimeUiInputState` reset, hover transitions, and DOM propagation gating.

use super::input::{RuntimeUiInputState, default_dom_event_listener};
use ae_ecs::World;
use ae_plugin_api::{UiCanvas, UiCanvasGroup, UiRect};
use ae_ui_core::{SafeAreaInsets, SolvedCanvasLayout, UiCursorShape, UiCustomCursorSpec};
use ae_ui_flow::{LocalPlayerId, UiEventKind, UiEventPhase, UiInputDeviceId, dispatch_dom_event};
#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::Entity;
    use ae_plugin_api::{UiAnchor, UiButton, UiElement, UiTextInput};
    use ae_ui_core::{MonospaceMockTextMeasurer, UiLayoutSolveContext, UiLayoutSolver};

    #[test]
    fn hover_transitions_multiplayer_dismiss_and_effective_cursor_spec() {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(),));
        let btn = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 40.0]),
            UiButton::default(),
        ));
        let txt = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [120.0, 0.0], [100.0, 40.0]),
            UiTextInput::default(),
        ));
        let measurer = MonospaceMockTextMeasurer::default();
        let mut solver = UiLayoutSolver::new();
        let ctx = UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 400.0, 300.0),
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        };
        let layout = solver.solve_canvas(&world, canvas, &ctx);

        let mut state = RuntimeUiInputState::new();
        state.store_layout(canvas, layout);
        state
            .player_router_mut()
            .bind_device(UiInputDeviceId::Gamepad(1), LocalPlayerId(1));
        let order = [(0, canvas.to_bits().get(), canvas, UiCanvas::default())];

        assert!(
            state
                .dispatch_pointer_event(
                    &world,
                    &order,
                    UiInputDeviceId::Gamepad(1),
                    [20.0, 20.0],
                    UiEventKind::PointerMove,
                )
                .is_some()
        );
        assert_eq!(state.drain_hover_transitions(), vec![(btn, true, 1)]);
        assert_eq!(
            state.effective_cursor_spec(&world).shape,
            UiCursorShape::Pointer
        );

        // Moving onto text input emits hover exit for btn + enter for txt + Text cursor.
        let _ = state.dispatch_pointer_event(
            &world,
            &order,
            UiInputDeviceId::Gamepad(1),
            [140.0, 20.0],
            UiEventKind::PointerMove,
        );
        assert_eq!(
            state.drain_hover_transitions(),
            vec![(btn, false, 1), (txt, true, 1)]
        );
        assert_eq!(
            state.effective_cursor_spec(&world).shape,
            UiCursorShape::Text
        );

        // Explicit Custom cursor preserves override over hover.
        state.set_custom_cursor(UiCustomCursorSpec::new(
            UiCursorShape::Custom(99),
            [4.0, 4.0],
        ));
        assert_eq!(
            state.effective_cursor_spec(&world).shape,
            UiCursorShape::Custom(99)
        );

        // Outside click records player 1 cleanly.
        let _ = state.dispatch_pointer_event(
            &world,
            &order,
            UiInputDeviceId::Gamepad(1),
            [380.0, 280.0],
            UiEventKind::PointerDown { button: 0 },
        );
        let (_, dismiss) = state.drain_dismissed_state();
        assert_eq!(dismiss, vec![(1, None)]);

        // Non-finite pointer ignores cleanly without recording position.
        let prev_pos = state.last_pointer_pos();
        assert!(
            state
                .dispatch_pointer_event(
                    &world,
                    &order,
                    UiInputDeviceId::KeyboardMouse,
                    [f32::NAN, 10.0],
                    UiEventKind::PointerMove,
                )
                .is_none()
        );
        assert_eq!(state.last_pointer_pos(), prev_pos);
        let _ = Entity::from_bits(0);
    }

    #[test]
    fn reset_clears_transient_layers_hover_press_and_pending_queues() {
        let mut state = RuntimeUiInputState::new();
        let mut world = World::new();
        let root = world.spawn((
            UiCanvas::default(),
            ae_plugin_api::UiElement {
                anchor_min: [0.0, 0.0],
                anchor_max: [1.0, 1.0],
                anchored_position: [0.0, 0.0],
                size_delta: [0.0, 0.0],
                pivot: [0.5, 0.5],
                z_index: 0,
                alpha: 1.0,
                visible: true,
                raycast_target: true,
                ..Default::default()
            },
        ));
        state.pressed_entity = Some(root);
        state.hovered_entity = Some(root);
        state.last_hit_entity = Some(root);
        state
            .pending_events
            .push((root, UiEventKind::Click { button: 0 }, 0));
        state.pending_popup_dismiss.push((0, Some(root)));
        state.dismissed_layer_ids.push(42);
        state
            .pending_link_clicks
            .push((root, "https://example.invalid".to_owned(), 0));
        state.last_pointer_pos = Some([10.0, 20.0]);
        state.store_layout(root, SolvedCanvasLayout::default());

        state.reset();

        assert_eq!(state.pressed_entity(), None);
        assert_eq!(state.hovered_entity(), None);
        assert_eq!(state.last_hit_entity(), None);
        assert!(state.last_event_trace().is_none());
        assert!(state.layout_for(root).is_none());
        assert!(state.drain_pending_events().is_empty());
        assert!(state.drain_clicked_links().is_empty());
    }

    #[test]
    fn default_dom_listener_cancels_non_interactable_and_stops_blocking_bubble() {
        let mut world = World::new();
        let parent_block = world.spawn((UiCanvasGroup {
            alpha: 1.0,
            interactable: true,
            blocks_raycasts: true,
            ignore_parent_groups: false,
            isolated_layer: false,
        },));
        let child = world.spawn((ae_plugin_api::Parent(parent_block),));
        let trace = dispatch_dom_event(
            &world,
            child,
            UiEventKind::Click { button: 0 },
            LocalPlayerId(0),
            [5.0, 5.0],
            |ev| default_dom_event_listener(&world, ev),
        );
        assert_eq!(
            trace.propagation_stopped_at,
            Some((parent_block, UiEventPhase::Bubble))
        );
        assert!(!trace.default_prevented);

        let disabled = world.spawn((UiCanvasGroup {
            alpha: 0.5,
            interactable: false,
            blocks_raycasts: true,
            ignore_parent_groups: false,
            isolated_layer: false,
        },));
        let disabled_trace = dispatch_dom_event(
            &world,
            disabled,
            UiEventKind::Click { button: 0 },
            LocalPlayerId(0),
            [5.0, 5.0],
            |ev| default_dom_event_listener(&world, ev),
        );
        assert!(disabled_trace.default_prevented);
        assert_eq!(
            disabled_trace.propagation_stopped_at,
            Some((disabled, UiEventPhase::Target))
        );
    }

    #[test]
    fn split_screen_shared_canvas_accepts_owner_click_across_seam_and_isolates_peer_canvas() {
        let mut world = World::new();
        let shared_canvas = world.spawn((UiCanvas::default(),));
        let shared_right_btn = world.spawn((
            ae_plugin_api::Parent(shared_canvas),
            UiElement::from_anchor(UiAnchor::TopRight, [-20.0, 20.0], [100.0, 40.0]),
            UiButton::default(),
        ));
        let p1_canvas_comp = UiCanvas {
            player_index: Some(1),
            ..Default::default()
        };
        let p1_canvas = world.spawn((p1_canvas_comp,));
        let p1_btn = world.spawn((
            ae_plugin_api::Parent(p1_canvas),
            UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [100.0, 40.0]),
            UiButton::default(),
        ));

        let measurer = MonospaceMockTextMeasurer::default();
        let mut solver = UiLayoutSolver::new();
        let shared_layout = solver.solve_canvas(
            &world,
            shared_canvas,
            &UiLayoutSolveContext {
                viewport_rect: UiRect::new(0.0, 0.0, 800.0, 600.0),
                safe_area: SafeAreaInsets::default(),
                dpi_scale: 1.0,
                default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
                text_measurer: &measurer,
            },
        );
        let p1_layout = solver.solve_canvas(
            &world,
            p1_canvas,
            &UiLayoutSolveContext {
                viewport_rect: UiRect::new(0.0, 0.0, 400.0, 600.0),
                safe_area: SafeAreaInsets::default(),
                dpi_scale: 1.0,
                default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
                text_measurer: &measurer,
            },
        );

        let mut state = RuntimeUiInputState::new();
        state.set_split_layout(ae_ui_core::UiSplitScreenLayout::Horizontal2);
        state.update_viewports([800.0, 600.0]);
        state.store_layout(shared_canvas, shared_layout);
        state.store_layout(p1_canvas, p1_layout);
        state
            .player_router_mut()
            .bind_keyboard_mouse(LocalPlayerId(0));

        let order = [
            (
                0,
                shared_canvas.to_bits().get(),
                shared_canvas,
                UiCanvas::default(),
            ),
            (1, p1_canvas.to_bits().get(), p1_canvas, p1_canvas_comp),
        ];

        // Shared button on the right half is clickable by bound player 0.
        let hit_shared = state.hit_test_pointer(
            &world,
            &order,
            UiInputDeviceId::KeyboardMouse,
            [740.0, 35.0],
        );
        assert_eq!(
            hit_shared.and_then(|(_, o)| o.hit_entity),
            Some(shared_right_btn)
        );

        // Player 1's private canvas button on the right half rejects player 0's device.
        let hit_p1 = state.hit_test_pointer(
            &world,
            &order,
            UiInputDeviceId::KeyboardMouse,
            [450.0, 35.0],
        );
        assert_ne!(hit_p1.and_then(|(_, o)| o.hit_entity), Some(p1_btn));

        // Unbound device in split-screen mode is rejected even for shared canvases.
        let hit_unbound =
            state.hit_test_pointer(&world, &order, UiInputDeviceId::Gamepad(3), [740.0, 35.0]);
        assert!(hit_unbound.is_none());
    }

    #[test]
    fn world_space_canvas_hit_test_projects_screen_pointer_via_inverse_vp() {
        let mut world = World::new();
        let canvas_comp = UiCanvas {
            render_mode: ae_plugin_api::UiCanvasRenderMode::WorldSpace {
                pixels_per_unit: 100.0,
                billboard_mode: ae_plugin_api::UiWorldSpaceBillboardMode::None,
                depth_test: true,
            },
            ..Default::default()
        };
        let canvas = world.spawn((
            canvas_comp,
            ae_plugin_api::Position::new(0.0, 0.0, 0.0),
            ae_plugin_api::Rotation::identity(),
            ae_plugin_api::Scale::new(1.0, 1.0, 1.0),
        ));
        let btn = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [200.0, 80.0]),
            UiButton::default(),
        ));
        let measurer = MonospaceMockTextMeasurer::default();
        let mut solver = UiLayoutSolver::new();
        let layout = solver.solve_canvas(
            &world,
            canvas,
            &UiLayoutSolveContext {
                viewport_rect: UiRect::new(0.0, 0.0, 400.0, 200.0),
                safe_area: SafeAreaInsets::default(),
                dpi_scale: 1.0,
                default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
                text_measurer: &measurer,
            },
        );
        let view = glam::camera::rh::view::look_at_mat4(
            glam::Vec3::new(0.0, 0.0, 6.0),
            glam::Vec3::ZERO,
            glam::Vec3::Y,
        );
        let proj = glam::camera::rh::proj::directx::perspective(
            60.0_f32.to_radians(),
            16.0 / 9.0,
            0.1,
            100.0,
        );
        let mut state = RuntimeUiInputState::new();
        state.update_viewports([800.0, 450.0]);
        state.set_world_camera_view_proj(Some((proj * view).to_cols_array()));
        state.store_layout(canvas, layout);
        let order = [(0, canvas.to_bits().get(), canvas, canvas_comp)];

        // Center of screen hits the centered WorldSpace button.
        let hit_center = state.hit_test_pointer(
            &world,
            &order,
            UiInputDeviceId::KeyboardMouse,
            [400.0, 225.0],
        );
        assert_eq!(hit_center.and_then(|(_, o)| o.hit_entity), Some(btn));

        // Far corner of screen misses the 4m x 2m world quad.
        let hit_miss =
            state.hit_test_pointer(&world, &order, UiInputDeviceId::KeyboardMouse, [10.0, 10.0]);
        assert!(hit_miss.is_none());

        // Singular view-projection matrix safely returns None without panicking.
        state.set_world_camera_view_proj(Some([0.0; 16]));
        assert!(
            state
                .hit_test_pointer(
                    &world,
                    &order,
                    UiInputDeviceId::KeyboardMouse,
                    [400.0, 225.0],
                )
                .is_none()
        );
    }

    #[test]
    fn default_dom_listener_blocks_click_on_disabled_button() {
        let mut world = World::new();
        let disabled_btn = world.spawn((UiButton {
            is_enabled: false,
            ..Default::default()
        },));
        let trace = dispatch_dom_event(
            &world,
            disabled_btn,
            UiEventKind::Click { button: 0 },
            LocalPlayerId(0),
            [5.0, 5.0],
            |ev| default_dom_event_listener(&world, ev),
        );
        assert!(trace.default_prevented);
        assert_eq!(
            trace.propagation_stopped_at,
            Some((disabled_btn, UiEventPhase::Target))
        );

        let enabled_btn = world.spawn((UiButton {
            is_enabled: true,
            ..Default::default()
        },));
        let ok_trace = dispatch_dom_event(
            &world,
            enabled_btn,
            UiEventKind::Click { button: 0 },
            LocalPlayerId(0),
            [5.0, 5.0],
            |ev| default_dom_event_listener(&world, ev),
        );
        assert!(!ok_trace.default_prevented);
        assert_eq!(ok_trace.propagation_stopped_at, None);
    }

    #[test]
    fn multitouch_presses_emit_pointer_up_on_slide_off_and_cancel() {
        let mut world = World::new();
        let canvas = world.spawn((
            UiCanvas::default(),
            UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [800.0, 600.0]),
        ));
        let btn_a = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiButton::default(),
            UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 400.0], [100.0, 100.0]),
        ));
        let btn_b = world.spawn((
            ae_plugin_api::Parent(canvas),
            UiButton::default(),
            UiElement::from_anchor(UiAnchor::TopLeft, [600.0, 400.0], [100.0, 100.0]),
        ));

        let measurer = MonospaceMockTextMeasurer::default();
        let mut solver = UiLayoutSolver::new();
        let layout = solver.solve_canvas(
            &world,
            canvas,
            &ae_ui_core::UiLayoutSolveContext {
                viewport_rect: UiRect::new(0.0, 0.0, 800.0, 600.0),
                safe_area: SafeAreaInsets::default(),
                dpi_scale: 1.0,
                default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
                text_measurer: &measurer,
            },
        );

        let mut state = RuntimeUiInputState::new();
        state.store_layout(canvas, layout);

        let f1 = UiInputDeviceId::Touch(1);
        let f2 = UiInputDeviceId::Touch(2);
        let order = [(0, canvas.to_bits().get(), canvas, UiCanvas::default())];

        // Finger 1 holds button A; finger 2 taps button B independently.
        state.dispatch_pointer_event(
            &world,
            &order,
            f1,
            [50.0, 450.0],
            UiEventKind::PointerDown { button: 0 },
        );
        state.dispatch_pointer_event(
            &world,
            &order,
            f2,
            [650.0, 450.0],
            UiEventKind::PointerDown { button: 0 },
        );
        state.dispatch_pointer_event(
            &world,
            &order,
            f2,
            [650.0, 450.0],
            UiEventKind::PointerUp { button: 0 },
        );
        let evs = state.drain_pending_events();
        assert!(evs.contains(&(btn_a, UiEventKind::PointerDown { button: 0 }, 0)));
        assert!(evs.contains(&(btn_b, UiEventKind::PointerDown { button: 0 }, 0)));
        assert!(evs.contains(&(btn_b, UiEventKind::PointerUp { button: 0 }, 0)));
        assert!(evs.contains(&(btn_b, UiEventKind::Click { button: 0 }, 0)));
        // Button A must remain held while finger 1 is still down.
        assert_eq!(state.pressed_entity(), Some(btn_a));

        // Finger 1 slides off into empty space outside the canvas and releases -> btn_a still gets PointerUp, no Click.
        state.dispatch_pointer_event(
            &world,
            &order,
            f1,
            [950.0, 100.0],
            UiEventKind::PointerUp { button: 0 },
        );
        let evs = state.drain_pending_events();
        assert_eq!(evs, vec![(btn_a, UiEventKind::PointerUp { button: 0 }, 0)]);
        assert_eq!(state.pressed_entity(), None);

        // Finger 1 presses btn_a and slides onto btn_b before releasing -> btn_a releases, neither fires Click.
        state.dispatch_pointer_event(
            &world,
            &order,
            f1,
            [50.0, 450.0],
            UiEventKind::PointerDown { button: 0 },
        );
        let _ = state.drain_pending_events();
        state.dispatch_pointer_event(
            &world,
            &order,
            f1,
            [650.0, 450.0],
            UiEventKind::PointerUp { button: 0 },
        );
        let evs = state.drain_pending_events();
        assert!(evs.contains(&(btn_a, UiEventKind::PointerUp { button: 0 }, 0)));
        assert!(
            !evs.iter()
                .any(|(_, k, _)| matches!(k, UiEventKind::Click { .. }))
        );

        // Cancelled touch releases only its own button with PointerUp (no Click).
        state.dispatch_pointer_event(
            &world,
            &order,
            f1,
            [50.0, 450.0],
            UiEventKind::PointerDown { button: 0 },
        );
        state.dispatch_pointer_event(
            &world,
            &order,
            f2,
            [650.0, 450.0],
            UiEventKind::PointerDown { button: 0 },
        );
        let _ = state.drain_pending_events();
        state.cancel_device_press(f1);
        let evs = state.drain_pending_events();
        assert_eq!(evs, vec![(btn_a, UiEventKind::PointerUp { button: 0 }, 0)]);
        assert_eq!(state.pressed_entity(), Some(btn_b));
    }
}
