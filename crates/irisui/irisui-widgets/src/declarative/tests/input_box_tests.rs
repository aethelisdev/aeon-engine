// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Unit Tests for Declarative Input Box Layout & Caret Positioning (`irisui-widgets::declarative::tests::input_box_tests`)

use crate::declarative::{UiScope, widget::Toolbar};
use irisui_core::{Rect, UiTree, WidgetRole};

#[test]
fn test_input_box_tagged_with_icon_and_caret_layout() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let mut scope = UiScope::new(&mut tree, root);
    let tag = 0x5002;

    let _tb_resp = Toolbar::new("TestTb")
        .height(34.0)
        .tag(0x1000)
        .background(irisui_core::Color::BLACK)
        .show(&mut scope, |tb| {
            let props = crate::declarative::scope::InputBoxProps::new(
                "",
                "Search logs...",
                210.0,
                true,
                true,
            )
            .with_icon(irisui_core::UiIcon::Glyph("🔍"));
            tb.input_box_tagged(&props, tag);
        });

    let bounds = Rect::new(0.0, 0.0, 400.0, 34.0);
    scope.finish_layout(bounds);

    let box_id = tree.find_node_by_tag(tag).expect("Box node exists");
    let box_node = tree.get(box_id).expect("Box node exists");
    assert_eq!(box_node.computed_rect.width, 210.0);
    assert_eq!(box_node.computed_rect.height, 24.0);
    assert_eq!(box_node.tag, tag);

    // 3 children: Icon, Text, Caret
    assert_eq!(box_node.children.len(), 3);
    let icon_node = tree.get(box_node.children[0]).expect("Icon node");
    assert_eq!(icon_node.role, WidgetRole::TextInputIcon);
    assert_eq!(icon_node.computed_rect.width, 14.0);
    assert_eq!(icon_node.computed_rect.x, box_node.computed_rect.x + 7.0);

    let text_node = tree.get(box_node.children[1]).expect("Text node");
    assert_eq!(text_node.text.as_deref(), Some("Search logs..."));
    // Since caret is at 0.0 and focused, text is slightly adjusted to the right
    assert!(text_node.computed_rect.x > icon_node.computed_rect.right());

    let caret_node = tree.get(box_node.children[2]).expect("Caret node");
    assert_eq!(caret_node.role, WidgetRole::TextInputCaret);
    assert_eq!(caret_node.computed_rect.width, 1.5);
    assert_eq!(caret_node.computed_rect.height, 14.0); // (24.0 - 10.0)
    assert!(caret_node.computed_rect.x <= text_node.computed_rect.x);
}

#[test]
fn test_input_box_tagged_cursor_byte_idx_caret_positioning() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let mut scope = UiScope::new(&mut tree, root);
    let tag = 0x5003;

    let _tb_resp = Toolbar::new("TestTb2")
        .height(34.0)
        .tag(0x1000)
        .background(irisui_core::Color::BLACK)
        .show(&mut scope, |tb| {
            let props = crate::declarative::scope::InputBoxProps::new(
                "Hello World",
                "Search...",
                210.0,
                true,
                true,
            )
            .with_icon(irisui_core::UiIcon::Glyph("🔍"))
            .with_cursor_byte_idx(5);
            tb.input_box_tagged(&props, tag);
        });

    let bounds = Rect::new(0.0, 0.0, 400.0, 34.0);
    scope.finish_layout(bounds);

    let box_id = tree.find_node_by_tag(tag).expect("Box node exists");
    let box_node = tree.get(box_id).expect("Box node exists");
    let text_node = tree.get(box_node.children[1]).expect("Text node");
    let caret_node = tree.get(box_node.children[2]).expect("Caret node");

    let expected_offset = crate::declarative::scope::measure_text_advance("Hello", 11.0);
    let text_start = text_node.computed_rect.x;
    assert_eq!(caret_node.computed_rect.x, text_start + expected_offset);
}

