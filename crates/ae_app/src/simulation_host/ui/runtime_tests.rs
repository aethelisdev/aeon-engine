// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::runtime::UiRuntimeState;
use ae_ecs::World;
use ae_plugin_api::{UiAnchor, UiCanvas, UiElement, UiRect};
use ae_ui::core::text_edit::UiImeEvent;

#[test]
fn play_viewport_safe_area_dpi_and_ime_isolation_across_reset() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas {
        scale_mode: ae_plugin_api::UiCanvasScaleMode::ConstantPhysicalSize { fallback_dpi: 96.0 },
        ..UiCanvas::default()
    },));
    let _child = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 20.0], [100.0, 40.0]),
    ));

    let mut rt = UiRuntimeState::new();
    rt.sync_viewport_and_dpi(UiRect::new(100.0, 50.0, 900.0, 550.0), 1.5);
    rt.display.set_soft_keyboard(true, 180.0);
    rt.push_ime_event(UiImeEvent::Enabled);
    rt.push_ime_event(UiImeEvent::Commit("ok".to_string()));
    assert!(rt.ime_active);
    assert_eq!(rt.pending_ime_events.len(), 2);
    assert!((rt.display.effective_scale_factor() - 1.5).abs() < 1e-5);
    assert!((rt.display.effective_safe_area().bottom - 180.0).abs() < 1e-4);

    rt.solve_primary_canvas(&world);
    assert!((rt.layout.canvas_scale_factor - 1.5).abs() < 1e-5);
    assert!(!rt.layout_dirty);

    rt.sync_viewport_and_dpi(UiRect::new(10.0, 10.0, 10.0, 50.0), f32::NAN);
    assert_eq!(rt.default_viewport_rect.width(), 800.0);

    rt.reset();
    assert!(!rt.ime_active);
    assert!(rt.pending_ime_events.is_empty());
    assert!(!rt.display.soft_keyboard_open);
    assert_eq!(rt.display.soft_keyboard_height_px, 0.0);
    assert!(rt.layout_dirty);
}

#[test]
fn split_screen_two_player_focus_isolation_and_foldable_profile() {
    use crate::platform_display::{FoldableHingeRegion, PlatformUiProfile};
    use ae_ui::core::UiSplitScreenLayout;
    use ae_ui::flow::LocalPlayerId;

    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let p0_btn = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [100.0, 40.0]),
        ae_plugin_api::UiButton::default(),
    ));
    let p1_btn = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopRight, [-20.0, 20.0], [100.0, 40.0]),
        ae_plugin_api::UiButton::default(),
    ));

    let mut rt = UiRuntimeState::new();
    rt.set_split_layout(UiSplitScreenLayout::Horizontal2);
    rt.solve_primary_canvas(&world);
    rt.sync_focus_for_player(&mut world, LocalPlayerId(0), Some(p0_btn));
    rt.sync_focus_for_player(&mut world, LocalPlayerId(1), Some(p1_btn));
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(0)), Some(p0_btn));
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(1)), Some(p1_btn));

    rt.sync_focus_for_player(&mut world, LocalPlayerId(0), None);
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(0)), None);
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(1)), Some(p1_btn));
    rt.sync_focus_for_player(&mut world, LocalPlayerId(4), Some(p0_btn));
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(4)), None);

    let mut display = crate::platform_display::PlatformDisplayState::new(
        PlatformUiProfile::Foldable,
        [1800, 1200],
        1.0,
    );
    display.foldable_hinge = Some(FoldableHingeRegion {
        rect: UiRect::new(880.0, 0.0, 920.0, 1200.0),
        vertical: true,
        occluding: true,
    });
    assert_eq!(
        display.recommended_foldable_split(),
        Some(UiSplitScreenLayout::Horizontal2)
    );
    display.foldable_hinge = Some(FoldableHingeRegion {
        rect: UiRect::new(0.0, 580.0, 1800.0, 620.0),
        vertical: false,
        occluding: true,
    });
    assert_eq!(
        display.recommended_foldable_split(),
        Some(UiSplitScreenLayout::Vertical2)
    );
    display.profile = PlatformUiProfile::Desktop;
    assert_eq!(display.recommended_foldable_split(), None);

    // Automatic split-screen inference from per-player UiCanvas roots.
    assert_eq!(UiRuntimeState::infer_split_layout_from_world(&world), None);
    let mut mp_world = World::new();
    mp_world.spawn((UiCanvas {
        player_index: Some(0),
        ..UiCanvas::default()
    },));
    assert_eq!(
        UiRuntimeState::infer_split_layout_from_world(&mp_world),
        None
    );
    mp_world.spawn((UiCanvas {
        player_index: Some(1),
        ..UiCanvas::default()
    },));
    assert_eq!(
        UiRuntimeState::infer_split_layout_from_world(&mp_world),
        Some(UiSplitScreenLayout::Horizontal2)
    );
    mp_world.spawn((UiCanvas {
        player_index: Some(2),
        ..UiCanvas::default()
    },));
    assert_eq!(
        UiRuntimeState::infer_split_layout_from_world(&mp_world),
        Some(UiSplitScreenLayout::Grid4)
    );
}

