// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exit-Gate verification for all `U3.3a` atomic widgets (`UiPanel`, `UiImage`, `UiText`,
//! `UiProgressBar`, `UiButton`, `UiCheckbox`, `UiToggleGroup`/`UiRadioOption`, `UiSpinBox`,
//! `UiSlider`): `semantics()`, reflection & negative validation, keyboard/gamepad interactions,
//! and CSS selector cascade styling.

use crate::{
    AtomicWidgetCommand, AtomicWidgetInteractionContext, UiSemanticChecked, UiSemanticRole,
    UiWidgetContext, dispatch_atomic_widget_command, register_atomic_widgets,
};
use ae_ecs::World;
use ae_plugin_api::{
    EntityGuid, Parent, UiAnchor, UiButton, UiCanvas, UiCanvasGroup, UiCheckbox, UiElement,
    UiImage, UiLayoutDirection, UiPanel, UiProgressBar, UiRadioOption, UiSliceMode, UiSlider,
    UiSpinBox, UiText, UiTextAlignment, UiToggleGroup,
};
use ae_ui_core::dirty::UiDirtyTracker;
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyValue, UiReflectionError, UiWidgetRegistry,
};
use ae_ui_core::traits::{MonospaceMockTextMeasurer, UiFeedbackEvent, UiFeedbackQueue};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};
use ae_ui_flow::layers::{LocalPlayerId, UiFocusManager, UiLayerStack, is_node_focusable};
use ae_ui_flow::navigation::{UiNavDirection, UiNavStepOutcome, step_directional_navigation};
use ae_ui_reactive::style::{
    UiStyleDeclValue, UiStyleEngine, UiStyleProperty, UiStyleRef, UiStyleRuleDecl,
    UiStyleSheetAsset, UiThemeAsset, UiThemeMode, UiTokenValue,
};
use ae_ui_test::test_driver::UiTestDriver;