#[test]
fn test_input_box_tagged_long_text_clipping_and_visible_slice() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let mut scope = UiScope::new(&mut tree, root);
    let tag = 0x5004;

    let long_text = "fgdgfdhfhfdhhhhfdhfdhfdhfdhfdhfdhfdhfdhfdffdhfdhfdhfdhdf";
    Toolbar::new("TestTb3")
        .height(34.0)
        .tag(0x1000)
        .background(irisui_core::Color::BLACK)
        .show(&mut scope, |tb| {
            let props = crate::declarative::scope::InputBoxProps::new(
                long_text,
                "Search...",
                180.0,
                true,
                true,
            )
            .with_icon(irisui_core::UiIcon::Glyph("🔍"))
            .with_clear_tag(0x9999);
            tb.input_box_tagged(&props, tag);
        });

    let bounds = Rect::new(0.0, 0.0, 400.0, 34.0);
    scope.finish_layout(bounds);

    let box_id = tree.find_node_by_tag(tag).expect("Box node exists");
    let box_node = tree.get(box_id).expect("Box node exists");
    assert!(box_node.style.clip_children, "Input box must clip children");

    // Children: Icon (0), Text (1), Caret (2), ClearButton (3)
    assert_eq!(box_node.children.len(), 4);
    let icon_node = tree.get(box_node.children[0]).expect("Icon node");
    let text_node = tree.get(box_node.children[1]).expect("Text node");
    let caret_node = tree.get(box_node.children[2]).expect("Caret node");
    let clear_node = tree.get(box_node.children[3]).expect("Clear node");

    // Max visible text space = 180 - 26 (icon) - 24 (clear) = 130
    let _text_start_x = icon_node.computed_rect.right() + 5.0; // 7 + 14 + 5 = 26.0 relative to box
    assert!(text_node.computed_rect.x >= box_node.computed_rect.x + 25.0);
    assert!(caret_node.computed_rect.x >= text_node.computed_rect.x);
    // Caret must strictly not overflow past the clear button
    assert!(caret_node.computed_rect.right() <= clear_node.computed_rect.x);
    // Displayed text must be sliced so it fits within the visible width
    let displayed_text = text_node.text.as_deref().unwrap_or("");
    assert!(displayed_text.len() < long_text.len());
    assert!(long_text.ends_with(displayed_text));
}

#[test]
fn test_text_input_first_click_selects_all_and_selection_capsule() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let tag = 0x9001;
    let mut text = "Dynamic Cube".to_owned();

    // Frame 1: Click on the text input
    tree.event_state.frame_clicked_tag = Some(tag);
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.text_input_with_width_tagged("Name", tag, 200.0, &mut text);
        assert!(resp.clicked());
    }

    let box_id = tree.find_node_by_tag(tag).expect("Box node must exist");
    let box_node = tree.get(box_id).expect("Box node must exist");

    // Must be in active text edit mode with all selected
    let edit = tree.event_state.active_text_edit.as_ref().unwrap();
    assert_eq!(edit.tag, tag);
    assert_eq!(edit.buffer, text);
    assert_eq!(edit.cursor_byte_idx, text.len());
    assert_eq!(edit.selection, Some((0, text.len())));

    // Must contain a SelectionCapsule child
    let has_selection_capsule = box_node.children.iter().any(|&child_id| {
        tree.get(child_id)
            .is_some_and(|n| n.name.as_deref() == Some("SelectionCapsule"))
    });
    assert!(
        has_selection_capsule,
        "First click must create SelectionCapsule"
    );

    // Caret must be rendered while focused to provide clear typing UX
    let has_caret = box_node.children.iter().any(|&child_id| {
        tree.get(child_id)
            .is_some_and(|n| n.name.as_deref() == Some("TextInputCaret"))
    });
    assert!(
        has_caret,
        "Caret must be rendered when text input is focused on first click"
    );
}