#[test]
fn interactive_dom_events_stagger_wheel_scroll_and_action_router_end_to_end() {
    use super::nav_router::sync_action_router_and_holds;
    use super::pointer_controls::apply_mouse_wheel_to_scrollviews;
    use super::widget_dispatch::process_pass_ui_events;
    use ae_ecs::Entity;
    use ae_input::InputManager;
    use ae_plugin_api::{Parent, UiCheckbox, UiScrollView, UiVirtualList};
    use ae_scripting::UiScriptEvent;
    use ae_ui::core::virtual_list::UiVirtualListController;
    use ae_ui::flow::{UiEventKind, UiInputContextEntry, UiInputContextTier, UiLogicalAction};
    use ae_ui::reactive::{UiStaggerConfig, UiStyleEngine};

    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let checkbox = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [80.0, 24.0]),
        UiCheckbox::default(),
    ));
    let scrollview = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 50.0], [200.0, 100.0]),
        UiScrollView::new([200.0, 100.0], [200.0, 500.0]),
    ));
    let stagger_node = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 170.0], [80.0, 24.0]),
    ));
    let list_ent = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 210.0], [200.0, 120.0]),
        UiVirtualList::new("items", 10, 30.0),
        UiVirtualListController::default(),
    ));
    let _vsub = ae_ui::widgets::spawn_virtual_list_subtree(&mut world, list_ent, 4);

    let mut rt = UiRuntimeState::new();
    rt.pending_script_events.clear();
    process_pass_ui_events(
        &mut world,
        &mut rt,
        vec![(checkbox, UiEventKind::Click { button: 0 }, 0)],
        vec![(checkbox, true, 0)],
        [20.0, 20.0],
    );
    assert!(
        world
            .get_cloned::<UiCheckbox>(checkbox)
            .expect("cb")
            .is_checked
    );
    assert!(
        rt.pending_script_events
            .iter()
            .any(|ev| matches!(ev, UiScriptEvent::Click { entity_bits } if *entity_bits == checkbox.to_bits().get()))
    );
    assert!(
        rt.pending_script_events
            .iter()
            .any(|ev| matches!(ev, UiScriptEvent::ValueChanged { entity_bits, .. } if *entity_bits == checkbox.to_bits().get()))
    );
    assert!(
        rt.recorded_action_triggers
            .iter()
            .any(|(b, name)| *b == checkbox.to_bits().get() && name == "hover_enter")
    );

    // Wheel impulse drives scroll velocity smoothly, and reduce_motion scrolls directly.
    apply_mouse_wheel_to_scrollviews(&mut world, &mut rt, 0.0, -1.0, Some(scrollview));
    assert!(rt.scroll_inertia.axis_mut(scrollview).velocity > 0.0);
    rt.reduce_motion = true;
    apply_mouse_wheel_to_scrollviews(&mut world, &mut rt, 0.0, -1.0, Some(scrollview));
    assert!(
        world
            .get_cloned::<UiScrollView>(scrollview)
            .expect("sv")
            .scroll_offset[1]
            > 0.0
    );

    // Stagger targets drive UiElement.alpha and respect reduce_motion instant snap.
    rt.motion_fx.active_stagger = Some(UiStaggerConfig::default());
    rt.motion_fx.stagger_targets = vec![stagger_node];
    rt.motion_fx.step(&mut world, 0.0, true);
    assert!(
        (world
            .get_copied::<UiElement>(stagger_node)
            .expect("e")
            .alpha
            - 1.0)
            .abs()
            < 1e-4
    );

    // ActionRouter blocks gameplay actions under Modal tier cleanly.
    rt.interaction
        .action_router
        .push_context(UiInputContextEntry::standard_ui(
            "test.modal",
            UiInputContextTier::Modal,
            None,
            true,
        ));
    assert!(!matches!(
        rt.interaction.action_router.route_action(
            ae_ui::flow::LocalPlayerId(0),
            &UiLogicalAction::Custom("gameplay_jump".to_owned()),
        ),
        ae_ui::flow::UiActionRoutingOutcome::PassThroughToGameplay
    ));
    let _ = (
        InputManager::new(),
        UiStyleEngine::new(),
        Entity::from_bits(0),
        sync_action_router_and_holds,
    );
}

