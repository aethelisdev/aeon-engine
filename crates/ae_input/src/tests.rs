// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::{ActionMap, ElementState, InputManager, KeyCode, MouseButton};

#[test]
fn test_key_and_mouse_three_state_lifecycle_and_repeat_suppression() {
    let mut input = InputManager::new();

    input.process_key_event(KeyCode::KeyW, ElementState::Pressed);
    input.process_mouse_button_event(MouseButton::Right, ElementState::Pressed);
    assert!(input.is_key_pressed(KeyCode::KeyW));
    assert!(input.is_key_just_pressed(KeyCode::KeyW));
    assert!(input.is_mouse_button_pressed(MouseButton::Right));
    assert!(input.is_mouse_button_just_pressed(MouseButton::Right));

    // Frame end clears transient flags while retaining continuous held state
    input.end_frame();
    assert!(input.is_key_pressed(KeyCode::KeyW));
    assert!(!input.is_key_just_pressed(KeyCode::KeyW));
    assert!(!input.is_mouse_button_just_pressed(MouseButton::Right));

    // Key repeat event while already held must not re-fire just_pressed
    input.process_key_event(KeyCode::KeyW, ElementState::Pressed);
    assert!(!input.is_key_just_pressed(KeyCode::KeyW));

    // Release triggers just_released for one frame then clears
    input.process_key_event(KeyCode::KeyW, ElementState::Released);
    input.process_mouse_button_event(MouseButton::Right, ElementState::Released);
    assert!(!input.is_key_pressed(KeyCode::KeyW));
    assert!(input.is_key_just_released(KeyCode::KeyW));
    assert!(input.is_mouse_button_just_released(MouseButton::Right));

    input.end_frame();
    assert!(!input.is_key_just_released(KeyCode::KeyW));
    assert!(!input.is_mouse_button_just_released(MouseButton::Right));
}

#[test]
fn test_clear_pressed_keys_resets_stuck_states_on_focus_loss() {
    let mut input = InputManager::new();
    input.process_key_event(KeyCode::ShiftLeft, ElementState::Pressed);
    input.process_mouse_button_event(MouseButton::Left, ElementState::Pressed);

    input.clear_pressed_keys();
    assert!(!input.is_key_pressed(KeyCode::ShiftLeft));
    assert!(!input.is_key_just_pressed(KeyCode::ShiftLeft));
    assert!(!input.is_mouse_button_pressed(MouseButton::Left));
    assert!(!input.is_mouse_button_just_pressed(MouseButton::Left));
}

#[test]
fn test_action_map_digital_actions_axes_rebind_and_clamping() {
    let mut input = InputManager::new();
    assert!(!input.is_action_pressed("Jump"));
    assert!(!input.is_action_pressed("MissingAction"));
    assert_eq!(input.get_axis("MoveForward"), 0.0);
    assert_eq!(input.get_axis("MissingAxis"), 0.0);

    input.process_key_event(KeyCode::Space, ElementState::Pressed);
    assert!(input.is_action_pressed("Jump"));
    assert!(input.is_action_just_pressed("Jump"));

    input.process_key_event(KeyCode::KeyW, ElementState::Pressed);
    assert_eq!(input.get_axis("MoveForward"), 1.0);
    // Holding ArrowUp as well must clamp at +1.0 instead of summing to +2.0
    input.process_key_event(KeyCode::ArrowUp, ElementState::Pressed);
    assert_eq!(input.get_axis("MoveForward"), 1.0);

    // Non-finite axis binding scale is ignored cleanly instead of poisoning output with NaN
    input
        .action_map
        .bind_axis("MoveForward", KeyCode::KeyW, f32::NAN);
    assert_eq!(input.get_axis("MoveForward"), 1.0);

    // Rebinding missing key/action returns false cleanly; valid rebind switches key
    assert!(
        !input
            .action_map
            .rebind_action("Jump", KeyCode::KeyX, KeyCode::KeyJ)
    );
    assert!(
        !input
            .action_map
            .rebind_action("Missing", KeyCode::Space, KeyCode::KeyJ)
    );
    assert!(
        input
            .action_map
            .rebind_action("Jump", KeyCode::Space, KeyCode::KeyJ)
    );
    input.process_key_event(KeyCode::KeyJ, ElementState::Pressed);
    assert!(input.is_action_pressed("Jump"));

    // Mouse action bindings are supported alongside keyboard bindings
    input.process_mouse_button_event(MouseButton::Left, ElementState::Pressed);
    assert!(input.is_action_pressed("Fire"));
    assert!(input.is_action_just_pressed("Fire"));
    input.end_frame();
    assert!(input.is_action_pressed("Fire"));
    assert!(!input.is_action_just_pressed("Fire"));
    input.process_mouse_button_event(MouseButton::Left, ElementState::Released);
    assert!(input.is_action_just_released("Fire"));
}