#[test]
fn exit_gate_all_atomic_widgets_project_semantics_and_reflection_safely() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut world = World::new();
    let panel = world.spawn((UiPanel::default(),));
    let image = world.spawn((UiImage::default(),));
    let text = world.spawn((UiText::new("Status Header", 18.0),));
    let bar = world.spawn((UiProgressBar::default(),));
    let button = world.spawn((UiButton::new("Start Game"),));
    let checkbox = world.spawn((UiCheckbox {
        is_checked: true,
        label: "Fullscreen".to_string(),
        ..Default::default()
    },));
    let slider = world.spawn((UiSlider::default(),));
    let spinbox = world.spawn((UiSpinBox::new(1.0, 10.0, 4.0, 1.0),));

    let group_guid = EntityGuid(500);
    let radio_group = world.spawn((group_guid, UiToggleGroup::radio("Difficulty")));
    let radio_opt = world.spawn((
        Parent(radio_group),
        UiRadioOption::new("Hard", "hard").selected(true),
    ));

    let toggle_group_guid = EntityGuid(501);
    let toggle_group = world.spawn((toggle_group_guid, UiToggleGroup::toggle_group("Filters")));
    let toggle_opt =
        world.spawn((UiRadioOption::new("Audio", "audio").with_group(toggle_group_guid),));

    assert_eq!(
        registry
            .semantics(&world, &UiWidgetContext::new(panel, &world), "UiPanel")
            .expect("panel semantics")
            .role,
        UiSemanticRole::Container
    );
    assert_eq!(
        registry
            .semantics(&world, &UiWidgetContext::new(image, &world), "UiImage")
            .expect("image semantics")
            .role,
        UiSemanticRole::Image
    );
    let txt_sem = registry
        .semantics(&world, &UiWidgetContext::new(text, &world), "UiText")
        .expect("text semantics");
    assert_eq!(txt_sem.role, UiSemanticRole::Label);
    assert_eq!(txt_sem.label, "Status Header");

    let bar_sem = registry
        .semantics(&world, &UiWidgetContext::new(bar, &world), "UiProgressBar")
        .expect("bar semantics");
    assert_eq!(bar_sem.role, UiSemanticRole::ProgressBar);
    assert_eq!(bar_sem.value.as_deref(), Some("65%"));
    assert_eq!(bar_sem.value_range, Some([0.0, 100.0, 65.0]));

    let btn_sem = registry
        .semantics(&world, &UiWidgetContext::new(button, &world), "UiButton")
        .expect("btn semantics");
    assert_eq!(btn_sem.role, UiSemanticRole::Button);
    assert_eq!(btn_sem.label, "Start Game");

    let cb_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(checkbox, &world),
            "UiCheckbox",
        )
        .expect("cb semantics");
    assert_eq!(cb_sem.role, UiSemanticRole::CheckBox);
    assert_eq!(cb_sem.checked, Some(UiSemanticChecked::True));

    let slider_sem = registry
        .semantics(&world, &UiWidgetContext::new(slider, &world), "UiSlider")
        .expect("slider semantics");
    assert_eq!(slider_sem.role, UiSemanticRole::Slider);
    assert_eq!(slider_sem.value_range, Some([0.0, 1.0, 0.5]));

    let spin_sem = registry
        .semantics(&world, &UiWidgetContext::new(spinbox, &world), "UiSpinBox")
        .expect("spinbox semantics");
    assert_eq!(spin_sem.role, UiSemanticRole::SpinBox);
    assert_eq!(spin_sem.value.as_deref(), Some("4"));
    assert_eq!(spin_sem.value_range, Some([1.0, 10.0, 4.0]));

    assert_eq!(
        registry
            .semantics(
                &world,
                &UiWidgetContext::new(radio_group, &world),
                "UiToggleGroup"
            )
            .expect("group semantics")
            .role,
        UiSemanticRole::Group
    );
    let radio_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(radio_opt, &world),
            "UiRadioOption",
        )
        .expect("radio semantics");
    assert_eq!(radio_sem.role, UiSemanticRole::RadioButton);
    assert_eq!(radio_sem.checked, Some(UiSemanticChecked::True));

    // Sibling attached to toggle_group(allow_switch_off = true) projects ToggleSwitch role.
    let toggle_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(toggle_opt, &world),
            "UiRadioOption",
        )
        .expect("toggle semantics");
    assert_eq!(toggle_sem.role, UiSemanticRole::ToggleSwitch);
    let tg_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(toggle_group, &world),
            "UiToggleGroup",
        )
        .expect("toggle_group semantics");
    assert_eq!(tg_sem.role, UiSemanticRole::Group);
    assert_eq!(tg_sem.label, "Filters");

    // Non-interactable ancestor marks semantics disabled safely.
    let blocked_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(button, &world).with_interactable(false),
            "UiButton",
        )
        .expect("blocked button semantics");
    assert!(blocked_sem.disabled);

    // Reflection read/write, equality guard, read-only rejection, and negative NaN rejection.
    assert!(matches!(
        registry.set_prop(
            &mut world,
            panel,
            "UiPanel",
            "corner_radius",
            UiPropertyValue::Float(4.0)
        ),
        Ok(UiPropWriteOutcome::Unchanged)
    ));
    assert!(matches!(
        registry.set_prop(
            &mut world,
            bar,
            "UiProgressBar",
            "fraction",
            UiPropertyValue::Float(0.2)
        ),
        Err(UiReflectionError::ReadOnlyProperty { .. })
    ));
    assert!(matches!(
        registry.set_prop(
            &mut world,
            spinbox,
            "UiSpinBox",
            "value",
            UiPropertyValue::Float(f32::NAN)
        ),
        Err(UiReflectionError::NonFiniteValue { .. })
    ));

    let _ = registry
        .set_prop(
            &mut world,
            image,
            "UiImage",
            "slice_mode",
            UiPropertyValue::Enum {
                index: 2,
                name: "NineSlice".to_string(),
            },
        )
        .expect("set enum slice mode");
    assert_eq!(
        world
            .inspect::<UiImage, _>(image, |i| i.slice_mode)
            .expect("img"),
        UiSliceMode::NineSlice
    );

    let _ = registry
        .set_prop(
            &mut world,
            text,
            "UiText",
            "alignment",
            UiPropertyValue::Enum {
                index: 2,
                name: "Right".to_string(),
            },
        )
        .expect("set enum alignment");
    assert_eq!(
        world
            .inspect::<UiText, _>(text, |t| t.alignment)
            .expect("txt"),
        UiTextAlignment::Right
    );

    // Checkbox & Slider `is_enabled`: reflection get/set, semantics disabled, style, negative type error.
    let cb = world.spawn((UiElement::default(), UiCheckbox::default()));
    let sl = world.spawn((UiElement::default(), UiSlider::default()));
    for (ent, wtype) in [(cb, "UiCheckbox"), (sl, "UiSlider")] {
        assert!(matches!(
            registry.set_prop(
                &mut world,
                ent,
                wtype,
                "is_enabled",
                UiPropertyValue::Bool(false)
            ),
            Ok(UiPropWriteOutcome::Changed { .. })
        ));
        assert_eq!(
            registry
                .get_prop(&world, ent, wtype, "is_enabled")
                .expect("get"),
            UiPropertyValue::Bool(false)
        );
        assert!(
            registry
                .semantics(&world, &UiWidgetContext::new(ent, &world), wtype)
                .expect("sem")
                .disabled
        );
        assert!(
            registry
                .set_prop(
                    &mut world,
                    ent,
                    wtype,
                    "is_enabled",
                    UiPropertyValue::Int(1)
                )
                .is_err()
        );
    }
    let disabled_style = ae_ui_core::UiResolvedWidgetStyle {
        disabled: Some(false),
        ..ae_ui_core::UiResolvedWidgetStyle::default()
    };
    registry
        .apply_style(&mut world, cb, "UiCheckbox", &disabled_style)
        .expect("style cb");
    registry
        .apply_style(&mut world, sl, "UiSlider", &disabled_style)
        .expect("style sl");
    assert!(
        world
            .inspect::<UiCheckbox, _>(cb, |c| c.is_enabled)
            .expect("cb")
    );
    assert!(
        world
            .inspect::<UiSlider, _>(sl, |s| s.is_enabled)
            .expect("sl")
    );
}

