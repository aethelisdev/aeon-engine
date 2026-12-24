// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exit-Gate verification for `U3.3b`:
//! 1. Atomic `UiTextInput` full IME, selection, `UiClipboard`, `is_password`, and word-wrap layout.
//! 2. Composite `UiColorPicker` inner template nodes' CSS cascade & `semantics()` projection plus
//!    bidirectional `HSV <-> RGB <-> Alpha <-> Hex` child sync.

use crate::{
    AtomicWidgetCommand, AtomicWidgetInteractionContext, TextInputDispatchContext, UiSemanticRole,
    UiWidgetContext, build_color_picker_template, dispatch_atomic_widget_command,
    dispatch_text_input_command, register_atomic_widgets, spawn_color_picker_subtree,
    sync_color_picker_from_child, sync_color_picker_to_subtree,
};
use ae_plugin_api::{
    EntityGuid, UiAnchor, UiCanvas, UiColorPicker, UiColorPickerMode, UiElement, UiLayoutDirection,
    UiLayoutGroup, UiLayoutType, UiPanel, UiSlider, UiTextInput,
};
use ae_ui_core::dirty::UiDirtyTracker;
use ae_ui_core::reflection::{UiPropertyValue, UiReflectionError, UiWidgetRegistry};
use ae_ui_core::text_edit::{UiCaretMotion, UiImeEvent, UiTextEditState, UiTextInputCommand};
use ae_ui_core::traits::{
    MemoryClipboard, MonospaceMockTextMeasurer, UiClipboard, UiFeedbackQueue,
};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};
use ae_ui_flow::layers::is_node_focusable;
use ae_ui_reactive::style::{
    UiStyleDeclValue, UiStyleEngine, UiStyleProperty, UiStyleRuleDecl, UiStyleSheetAsset,
    UiThemeAsset, UiThemeMode, UiTokenValue,
};
use ae_ui_test::test_driver::UiTestDriver;