#[test]
fn test_action_map_json_roundtrip_and_invalid_input_error() {
    let map = ActionMap::default_gameplay();
    let json = map.to_json().expect("Failed to serialize ActionMap");
    let restored = ActionMap::from_json(&json).expect("Failed to deserialize ActionMap");

    assert_eq!(map.name, restored.name);
    assert!(restored.actions.contains_key("Jump"));
    assert!(restored.actions.contains_key("Pause"));
    assert!(restored.axes.contains_key("MoveForward"));
    assert!(ActionMap::from_json("{malformed json").is_err());
}

#[test]
fn test_cursor_motion_wheel_modifiers_and_non_finite_guards() {
    let mut input = InputManager::new();

    // First cursor move initializes cursor_pos with zero synthetic jump
    input.process_cursor_moved(500.0, 300.0);
    assert_eq!(input.cursor_pos(), (500.0, 300.0));
    assert_eq!(input.cursor_delta(), (0.0, 0.0));

    // Subsequent move accumulates cursor_delta
    input.process_cursor_moved(512.5, 290.0);
    assert_eq!(input.cursor_pos(), (512.5, 290.0));
    assert_eq!(input.cursor_delta(), (12.5, -10.0));

    // Cursor warp (set_cursor_pos) must not add delta
    input.set_cursor_pos(640.0, 360.0);
    assert_eq!(input.cursor_pos(), (640.0, 360.0));
    assert_eq!(input.cursor_delta(), (12.5, -10.0));

    // Raw mouse motion and scroll wheel accumulate and reject non-finite values
    input.add_mouse_delta(3.5, -2.0);
    input.add_mouse_delta(f32::NAN, 1.0);
    assert_eq!(input.mouse_delta(), (3.5, -2.0));

    input.process_mouse_wheel(0.0, 1.5);
    input.process_mouse_wheel(f32::INFINITY, 0.0);
    assert_eq!(input.scroll_delta(), (0.0, 1.5));

    input.process_cursor_moved(f64::NAN, 100.0);
    assert_eq!(input.cursor_pos(), (640.0, 360.0));

    // Modifiers work for either left or right side keys
    input.process_key_event(KeyCode::ControlRight, ElementState::Pressed);
    input.process_key_event(KeyCode::ShiftLeft, ElementState::Pressed);
    input.process_key_event(KeyCode::AltRight, ElementState::Pressed);
    assert!(input.is_ctrl_pressed());
    assert!(input.is_shift_pressed());
    assert!(input.is_alt_pressed());

    // Frame end resets all per-frame motion and scroll deltas while retaining cursor_pos
    input.end_frame();
    assert_eq!(input.cursor_pos(), (640.0, 360.0));
    assert_eq!(input.cursor_delta(), (0.0, 0.0));
    assert_eq!(input.mouse_delta(), (0.0, 0.0));
    assert_eq!(input.scroll_delta(), (0.0, 0.0));
}

#[test]
fn test_touch_split_screen_movement_aim_dpi_and_non_finite_guards() {
    use winit::event::TouchPhase;

    let mut input = InputManager::new();
    // 1000x600 physical screen at 2.0 DPI scale
    input.set_touch_viewport(1000, 600, 2.0);
    // Reject non-finite viewport gracefully
    input.set_touch_viewport(0, 0, f64::NAN);
    assert_eq!(input.active_touch_count(), 0);

    input.set_touch_viewport(1000, 600, 2.0);
    // Left half touch (finger 1) maps to MoveStick: drag up 112px at scale 2.0 => MoveForward = +1.0
    input.process_touch_sample(TouchPhase::Started, 1, 200.0, 400.0);
    input.process_touch_sample(TouchPhase::Moved, 1, 256.0, 288.0);
    assert!((input.get_axis("MoveForward") - 1.0).abs() < 1e-4);
    assert!((input.get_axis("MoveRight") - 0.5).abs() < 1e-4);

    // Right half touch (finger 2) maps to AimLook: +20px / 2.0 DPI = +10.0 aim delta
    input.process_touch_sample(TouchPhase::Started, 2, 750.0, 300.0);
    input.process_touch_sample(TouchPhase::Moved, 2, 770.0, 290.0);
    assert_eq!(input.mouse_delta(), (10.0, -5.0));

    // NaN coordinates are dropped safely without poisoning state
    input.process_touch_sample(TouchPhase::Moved, 1, f64::NAN, 100.0);
    assert_eq!(input.active_touch_count(), 2);

    // Releasing left stick zeroes movement axes immediately
    input.process_touch_sample(TouchPhase::Ended, 1, 256.0, 288.0);
    assert_eq!(input.get_axis("MoveForward"), 0.0);
    assert_eq!(input.get_axis("MoveRight"), 0.0);
    assert_eq!(input.active_touch_count(), 1);
}