#[test]
fn exit_gate_keyboard_and_gamepad_interaction_drives_all_interactive_atomic_controls() {
    let mut driver = UiTestDriver::new(1280.0, 720.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let btn_ent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [180.0, 40.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert(btn_ent, (EntityGuid(1), UiButton::new("Play")));

    let cb_ent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 80.0], [180.0, 40.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert(cb_ent, (EntityGuid(2), UiCheckbox::default()));

    let slider_ent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 140.0], [180.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert(
        slider_ent,
        (
            EntityGuid(3),
            UiSlider {
                min: 0.0,
                max: 1.0,
                value: 0.5,
                step: Some(0.1),
                ..Default::default()
            },
        ),
    );

    let spin_ent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 200.0], [180.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert(
        spin_ent,
        (EntityGuid(4), UiSpinBox::new(0.0, 10.0, 3.0, 2.0)),
    );

    let group_ent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 260.0], [380.0, 40.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert(group_ent, (EntityGuid(10), UiToggleGroup::radio("Quality")));

    let opt_low = driver.spawn_element(
        group_ent,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [120.0, 36.0])
        },
    );
    let _ = driver.world_mut().insert(
        opt_low,
        (
            EntityGuid(11),
            UiRadioOption::new("Low", "low").selected(true),
        ),
    );

    let opt_high = driver.spawn_element(
        group_ent,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [140.0, 0.0], [120.0, 36.0])
        },
    );
    let _ = driver.world_mut().insert(
        opt_high,
        (EntityGuid(12), UiRadioOption::new("High", "high")),
    );

    // Disabled spinbox stays unfocusable.
    let disabled_spin = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [300.0, 200.0], [120.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert_one(
        disabled_spin,
        UiSpinBox {
            is_enabled: false,
            ..Default::default()
        },
    );

    let layout = driver.step_layout(canvas, &measurer).clone();
    assert!(is_node_focusable(driver.world(), spin_ent));
    assert!(is_node_focusable(driver.world(), opt_high));
    assert!(!is_node_focusable(driver.world(), disabled_spin));

    let layers = UiLayerStack::new();
    let mut focus = UiFocusManager::new();
    let p1 = LocalPlayerId(0);
    focus.set_focus(p1, Some(btn_ent), driver.world(), &layout, &layers);
    assert_eq!(focus.focused_entity(p1), Some(btn_ent));

    let mut dirty_tracker = UiDirtyTracker::default();
    let mut action_events = Vec::new();
    let mut feedback = UiFeedbackQueue::new();

    // Activate focused button via Submit.
    let btn_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty_tracker),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(btn_ent, AtomicWidgetCommand::Activate, &mut ctx)
    };
    assert!(btn_out.handled);
    assert!(matches!(
        action_events.last(),
        Some(UiActionEvent {
            trigger: UiActionTrigger::Click,
            source_guid: Some(EntityGuid(1)),
            ..
        })
    ));

    // Gamepad Down navigates cleanly from Button -> Checkbox -> Slider -> SpinBox -> Radio.
    let nav1 = step_directional_navigation(
        p1,
        UiNavDirection::Down,
        driver.world(),
        &layout,
        &mut focus,
        &layers,
        None,
    );
    assert_eq!(nav1, UiNavStepOutcome::Moved(cb_ent));

    let cb_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty_tracker),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(cb_ent, AtomicWidgetCommand::Activate, &mut ctx)
    };
    assert!(cb_out.value_changed);
    assert!(
        driver
            .world()
            .inspect::<UiCheckbox, _>(cb_ent, |c| c.is_checked)
            .expect("cb")
    );

    // Move Down to Slider and step +2 => 0.7
    let nav2 = step_directional_navigation(
        p1,
        UiNavDirection::Down,
        driver.world(),
        &layout,
        &mut focus,
        &layers,
        None,
    );
    assert_eq!(nav2, UiNavStepOutcome::Moved(slider_ent));
    let slider_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty_tracker),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(
            slider_ent,
            AtomicWidgetCommand::AdjustStep { delta_steps: 2 },
            &mut ctx,
        )
    };
    assert!(slider_out.value_changed);
    let slider_val = driver
        .world()
        .inspect::<UiSlider, _>(slider_ent, |s| s.value)
        .expect("slider");
    assert!((slider_val - 0.7).abs() < 1e-4);

    // Move Down to SpinBox and step +1 => 5.0
    let nav3 = step_directional_navigation(
        p1,
        UiNavDirection::Down,
        driver.world(),
        &layout,
        &mut focus,
        &layers,
        None,
    );
    assert_eq!(nav3, UiNavStepOutcome::Moved(spin_ent));
    let spin_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty_tracker),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(
            spin_ent,
            AtomicWidgetCommand::AdjustStep { delta_steps: 1 },
            &mut ctx,
        )
    };
    assert!(spin_out.value_changed);
    let spin_val = driver
        .world()
        .inspect::<UiSpinBox, _>(spin_ent, |s| s.value)
        .expect("spin");
    assert!((spin_val - 5.0).abs() < 1e-4);

    // Activating opt_high mutually excludes opt_low and updates group.active_option.
    let radio_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty_tracker),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(opt_high, AtomicWidgetCommand::Activate, &mut ctx)
    };
    assert!(radio_out.handled);
    assert!(radio_out.value_changed);
    assert_eq!(radio_out.deselected_siblings, vec![opt_low]);
    assert!(
        !driver
            .world()
            .inspect::<UiRadioOption, _>(opt_low, |o| o.is_selected)
            .expect("opt_low")
    );
    assert!(
        driver
            .world()
            .inspect::<UiRadioOption, _>(opt_high, |o| o.is_selected)
            .expect("opt_high")
    );
    assert_eq!(
        driver
            .world()
            .inspect::<UiToggleGroup, _>(group_ent, |g| g.active_option)
            .expect("group"),
        Some(EntityGuid(12))
    );

    // Clicking already-selected strict radio option keeps it selected (no switch off).
    let reclick_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty_tracker),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(opt_high, AtomicWidgetCommand::Activate, &mut ctx)
    };
    assert!(!reclick_out.value_changed);

    // Negative check: CanvasGroup with interactable = false blocks interaction on disabled_spin / canvas tree.
    let _ = driver.world_mut().insert_one(
        btn_ent,
        UiCanvasGroup {
            interactable: false,
            ..Default::default()
        },
    );
    let blocked_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty_tracker),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(btn_ent, AtomicWidgetCommand::Activate, &mut ctx)
    };
    assert!(!blocked_out.handled);
    assert!(
        feedback
            .drain()
            .any(|ev| matches!(ev, UiFeedbackEvent::PlaySound { .. }))
    );
}