#[test]
fn test_text_input_arrow_keys_switch_to_caret_mode() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let tag = 0x9002;
    let mut text = "Dynamic Cube".to_owned();

    // Step 1: Simulate active all-selected state
    tree.event_state
        .start_text_edit(None, tag, &text, text.len(), Some((0, text.len())));

    // Step 2: Press ArrowLeft
    tree.event_state.frame_key = Some(irisui_core::event::KeyCode::ArrowLeft);
    tree.event_state.frame_key_pressed = true;

    {
        let mut scope = UiScope::new(&mut tree, root);
        let _resp = scope.text_input_with_width_tagged("Name", tag, 200.0, &mut text);
    }

    // ArrowLeft on all-selected should clear selection and collapse cursor to 0
    let edit = tree.event_state.active_text_edit.as_ref().unwrap();
    assert_eq!(edit.tag, tag);
    assert_eq!(edit.buffer, text);
    assert_eq!(edit.cursor_byte_idx, 0);
    assert_eq!(edit.selection, None);

    let box_id = tree.find_node_by_tag(tag).expect("Box node must exist");
    let box_node = tree.get(box_id).expect("Box node must exist");

    // SelectionCapsule must be gone
    let has_selection_capsule = box_node.children.iter().any(|&child_id| {
        tree.get(child_id)
            .is_some_and(|n| n.name.as_deref() == Some("SelectionCapsule"))
    });
    assert!(
        !has_selection_capsule,
        "SelectionCapsule must disappear after arrow press"
    );

    // TextInputCaret must be visible
    let has_caret = box_node.children.iter().any(|&child_id| {
        tree.get(child_id)
            .is_some_and(|n| n.name.as_deref() == Some("TextInputCaret"))
    });
    assert!(has_caret, "TextInputCaret must appear in cursor mode");
}

#[test]
fn test_text_input_typing_overwrites_all_selected() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let tag = 0x9003;
    let mut text = "Dynamic Cube".to_owned();

    // All selected state
    tree.event_state
        .start_text_edit(None, tag, &text, text.len(), Some((0, text.len())));

    // Type character 'A'
    tree.event_state.frame_text_input = Some("A".to_owned());
    tree.event_state.frame_key_pressed = true;

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.text_input_with_width_tagged("Name", tag, 200.0, &mut text);
        assert!(resp.changed(), "Typing must emit changed event");
    }

    // Text must now be overwritten to "A", cursor at 1, selection = None
    assert_eq!(text, "A");
    let edit = tree.event_state.active_text_edit.as_ref().unwrap();
    assert_eq!(edit.tag, tag);
    assert_eq!(edit.buffer, "A");
    assert_eq!(edit.cursor_byte_idx, 1);
    assert_eq!(edit.selection, None);
}

#[test]
fn test_text_input_enter_submits_and_clears_focus() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let tag = 0x9004;
    let mut text = "Dynamic Cube".to_owned();

    tree.event_state
        .start_text_edit(None, tag, &text, text.len(), None);

    // Press Enter
    tree.event_state.frame_key = Some(irisui_core::event::KeyCode::Enter);
    tree.event_state.frame_key_pressed = true;

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.text_input_with_width_tagged("Name", tag, 200.0, &mut text);
        assert!(resp.submitted(), "Pressing Enter must emit submitted flag");
    }

    // Focus and active text edit must be cleared
    assert!(tree.event_state.focused.is_none());
    assert!(tree.event_state.focused_tag.is_none());
    assert!(tree.event_state.active_text_edit.is_none());
}

#[test]
fn test_input_box_custom_caret_color() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let mut scope = UiScope::new(&mut tree, root);
    let tag = 0x5009;
    let custom_color = irisui_core::Color::rgba(1.0, 0.5, 0.0, 1.0);

    let props = crate::declarative::scope::InputBoxProps::new(
        "Test text",
        "Placeholder",
        200.0,
        true,
        true,
    )
    .with_caret_color(custom_color);

    scope.input_box_tagged(&props, tag);

    let box_id = tree.find_node_by_tag(tag).expect("Box node exists");
    let box_node = tree.get(box_id).expect("Box node exists");

    let caret_id = box_node
        .children
        .iter()
        .copied()
        .find(|&id| {
            tree.get(id)
                .is_some_and(|n| n.role == WidgetRole::TextInputCaret)
        })
        .expect("Caret node must exist");

    let caret_node = tree.get(caret_id).expect("Caret node exists");
    assert_eq!(caret_node.style.background_color, custom_color);
}

