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
}