#[test]
fn test_input_context_router_isolation_and_multi_touch_contact_iteration() {
    use crate::{InputContextLayer, InputContextPriority, InputContextRouter};
    use winit::event::TouchPhase;

    let mut input = InputManager::new();
    input.action_map.insert_ui_navigation_defaults();
    let mut router = InputContextRouter::new();

    input.process_key_event(KeyCode::Space, ElementState::Pressed);
    assert!(router.is_action_pressed(&input, InputContextPriority::Gameplay, "Jump"));

    // Pushing a Menu context blocks Gameplay actions like Jump while allowing UiConfirm.
    router.push_layer(InputContextLayer::ui_blocking(
        "pause_menu",
        InputContextPriority::Menu,
    ));
    assert!(!router.is_action_pressed(&input, InputContextPriority::Gameplay, "Jump"));
    assert!(router.is_action_just_pressed(&input, InputContextPriority::Menu, "UiConfirm"));

    // Popping pause_menu restores gameplay action routing cleanly.
    assert!(router.pop_layer("pause_menu"));
    assert!(router.is_action_pressed(&input, InputContextPriority::Gameplay, "Jump"));

    // Zero-alloc touch contact snapshot exports active pointer IDs accurately.
    input.process_touch_sample(TouchPhase::Started, 11, 100.0, 200.0);
    input.process_touch_sample(TouchPhase::Started, 22, 400.0, 300.0);
    let mut ids = Vec::new();
    input.for_each_touch_contact(|c| ids.push(c.pointer_id));
    assert_eq!(ids, vec![11, 22]);
}

#[test]
fn test_input_device_auto_detection_vendor_mapping_and_cursor_auto_hide() {
    use crate::InputDeviceKind;

    assert_eq!(
        InputDeviceKind::from_vendor_product_ids(0x054C, 0x0CE6),
        InputDeviceKind::PlayStation
    );
    assert_eq!(
        InputDeviceKind::from_vendor_product_ids(0x057E, 0x2009),
        InputDeviceKind::Switch
    );
    assert_eq!(
        InputDeviceKind::from_vendor_product_ids(0x28DE, 0x1205),
        InputDeviceKind::SteamDeck
    );
    assert_eq!(
        InputDeviceKind::from_vendor_product_ids(0x045E, 0x0B12),
        InputDeviceKind::Xbox
    );

    let mut input = InputManager::new();
    assert_eq!(input.active_device(), InputDeviceKind::KeyboardMouse);
    assert!(input.should_show_pointer_cursor());

    // Switching to PlayStation controller hides pointer cursor automatically.
    assert!(input.report_gamepad_activity(InputDeviceKind::PlayStation));
    assert_eq!(input.active_device(), InputDeviceKind::PlayStation);
    assert!(!input.should_show_pointer_cursor());

    // Sub-threshold mouse drift (2px < 4px) does not flip device away from controller.
    input.process_cursor_moved(100.0, 100.0);
    input.process_cursor_moved(102.0, 100.0);
    assert_eq!(input.active_device(), InputDeviceKind::PlayStation);
    assert!(!input.should_show_pointer_cursor());

    // Intentional pointer travel (>= 4px) switches back to KeyboardMouse and restores cursor.
    input.process_cursor_moved(120.0, 100.0);
    assert_eq!(input.active_device(), InputDeviceKind::KeyboardMouse);
    assert!(input.should_show_pointer_cursor());
}

#[test]
fn test_ui_captured_touch_suppresses_virtual_stick_but_keeps_other_fingers() {
    use crate::InputDeviceKind;
    use winit::event::TouchPhase;

    let mut input = InputManager::new();
    input.set_touch_viewport(1280, 720, 1.0);

    // Non-finite coordinates are safely rejected without corrupting state.
    input.process_touch_sample_with_ui_hit(TouchPhase::Started, 9, f64::NAN, 10.0, true);
    assert_eq!(input.active_device(), InputDeviceKind::KeyboardMouse);

    // Finger 1 starts on a left-half UI button: switches device to Touch, produces zero stick axis.
    input.process_touch_sample_with_ui_hit(TouchPhase::Started, 1, 100.0, 600.0, true);
    assert_eq!(input.active_device(), InputDeviceKind::Touch);
    input.process_touch_sample_with_ui_hit(TouchPhase::Moved, 1, 220.0, 600.0, false);
    assert_eq!(input.touch_axis_contribution("MoveRight"), 0.0);

    // Finger 2 starts on open play area (ui_hit = false): still drives virtual movement stick.
    input.process_touch_sample_with_ui_hit(TouchPhase::Started, 2, 120.0, 400.0, false);
    input.process_touch_sample_with_ui_hit(TouchPhase::Moved, 2, 220.0, 400.0, false);
    assert!(input.touch_axis_contribution("MoveRight") > 0.5);

    // Ending finger 1 clears only finger 1's UI capture; finger 2 stays active.
    input.process_touch_sample_with_ui_hit(TouchPhase::Ended, 1, 220.0, 600.0, false);
    assert!(input.touch_axis_contribution("MoveRight") > 0.5);

    // Ending finger 2 zeros the stick axis.
    input.process_touch_sample_with_ui_hit(TouchPhase::Ended, 2, 220.0, 400.0, false);
    assert_eq!(input.touch_axis_contribution("MoveRight"), 0.0);
}