#[test]
fn test_input_box_tagged_live_typing_and_clear() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let tag = 0x5010;
    let clear_tag = 0x5011;

    // Step 1: Initial render with empty query
    let props = crate::declarative::scope::InputBoxProps::new("", "Search...", 200.0, false, false)
        .with_clear_tag(clear_tag);

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.input_box_tagged(&props, tag);
    }

    // Step 2: Click on input box to focus and start text edit
    let box_id = tree.find_node_by_tag(tag).expect("Box node exists");
    tree.event_state.frame_clicked_id = Some(box_id);
    tree.event_state.frame_clicked_tag = Some(tag);

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.input_box_tagged(&props, tag);
        assert!(resp.clicked());
    }

    assert_eq!(tree.event_state.focused_tag, Some(tag));
    assert!(tree.event_state.active_text_edit.is_some());
    assert_eq!(tree.event_state.text_edit_buffer(tag), Some(""));

    // Step 3: Type character 'A'
    tree.clear_frame_clicks();
    tree.event_state.frame_text_input = Some("A".to_owned());
    tree.event_state.frame_key_pressed = true;

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.input_box_tagged(&props, tag);
        assert!(resp.changed(), "Typing must emit changed response flag");
    }

    assert_eq!(tree.event_state.text_edit_buffer(tag), Some("A"));
    assert_eq!(tree.event_state.text_edit_cursor(tag), Some(1));

    // Step 4: Type character 's'
    tree.clear_frame_clicks();
    tree.event_state.frame_text_input = Some("s".to_owned());
    tree.event_state.frame_key_pressed = true;

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.input_box_tagged(&props, tag);
        assert!(resp.changed());
    }

    assert_eq!(tree.event_state.text_edit_buffer(tag), Some("As"));
    assert_eq!(tree.event_state.text_edit_cursor(tag), Some(2));

    // Step 5: Click clear button (clear_tag)
    tree.clear_frame_clicks();
    tree.event_state.frame_clicked_tag = Some(clear_tag);

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.input_box_tagged(&props, tag);
        assert!(
            resp.changed(),
            "Clicking clear must wipe buffer and emit changed"
        );
    }

    assert_eq!(tree.event_state.text_edit_buffer(tag), Some(""));
    assert_eq!(tree.event_state.text_edit_cursor(tag), Some(0));
}