#[test]
fn outside_click_closes_dropdown_slider_drag_keybind_capture_and_text_submit() {
    use super::pointer_controls::{capture_listening_keybinds, handle_live_pointer_drag_controls};
    use ae_ecs::Entity;
    use ae_input::KeyCode;
    use ae_plugin_api::{Parent, UiDropdown, UiKeybindWidget, UiSlider, UiTextInput};
    use ae_ui::core::text_edit::{UiTextEditConfig, UiTextEditState, UiTextInputCommand};
    use ae_ui::core::traits::UiClipboard;
    use ae_ui::flow::LocalPlayerId;
    use ae_ui::widgets::{
        begin_keybind_listen, dismiss_popups_on_outside_click, set_dropdown_open,
        spawn_dropdown_subtree, spawn_keybind_subtree,
    };

    struct MemClipboard(String);
    impl UiClipboard for MemClipboard {
        fn get_text(&mut self) -> Option<String> {
            Some(self.0.clone())
        }
        fn set_text(&mut self, text: &str) -> bool {
            self.0 = text.to_owned();
            true
        }
    }

    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let mut rt = UiRuntimeState::new();

    // 1. Dropdown popup closes cleanly when outside click hits before pop_by_id runs.
    let dd = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(
            ae_plugin_api::UiAnchor::TopLeft,
            [20.0, 20.0],
            [180.0, 32.0],
        ),
        UiDropdown::new("Menu", vec!["One".to_owned(), "Two".to_owned()]),
    ));
    let sub = spawn_dropdown_subtree(&mut world, dd).expect("dropdown subtree");
    assert!(set_dropdown_open(
        &mut world,
        dd,
        true,
        &mut rt.layers,
        LocalPlayerId(0),
        Some(&mut rt.dirty_tracker),
    ));
    assert!(world.get_cloned::<UiDropdown>(dd).expect("dd").is_open);
    let closed = dismiss_popups_on_outside_click(
        &mut world,
        &mut rt.layers,
        LocalPlayerId(0),
        None,
        Some(&mut rt.dirty_tracker),
    );
    assert_eq!(closed, 1);
    assert!(!world.get_cloned::<UiDropdown>(dd).expect("dd").is_open);
    assert!(
        !world
            .get_copied::<UiElement>(sub.popup_panel)
            .expect("panel")
            .visible
    );

    // 2. Slider live drag moves normalized value cleanly and rejects NaN pointer coordinates.
    let slider = world.spawn((
        Parent(canvas),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(
                ae_plugin_api::UiAnchor::TopLeft,
                [10.0, 80.0],
                [200.0, 24.0],
            )
        },
        UiSlider {
            min: 0.0,
            max: 100.0,
            value: 0.0,
            ..UiSlider::default()
        },
    ));
    rt.layout_dirty = true;
    handle_live_pointer_drag_controls(&mut world, &mut rt, Some(slider), [110.0, 92.0], true);
    let dragged_val = world.get_cloned::<UiSlider>(slider).expect("slider").value;
    assert!((dragged_val - 50.0).abs() < 1.0);
    handle_live_pointer_drag_controls(&mut world, &mut rt, Some(slider), [f32::NAN, 92.0], true);
    assert!(
        (world.get_cloned::<UiSlider>(slider).expect("slider").value - dragged_val).abs() < 1e-4
    );

    // 3. Keybind listening captures pressed key cleanly and records binding.
    let kb = world.spawn((
        Parent(canvas),
        UiElement::default(),
        UiKeybindWidget::new("jump", "Jump", "Space", "A"),
    ));
    let _kb_sub = spawn_keybind_subtree(
        &mut world,
        kb,
        ae_ui::core::UiInputDeviceFamily::KeyboardMouse,
    )
    .expect("keybind subtree");
    assert!(begin_keybind_listen(
        &mut world,
        kb,
        Some(&mut rt.dirty_tracker)
    ));
    assert!(capture_listening_keybinds(
        &mut world,
        &mut rt,
        KeyCode::KeyE
    ));
    let updated_kb = world.get_cloned::<UiKeybindWidget>(kb).expect("kb");
    assert!(!updated_kb.is_listening);
    assert_eq!(updated_kb.bound_keyboard_label, "KeyE");

    // 4. TextInput single-line Submit triggers pending_text_submits -> UiScriptEvent::Submit.
    let input_ent = world.spawn((
        Parent(canvas),
        UiElement::default(),
        UiTextInput {
            text: "hello".to_owned(),
            multiline: false,
            ..UiTextInput::default()
        },
    ));
    rt.interaction.active_text_entity = Some(input_ent);
    rt.interaction.text_edit = UiTextEditState::with_text("hello".to_owned());
    let mut clip = MemClipboard(String::new());
    let out = rt.interaction.dispatch_text_command(
        &mut world,
        UiTextInputCommand::Submit,
        &mut clip,
        &mut rt.feedback_queue,
    );
    assert!(out.submitted);
    rt.step_frame(&mut world, 0.016);
    #[cfg(feature = "scripting")]
    assert!(rt.pending_script_events.iter().any(|ev| matches!(
        ev,
        ae_scripting::UiScriptEvent::Submit { entity_bits, text }
            if *entity_bits == input_ent.to_bits().get() && text == "hello"
    )));
    let _ = (Entity::from_bits(0), UiTextEditConfig::default());
}