#[test]
fn exit_gate_style_cascade_updates_all_atomic_widget_types_deterministically() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut theme = UiThemeAsset::new("atomic_theme", UiThemeMode::Dark);
    theme.insert_token("accent", UiTokenValue::Color([0.90, 0.25, 0.20, 1.0]));
    theme.insert_token("surface", UiTokenValue::Color([0.12, 0.14, 0.19, 1.0]));
    theme.insert_token("border", UiTokenValue::Color([0.40, 0.50, 0.65, 1.0]));
    theme.insert_token("radius", UiTokenValue::Float(9.0));
    theme.insert_token("font_lg", UiTokenValue::Float(22.0));

    let mut sheet = UiStyleSheetAsset::new("atomic_styles");
    sheet.add_rule(
        "Panel",
        vec![
            UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::TokenRef("$surface".to_string()),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::BorderColor,
                value: UiStyleDeclValue::TokenRef("$border".to_string()),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::CornerRadius,
                value: UiStyleDeclValue::TokenRef("$radius".to_string()),
            },
        ],
    );
    sheet.add_rule(
        "Text",
        vec![
            UiStyleRuleDecl {
                property: UiStyleProperty::ForegroundColor,
                value: UiStyleDeclValue::TokenRef("$accent".to_string()),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::FontSize,
                value: UiStyleDeclValue::TokenRef("$font_lg".to_string()),
            },
        ],
    );
    sheet.add_rule(
        "Button.primary",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("$accent".to_string()),
        }],
    );
    sheet.add_rule(
        "ProgressBar",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::ForegroundColor,
            value: UiStyleDeclValue::TokenRef("$accent".to_string()),
        }],
    );
    sheet.add_rule(
        "Slider",
        vec![
            UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::TokenRef("$surface".to_string()),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::ForegroundColor,
                value: UiStyleDeclValue::TokenRef("$accent".to_string()),
            },
        ],
    );
    sheet.add_rule(
        "SpinBox",
        vec![
            UiStyleRuleDecl {
                property: UiStyleProperty::ForegroundColor,
                value: UiStyleDeclValue::TokenRef("$accent".to_string()),
            },
            UiStyleRuleDecl {
                property: UiStyleProperty::BorderColor,
                value: UiStyleDeclValue::TokenRef("$border".to_string()),
            },
        ],
    );
    sheet.add_rule(
        "Checkbox",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::ForegroundColor,
            value: UiStyleDeclValue::TokenRef("$accent".to_string()),
        }],
    );
    sheet.add_rule(
        "RadioOption",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::ForegroundColor,
            value: UiStyleDeclValue::TokenRef("$accent".to_string()),
        }],
    );

    let mut style_engine = UiStyleEngine::new();
    style_engine.set_theme(theme).expect("valid theme");
    style_engine.upsert_stylesheet(sheet).expect("valid sheet");

    let mut world = World::new();
    let panel = world.spawn((UiPanel::default(), UiStyleRef::new("UiPanel")));
    let label = world.spawn((UiText::new("Hi", 12.0), UiStyleRef::new("UiText")));
    let btn = world.spawn((
        UiButton::new("Go"),
        UiStyleRef::new("UiButton").with_class("primary"),
    ));
    let bar = world.spawn((UiProgressBar::default(), UiStyleRef::new("UiProgressBar")));
    let slider = world.spawn((UiSlider::default(), UiStyleRef::new("UiSlider")));
    let spin = world.spawn((UiSpinBox::default(), UiStyleRef::new("UiSpinBox")));
    let cb = world.spawn((UiCheckbox::default(), UiStyleRef::new("UiCheckbox")));
    let radio = world.spawn((
        UiRadioOption::new("Opt", "opt"),
        UiStyleRef::new("UiRadioOption"),
    ));

    let mut dirty = UiDirtyTracker::default();
    let report = style_engine.apply_cascade_to_world(
        &mut world,
        &registry,
        Some(&mut dirty),
        UiLayoutDirection::Ltr,
    );
    assert_eq!(report.entities_evaluated, 8);
    assert_eq!(report.entities_updated, 8);

    let accent = [0.90, 0.25, 0.20, 1.0];
    let surface = [0.12, 0.14, 0.19, 1.0];
    assert_eq!(
        world
            .inspect::<UiPanel, _>(panel, |p| (p.background_color, p.corner_radius))
            .expect("panel"),
        (surface, 9.0)
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(label, |t| (t.color, t.font_size))
            .expect("text"),
        (accent, 22.0)
    );
    assert_eq!(
        world
            .inspect::<UiButton, _>(btn, |b| b.normal_color)
            .expect("btn"),
        accent
    );
    assert_eq!(
        world
            .inspect::<UiProgressBar, _>(bar, |p| p.fill_color)
            .expect("bar"),
        accent
    );
    assert_eq!(
        world
            .inspect::<UiSlider, _>(slider, |s| (s.track_color, s.thumb_color))
            .expect("slider"),
        (surface, accent)
    );
    assert_eq!(
        world
            .inspect::<UiSpinBox, _>(spin, |s| s.text_color)
            .expect("spin"),
        accent
    );
    assert_eq!(
        world
            .inspect::<UiCheckbox, _>(cb, |c| c.check_color)
            .expect("cb"),
        accent
    );
    assert_eq!(
        world
            .inspect::<UiRadioOption, _>(radio, |r| r.check_color)
            .expect("radio"),
        accent
    );
}