#[test]
fn test_input_box_autonomous_clipboard_shortcuts() {
    let _guard = crate::input::CLIPBOARD_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root exists");
    let mut text_buffer = "Hello Aeon".to_owned();

    let input_id;
    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.text_input("Type here...", &mut text_buffer);
        input_id = resp.id;
    }

    let input_rect = Rect::new(10.0, 10.0, 200.0, 30.0);
    if let Some(node) = tree.get_mut(input_id) {
        node.computed_rect = input_rect;
    }

    // 1. Click input: MouseDown + MouseUp on input -> Gains keyboard focus
    let click_pt = irisui_core::Point::new(20.0, 20.0);
    tree.dispatch_event(&irisui_core::UiEvent::MouseDown {
        button: irisui_core::MouseButton::Left,
        point: click_pt,
    });
    tree.dispatch_event(&irisui_core::UiEvent::MouseUp {
        button: irisui_core::MouseButton::Left,
        point: click_pt,
    });

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.text_input("Type here...", &mut text_buffer);
        assert!(resp.clicked());
        assert!(resp.focused());
    }

    // 2. Dispatch Ctrl+A (Select All)
    let ctrl_a_ev = irisui_core::UiEvent::KeyboardInput {
        key: irisui_core::KeyCode::Character('a'),
        text: Some("a".to_owned()),
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    };
    let res = tree.dispatch_event(&ctrl_a_ev);
    assert!(res.is_consumed());

    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.text_input("Type here...", &mut text_buffer);
        let active_edit = tree.event_state.active_text_edit.as_ref().unwrap();
        assert!(
            active_edit.selection.is_some(),
            "Ctrl+A must set active selection"
        );
    }

    // 3. Dispatch Ctrl+C (Copy)
    let ctrl_c_ev = irisui_core::UiEvent::KeyboardInput {
        key: irisui_core::KeyCode::Character('c'),
        text: Some("c".to_owned()),
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    };
    let res_c = tree.dispatch_event(&ctrl_c_ev);
    assert!(res_c.is_consumed());

    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = scope.text_input("Type here...", &mut text_buffer);
    }
    // Verify clipboard content via crate::input::get_clipboard_text
    assert_eq!(
        crate::input::get_clipboard_text().as_deref(),
        Some("Hello Aeon"),
        "Ctrl+C must copy full text buffer to SystemClipboard"
    );

    // 4. Dispatch Ctrl+X (Cut)
    let ctrl_x_ev = irisui_core::UiEvent::KeyboardInput {
        key: irisui_core::KeyCode::Character('x'),
        text: Some("x".to_owned()),
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    };
    let res_x = tree.dispatch_event(&ctrl_x_ev);
    assert!(res_x.is_consumed());

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.text_input("Type here...", &mut text_buffer);
        assert!(resp.changed(), "Ctrl+X must change text buffer");
        assert_eq!(
            text_buffer, "",
            "Ctrl+X must clear buffer when all selected"
        );
    }
    assert_eq!(
        crate::input::get_clipboard_text().as_deref(),
        Some("Hello Aeon"),
        "Ctrl+X must copy cut content to SystemClipboard"
    );

    // 5. Dispatch Ctrl+V (Paste)
    let ctrl_v_ev = irisui_core::UiEvent::KeyboardInput {
        key: irisui_core::KeyCode::Character('v'),
        text: Some("v".to_owned()),
        is_pressed: true,
        ctrl_held: true,
        shift_held: false,
    };
    let res_v = tree.dispatch_event(&ctrl_v_ev);
    assert!(res_v.is_consumed());

    {
        let mut scope = UiScope::new(&mut tree, root);
        let resp = scope.text_input("Type here...", &mut text_buffer);
        assert!(resp.changed(), "Ctrl+V must change text buffer");
        assert_eq!(
            text_buffer, "Hello Aeon",
            "Ctrl+V must paste copied text from SystemClipboard into buffer"
        );
    }
}

#[test]
fn test_process_text_input_keys_edge_cases_and_utf8() {
    use crate::declarative::scope::input_box::interaction::{
        TextInputKeyContext, process_text_input_keys,
    };
    use irisui_core::KeyCode;
    use irisui_core::dispatch::undo::TextUndoStack;

    let mut text = "Motor Testi".to_owned();
    let mut cursor = text.len();
    let mut selection = None;
    let mut undo_stack = TextUndoStack::new();

    // 1. Submit on Enter
    let res = process_text_input_keys(
        &mut text,
        &mut cursor,
        &mut selection,
        TextInputKeyContext::new(true, Some(KeyCode::Enter), None, false, false),
        &mut undo_stack,
    );
    assert!(res.submitted);
    assert!(!res.changed);

    // 2. Clear focus on Escape
    let res = process_text_input_keys(
        &mut text,
        &mut cursor,
        &mut selection,
        TextInputKeyContext::new(true, Some(KeyCode::Escape), None, false, false),
        &mut undo_stack,
    );
    assert!(res.should_clear_focus);
    assert!(!res.changed);

    // 3. Arrow left / right navigation within UTF-8 boundaries
    let res = process_text_input_keys(
        &mut text,
        &mut cursor,
        &mut selection,
        TextInputKeyContext::new(true, Some(KeyCode::ArrowLeft), None, false, false),
        &mut undo_stack,
    );
    assert_eq!(cursor, "Motor Test".len());
    assert!(!res.changed);

    // 4. Ctrl+A on UTF-8 string -> sets all selected range and marks changed for redraw
    let res = process_text_input_keys(
        &mut text,
        &mut cursor,
        &mut selection,
        TextInputKeyContext::new(true, Some(KeyCode::Character('a')), Some("a"), true, false),
        &mut undo_stack,
    );
    assert_eq!(selection, Some((0, text.len())));
    assert!(res.changed);

    // 5. Typing while all selected replaces entire text
    let res = process_text_input_keys(
        &mut text,
        &mut cursor,
        &mut selection,
        TextInputKeyContext::new(true, Some(KeyCode::Character('X')), Some("X"), false, false),
        &mut undo_stack,
    );
    assert_eq!(text, "X");
    assert_eq!(cursor, 1);
    assert_eq!(selection, None);
    assert!(res.changed);
}