#[test]
fn exit_gate_text_input_ime_clipboard_password_and_word_wrap_layout() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut driver = UiTestDriver::new(800.0, 600.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    // 1. Word-wrapped multiline UiTextInput inside flow column measures taller height dynamically.
    let flow_panel = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [100.0, 300.0])
        },
    );
    let _ = driver.world_mut().insert_one(
        flow_panel,
        UiLayoutGroup {
            layout_type: UiLayoutType::Vertical,
            spacing: 4.0,
            padding: [0.0; 4],
        },
    );
    let wrap_input = driver.spawn_element(
        flow_panel,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 0.0]),
    );
    let _ = driver.world_mut().insert(
        wrap_input,
        (
            EntityGuid(700),
            UiTextInput {
                text: "Aeon Engine word wrapping test input".to_string(),
                multiline: true,
                word_wrap: true,
                font_size: 16.0,
                ..Default::default()
            },
        ),
    );
    // Single-line short input for comparison
    let single_input = driver.spawn_element(
        flow_panel,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 0.0]),
    );
    let _ = driver.world_mut().insert(
        single_input,
        (
            EntityGuid(701),
            UiTextInput {
                text: "One line".to_string(),
                multiline: false,
                word_wrap: false,
                font_size: 16.0,
                ..Default::default()
            },
        ),
    );

    let mut clipboard = MemoryClipboard::default();
    let mut dirty = UiDirtyTracker::default();
    let mut events = Vec::new();
    let mut feedback = UiFeedbackQueue::new();

    // IME preedit followed by UTF-8 commit + Submit on multiline wrapped field.
    {
        let mut ctx = TextInputDispatchContext {
            world: driver.world_mut(),
            clipboard: &mut clipboard,
            dirty_tracker: Some(&mut dirty),
            action_events: &mut events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        let pre = dispatch_text_input_command(
            wrap_input,
            UiTextInputCommand::Ime(UiImeEvent::Preedit {
                text: "nihon".to_string(),
                cursor_bytes: Some((0, 5)),
            }),
            &mut ctx,
        );
        assert!(!pre.changed);
        let commit = dispatch_text_input_command(
            wrap_input,
            UiTextInputCommand::Ime(UiImeEvent::Commit(" 日本".to_string())),
            &mut ctx,
        );
        assert!(commit.changed);
    }

    assert!(
        dirty
            .record_for(wrap_input)
            .is_some_and(|r| r.flags.layout_dirty)
    );

    let layout = driver.step_layout(canvas, &measurer).clone();
    let wrap_rect = layout.get(wrap_input).expect("wrap rect").rect;
    let single_rect = layout.get(single_input).expect("single rect").rect;
    assert!(
        wrap_rect.height() > single_rect.height() * 1.5,
        "wrapped multiline UiTextInput ({}) must grow taller than single-line ({})",
        wrap_rect.height(),
        single_rect.height()
    );

    // 2. Password mode masks UiSemantics::value and rejects Copy/Cut to OS clipboard.
    let pw_input = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 320.0], [180.0, 36.0])
        },
    );
    let _ = driver.world_mut().insert(
        pw_input,
        (
            EntityGuid(702),
            UiTextInput {
                text: "hunter2".to_string(),
                is_password: true,
                ..Default::default()
            },
        ),
    );
    assert!(is_node_focusable(driver.world(), pw_input));

    clipboard.set_text("safe_prior_clip");
    {
        let mut ctx = TextInputDispatchContext {
            world: driver.world_mut(),
            clipboard: &mut clipboard,
            dirty_tracker: Some(&mut dirty),
            action_events: &mut events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        let _ = dispatch_text_input_command(pw_input, UiTextInputCommand::SelectAll, &mut ctx);
        let _ = dispatch_text_input_command(pw_input, UiTextInputCommand::Copy, &mut ctx);
        let _ = dispatch_text_input_command(
            pw_input,
            UiTextInputCommand::MoveCaret {
                motion: UiCaretMotion::End,
                extend_selection: false,
            },
            &mut ctx,
        );
        let submit = dispatch_text_input_command(pw_input, UiTextInputCommand::Submit, &mut ctx);
        assert!(submit.submitted);
    }
    assert_eq!(clipboard.get_text().as_deref(), Some("safe_prior_clip"));
    assert!(
        events
            .iter()
            .any(|e| e.source_guid == Some(EntityGuid(702)) && e.trigger == UiActionTrigger::Submit)
    );

    let pw_sem = registry
        .semantics(
            driver.world(),
            &UiWidgetContext::new(pw_input, driver.world()),
            "UiTextInput",
        )
        .expect("pw semantics");
    assert_eq!(pw_sem.role, UiSemanticRole::TextInput);
    assert_eq!(pw_sem.value.as_deref(), Some("•••••••"));
    assert!(driver.world().has::<UiTextEditState>(pw_input));

    // Negative check: disabled text input rejects edits and loses focusability.
    if let Ok(pw) = driver.world_mut().get_mut::<UiTextInput>(pw_input) {
        pw.is_enabled = false;
    }
    assert!(!is_node_focusable(driver.world(), pw_input));
    let blocked_edit = {
        let mut ctx = TextInputDispatchContext {
            world: driver.world_mut(),
            clipboard: &mut clipboard,
            dirty_tracker: Some(&mut dirty),
            action_events: &mut events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_text_input_command(
            pw_input,
            UiTextInputCommand::InsertText("blocked".to_string()),
            &mut ctx,
        )
    };
    assert!(!blocked_edit.changed);
}

#[test]
fn exit_gate_color_picker_sub_template_cascade_and_semantics_projection() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let tpl = build_color_picker_template();
    tpl.validate()
        .expect("built-in color picker template validates");
    assert_eq!(tpl.exposed_props.len(), 3);

    let mut driver = UiTestDriver::new(1024.0, 768.0);
    let canvas = driver.spawn_canvas(UiCanvas::default());
    let picker_ent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [40.0, 40.0], [260.0, 260.0])
        },
    );
    let _ = driver.world_mut().insert(
        picker_ent,
        (
            EntityGuid(800),
            UiColorPicker::new("Accent Tint", [1.0, 0.0, 0.0, 1.0]),
        ),
    );

    let subtree =
        spawn_color_picker_subtree(driver.world_mut(), picker_ent).expect("spawn subtree");
    assert_eq!(
        driver
            .world()
            .inspect::<UiTextInput, _>(subtree.hex_input, |h| h.text.clone())
            .expect("hex"),
        "#FF0000FF"
    );

    // Sub-nodes project authentic AccessKit semantic roles individually through registry!
    let host_sem = registry
        .semantics(
            driver.world(),
            &UiWidgetContext::new(picker_ent, driver.world()),
            "UiColorPicker",
        )
        .expect("picker semantics");
    assert_eq!(host_sem.role, UiSemanticRole::ColorPicker);
    assert_eq!(host_sem.label, "Accent Tint");
    assert_eq!(host_sem.value.as_deref(), Some("#FF0000FF"));

    assert_eq!(
        registry
            .semantics(
                driver.world(),
                &UiWidgetContext::new(subtree.swatch_entity, driver.world()),
                "UiPanel"
            )
            .expect("swatch")
            .role,
        UiSemanticRole::Container
    );
    assert_eq!(
        registry
            .semantics(
                driver.world(),
                &UiWidgetContext::new(subtree.hue_slider, driver.world()),
                "UiSlider"
            )
            .expect("hue")
            .role,
        UiSemanticRole::Slider
    );
    assert_eq!(
        registry
            .semantics(
                driver.world(),
                &UiWidgetContext::new(subtree.hex_input, driver.world()),
                "UiTextInput"
            )
            .expect("hex")
            .role,
        UiSemanticRole::TextInput
    );

    // CSS cascade targets sub-template classes directly (`.color-picker > .cp-channel-h`, `.cp-hex-input`).
    let mut theme = UiThemeAsset::new("cp_theme", UiThemeMode::Dark);
    theme.insert_token("cp.thumb", UiTokenValue::Color([0.95, 0.85, 0.20, 1.0]));
    theme.insert_token("cp.bg", UiTokenValue::Color([0.14, 0.16, 0.22, 1.0]));

    let mut sheet = UiStyleSheetAsset::new("cp_sheet");
    sheet.add_rule(
        ".color-picker > .cp-channel-h",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::ForegroundColor,
            value: UiStyleDeclValue::TokenRef("$cp.thumb".to_string()),
        }],
    );
    sheet.add_rule(
        ".color-picker > .cp-hex-input",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("$cp.bg".to_string()),
        }],
    );

    let mut styles = UiStyleEngine::new();
    styles.set_theme(theme).expect("theme");
    styles.upsert_stylesheet(sheet).expect("sheet");

    let mut dirty = UiDirtyTracker::default();
    let cascade_report = styles.apply_cascade_to_world(
        driver.world_mut(),
        &registry,
        Some(&mut dirty),
        UiLayoutDirection::Ltr,
    );
    assert!(cascade_report.entities_updated >= 2);
    assert_eq!(
        driver
            .world()
            .inspect::<UiSlider, _>(subtree.hue_slider, |s| s.thumb_color)
            .expect("hue thumb"),
        [0.95, 0.85, 0.20, 1.0]
    );
    assert_eq!(
        driver
            .world()
            .inspect::<UiTextInput, _>(subtree.hex_input, |i| i.background_color)
            .expect("hex bg"),
        [0.14, 0.16, 0.22, 1.0]
    );

    // Bidirectional child-to-parent sync: stepping Green slider updates picker, Hex, and Swatch!
    let mut action_events: Vec<UiActionEvent> = Vec::new();
    let mut feedback = UiFeedbackQueue::new();
    if let Ok(picker) = driver.world_mut().get_mut::<UiColorPicker>(picker_ent) {
        picker.mode = UiColorPickerMode::Rgb;
    }
    let _ = sync_color_picker_to_subtree(driver.world_mut(), picker_ent, Some(&mut dirty));

    if let Ok(g_slider) = driver.world_mut().get_mut::<UiSlider>(subtree.green_slider) {
        g_slider.step = Some(1.0);
    }
    let step_out = {
        let mut ctx = AtomicWidgetInteractionContext {
            world: driver.world_mut(),
            dirty_tracker: Some(&mut dirty),
            action_events: &mut action_events,
            feedback_queue: &mut feedback,
            player_index: 0,
        };
        dispatch_atomic_widget_command(
            subtree.green_slider,
            AtomicWidgetCommand::AdjustStep { delta_steps: 1 },
            &mut ctx,
        )
    };
    assert!(step_out.value_changed);
    assert!(sync_color_picker_from_child(
        driver.world_mut(),
        subtree.green_slider,
        Some(&mut dirty),
        &mut action_events,
    ));
    assert_eq!(
        driver
            .world()
            .inspect::<UiTextInput, _>(subtree.hex_input, |i| i.text.clone())
            .expect("updated hex"),
        "#FFFF00FF"
    );
    assert_eq!(
        driver
            .world()
            .inspect::<UiPanel, _>(subtree.swatch_entity, |p| p.background_color)
            .expect("swatch"),
        [1.0, 1.0, 0.0, 1.0]
    );

    // Negative reflection check on malformed hex write via UiWidgetRegistry.
    assert!(matches!(
        registry.set_prop(
            driver.world_mut(),
            picker_ent,
            "UiColorPicker",
            "hex",
            UiPropertyValue::Text("not-a-color".to_string())
        ),
        Err(UiReflectionError::InvalidValueFormat { .. })
    ));
}