#[test]
fn test_text_input_selection_replace_delete_and_capsule() {
    use crate::declarative::scope::input_box::interaction::{
        TextInputKeyContext, process_text_input_keys,
    };
    use irisui_core::KeyCode;
    use irisui_core::dispatch::undo::TextUndoStack;

    let mut undo_stack = TextUndoStack::new();

    // 1. Partial selection range replacement by typing
    let mut text = "Hello World Engine".to_owned();
    let mut cursor = 11; // after "World"
    let mut selection = Some((6, 11)); // "World"

    let res = process_text_input_keys(
        &mut text,
        &mut cursor,
        &mut selection,
        TextInputKeyContext::new(
            true,
            Some(KeyCode::Character('I')),
            Some("Iris"),
            false,
            false,
        ),
        &mut undo_stack,
    );
    assert!(res.changed);
    assert_eq!(text, "Hello Iris Engine");
    assert_eq!(cursor, 6 + "Iris".len());
    assert_eq!(
        selection, None,
        "Selection must be cleared after replacement"
    );

    // 2. Partial selection deletion via Backspace
    let mut text2 = "Hello Iris Engine".to_owned();
    let mut cursor2 = 11;
    let mut selection2 = Some((6, 11)); // "Iris "

    let res_bs = process_text_input_keys(
        &mut text2,
        &mut cursor2,
        &mut selection2,
        TextInputKeyContext::new(true, Some(KeyCode::Backspace), None, false, false),
        &mut undo_stack,
    );
    assert!(res_bs.changed);
    assert_eq!(text2, "Hello Engine");
    assert_eq!(cursor2, 6);
    assert_eq!(
        selection2, None,
        "Selection must be cleared after backspace deletion"
    );

    // 3. Partial selection deletion via Delete key
    let mut text3 = "Hello Engine".to_owned();
    let mut cursor3 = 0;
    let mut selection3 = Some((0, 6)); // "Hello "

    let res_del = process_text_input_keys(
        &mut text3,
        &mut cursor3,
        &mut selection3,
        TextInputKeyContext::new(true, Some(KeyCode::Delete), None, false, false),
        &mut undo_stack,
    );
    assert!(res_del.changed);
    assert_eq!(text3, "Engine");
    assert_eq!(cursor3, 0);
    assert_eq!(
        selection3, None,
        "Selection must be cleared after Delete key"
    );

    // 4. Selection collapse on ArrowLeft
    let mut text4 = "Engine".to_owned();
    let mut cursor4 = 6;
    let mut selection4 = Some((2, 5));
    let res_arr = process_text_input_keys(
        &mut text4,
        &mut cursor4,
        &mut selection4,
        TextInputKeyContext::new(true, Some(KeyCode::ArrowLeft), None, false, false),
        &mut undo_stack,
    );
    assert!(!res_arr.changed);
    assert_eq!(
        cursor4, 2,
        "ArrowLeft must collapse cursor to selection start"
    );
    assert_eq!(selection4, None);

    // 5. Selection collapse on ArrowRight
    let mut text5 = "Engine".to_owned();
    let mut cursor5 = 0;
    let mut selection5 = Some((1, 4));
    let res_arr2 = process_text_input_keys(
        &mut text5,
        &mut cursor5,
        &mut selection5,
        TextInputKeyContext::new(true, Some(KeyCode::ArrowRight), None, false, false),
        &mut undo_stack,
    );
    assert!(!res_arr2.changed);
    assert_eq!(
        cursor5, 4,
        "ArrowRight must collapse cursor to selection end"
    );
    assert_eq!(selection5, None);
}

#[test]
fn test_prop_text_password_masking_preserves_plaintext_and_maps_utf8_offsets() {
    use crate::declarative::scope::PropertyTextOptions;
    use irisui_core::{UiTag, WidgetRole};

    let tag = UiTag::from_str("test.password").raw();
    let mut secret = "aé🔑".to_owned();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");

    // Initial unfocused masked render must show 3 bullets while keeping plaintext intact.
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.prop_text_with_options(
            "Store Password",
            &mut secret,
            PropertyTextOptions {
                placeholder: "enter password",
                custom_tag: Some(tag),
                clipboard_shortcuts_enabled: false,
                password: true,
                ..PropertyTextOptions::new()
            },
        );
    }
    assert_eq!(secret, "aé🔑");
    let (_, text_node) = tree
        .iter()
        .find(|(_, n)| {
            n.text.is_some() && n.role == WidgetRole::Default && n.text.as_deref() == Some("•••")
        })
        .expect("masked bullet text node");
    assert_eq!(text_node.text.as_deref(), Some("•••"));
    assert!(!tree.iter().any(|(_, n)| n.text.as_deref() == Some("aé🔑")));

    // Active focus with partial UTF-8 selection and caret renders capsule and caret using masked widths.
    tree.event_state.start_text_edit(
        None,
        tag,
        &secret,
        "aé".len(),
        Some(("a".len(), secret.len())),
    );
    let root2 = tree.create_node();
    {
        let mut scope = UiScope::new(&mut tree, root2);
        scope.prop_text_with_options(
            "Store Password",
            &mut secret,
            PropertyTextOptions {
                custom_tag: Some(tag),
                clipboard_shortcuts_enabled: false,
                password: true,
                ..PropertyTextOptions::new()
            },
        );
    }
    let session = tree.event_state.active_text_edit.as_ref().expect("session");
    assert!(!session.allow_clipboard_shortcuts);
    assert_eq!(session.buffer, "aé🔑");
    let bullet_w = irisui_text::measure_text_advance("•", 11.0);
    let two_bullet_w = irisui_text::measure_text_advance("••", 11.0);
    let three_bullet_w = irisui_text::measure_text_advance("•••", 11.0);
    let (_, sel_node) = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("SelectionCapsule"))
        .expect("selection capsule");
    assert!(
        (sel_node.style.inset_left.unwrap_or(0.0) - (8.0 + bullet_w)).abs() < 0.01
            && (sel_node.style.width.unwrap_or(0.0) - (three_bullet_w - bullet_w).max(2.0)).abs()
                < 0.01
    );
    let (_, caret_node) = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("TextInputCaret"))
        .expect("caret");
    assert!((caret_node.style.inset_left.unwrap_or(0.0) - (8.0 + two_bullet_w)).abs() < 0.01);

    // Empty password field displays placeholder rather than bullets.
    let mut empty = String::new();
    let root3 = tree.create_node();
    {
        let mut scope = UiScope::new(&mut tree, root3);
        scope.prop_text_with_options(
            "Empty Password",
            &mut empty,
            PropertyTextOptions {
                placeholder: "blank placeholder",
                custom_tag: Some(UiTag::from_str("test.password.empty").raw()),
                password: true,
                ..PropertyTextOptions::new()
            },
        );
    }
    assert!(
        tree.iter()
            .any(|(_, n)| n.text.as_deref() == Some("blank placeholder"))
    );
}

mod selection;
mod undo;
