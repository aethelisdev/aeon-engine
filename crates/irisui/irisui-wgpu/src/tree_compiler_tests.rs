// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::*;
use irisui_core::style::Style;

#[test]
fn test_tree_compiler_layer_sorting() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 800.0, 600.0);
        node.style = Style::new().background(Color::BLACK);
        node.layer = UiLayer::Background;
    }

    let content = tree.create_node();
    if let Some(node) = tree.get_mut(content) {
        node.computed_rect = Rect::new(50.0, 50.0, 200.0, 100.0);
        node.style = Style::new().background(Color::WHITE);
        node.layer = UiLayer::Content;
    }
    let _ = tree.add_child(root, content);

    let modal = tree.create_node();
    if let Some(node) = tree.get_mut(modal) {
        node.computed_rect = Rect::new(100.0, 100.0, 300.0, 200.0);
        node.style = Style::new().background(Color::RED);
        node.layer = UiLayer::Modal;
    }
    let _ = tree.add_child(content, modal);

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // 3 quads should be present in order: Background, Content, Modal
    assert_eq!(cmd_list.quads.len(), 3);
    assert_eq!(cmd_list.quads[0].rect[2], 800.0); // Background
    assert_eq!(cmd_list.quads[1].rect[2], 200.0); // Content
    assert_eq!(cmd_list.quads[2].rect[2], 300.0); // Modal
}

#[test]
fn test_tree_compiler_clip_decoupling_for_elevated_layer() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 400.0, 400.0);
        node.style = Style::new().clip_children(true);
        node.layer = UiLayer::Content;
    }

    // Popup node child inside clipped container
    let popup = tree.create_node();
    if let Some(node) = tree.get_mut(popup) {
        node.computed_rect = Rect::new(300.0, 300.0, 200.0, 200.0);
        node.style = Style::new().background(Color::BLUE);
        node.layer = UiLayer::Popup;
    }
    let _ = tree.add_child(root, popup);

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    assert_eq!(cmd_list.quads.len(), 1);
    // Scissor clip must be decoupled (0.0, 0.0, 0.0, 0.0) for elevated layer
    assert_eq!(cmd_list.quads[0].clip_rect, [0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn test_tree_compiler_custom_hook() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 100.0, 100.0);
    }

    let mut custom_called = false;
    let mut custom_drawer =
        |_list: &mut DrawCommandList, id: WidgetId, _node: &WidgetNode, _clip: Option<Rect>| {
            if id == root {
                custom_called = true;
            }
        };

    let mut options = TreeCompilerOptions::new().with_custom_drawer(&mut custom_drawer);
    let _ = compile_tree_draw_commands(&tree, root, &mut options);

    assert!(custom_called);
}

#[test]
fn test_tree_compiler_hover_style_in_place() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let btn_tag = 999u64;
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 100.0, 30.0);
        node.tag = btn_tag;
        node.style = Style::new()
            .background(Color::BLACK)
            .hover_background(Color::RED);
    }

    // 1. Unhovered compilation
    let mut normal_options = TreeCompilerOptions::new();
    let normal_cmds = compile_tree_draw_commands(&tree, root, &mut normal_options);
    assert_eq!(normal_cmds.quads.len(), 1);
    assert_eq!(
        normal_cmds.quads[0].color,
        Color::BLACK.to_linear().to_array()
    );

    // 2. Hovered compilation with exact tag
    let mut hover_options = TreeCompilerOptions::new().with_hovered_tag(Some(btn_tag));
    let hover_cmds = compile_tree_draw_commands(&tree, root, &mut hover_options);
    assert_eq!(hover_cmds.quads.len(), 1);
    assert_eq!(hover_cmds.quads[0].color, Color::RED.to_linear().to_array());

    // Tree node in memory was never mutated
    assert_eq!(
        tree.get(root)
            .expect("root node must exist in tree")
            .style
            .background_color,
        Color::BLACK
    );
}

#[test]
fn test_tree_compiler_focus_style_in_place() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let input_tag = 1234u64;
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 150.0, 30.0);
        node.tag = input_tag;
        node.role = WidgetRole::TextInput;
        node.style = Style::new()
            .background(Color::BLACK)
            .border(1.0, Color::rgb(0.5, 0.5, 0.5))
            .focus_border(2.0, Color::CYAN);
    }

    let caret = tree.create_node();
    if let Some(node) = tree.get_mut(caret) {
        node.computed_rect = Rect::new(10.0, 5.0, 1.5, 20.0);
        node.role = WidgetRole::TextInputCaret;
        node.style = Style::new().background(Color::WHITE);
    }
    let _ = tree.add_child(root, caret);

    // 1. Unfocused compilation -> caret not rendered
    let mut unfocused_options = TreeCompilerOptions::new();
    let unfocused_cmds = compile_tree_draw_commands(&tree, root, &mut unfocused_options);
    // Only the input box quad, caret skipped
    assert_eq!(unfocused_cmds.quads.len(), 1);
    assert_eq!(
        unfocused_cmds.quads[0].border_color,
        Color::rgb(0.5, 0.5, 0.5).to_linear().to_array()
    );

    // 2. Focused compilation with blink visible -> caret rendered, focus border applied
    let mut focused_options = TreeCompilerOptions::new()
        .with_focused_tag(Some(input_tag))
        .with_blink_caret(true);
    let focused_cmds = compile_tree_draw_commands(&tree, root, &mut focused_options);
    assert_eq!(focused_cmds.quads.len(), 2);
    assert_eq!(
        focused_cmds.quads[0].border_color,
        Color::CYAN.to_linear().to_array()
    );

    // 3. Focused compilation with blink off -> caret hidden
    let mut blink_off_options = TreeCompilerOptions::new()
        .with_focused_tag(Some(input_tag))
        .with_blink_caret(false);
    let blink_off_cmds = compile_tree_draw_commands(&tree, root, &mut blink_off_options);
    assert_eq!(blink_off_cmds.quads.len(), 1);
}

#[test]
fn test_tree_compiler_all_layers_strict_order() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 1000.0, 1000.0);
        node.style = Style::new().background(Color::BLACK);
        node.layer = UiLayer::Background;
    }

    // Add nodes in reverse order: Tooltip (5), Popup (4), Modal (3), Floating (2), Content (1)
    let tooltip = tree.create_node();
    if let Some(node) = tree.get_mut(tooltip) {
        node.computed_rect = Rect::new(0.0, 0.0, 50.0, 50.0);
        node.style = Style::new().background(Color::rgb(0.9, 0.9, 0.9));
        node.layer = UiLayer::Tooltip;
    }
    let _ = tree.add_child(root, tooltip);

    let popup = tree.create_node();
    if let Some(node) = tree.get_mut(popup) {
        node.computed_rect = Rect::new(0.0, 0.0, 150.0, 150.0);
        node.style = Style::new().background(Color::rgb(0.8, 0.8, 0.8));
        node.layer = UiLayer::Popup;
    }
    let _ = tree.add_child(root, popup);

    let modal = tree.create_node();
    if let Some(node) = tree.get_mut(modal) {
        node.computed_rect = Rect::new(0.0, 0.0, 300.0, 300.0);
        node.style = Style::new().background(Color::rgb(0.7, 0.7, 0.7));
        node.layer = UiLayer::Modal;
    }
    let _ = tree.add_child(root, modal);

    let floating = tree.create_node();
    if let Some(node) = tree.get_mut(floating) {
        node.computed_rect = Rect::new(0.0, 0.0, 400.0, 400.0);
        node.style = Style::new().background(Color::rgb(0.6, 0.6, 0.6));
        node.layer = UiLayer::Floating;
    }
    let _ = tree.add_child(root, floating);

    let content = tree.create_node();
    if let Some(node) = tree.get_mut(content) {
        node.computed_rect = Rect::new(0.0, 0.0, 500.0, 500.0);
        node.style = Style::new().background(Color::rgb(0.5, 0.5, 0.5));
        node.layer = UiLayer::Content;
    }
    let _ = tree.add_child(root, content);

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // All 6 quads must be present in exact ascending layer order
    assert_eq!(cmd_list.quads.len(), 6);
    assert_eq!(cmd_list.quads[0].rect[2], 1000.0); // Background (0)
    assert_eq!(cmd_list.quads[1].rect[2], 500.0); // Content (1)
    assert_eq!(cmd_list.quads[2].rect[2], 400.0); // Floating (2)
    assert_eq!(cmd_list.quads[3].rect[2], 300.0); // Modal (3)
    assert_eq!(cmd_list.quads[4].rect[2], 150.0); // Popup (4)
    assert_eq!(cmd_list.quads[5].rect[2], 50.0); // Tooltip (5)
}

#[test]
fn test_tree_compiler_nested_submenu_clip_decoupling() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 800.0, 600.0);
        node.style = Style::new().background(Color::BLACK);
        node.layer = UiLayer::Background;
    }

    // Panel with clip_children = true
    let panel = tree.create_node();
    if let Some(node) = tree.get_mut(panel) {
        node.computed_rect = Rect::new(0.0, 0.0, 300.0, 300.0);
        node.style = Style::new().clip_children(true);
        node.layer = UiLayer::Content;
    }
    let _ = tree.add_child(root, panel);

    // Parent popup with clip_children = true
    let parent_popup = tree.create_node();
    if let Some(node) = tree.get_mut(parent_popup) {
        node.computed_rect = Rect::new(200.0, 200.0, 150.0, 150.0);
        node.role = WidgetRole::DropdownPopup;
        node.style = Style::new().background(Color::BLUE).clip_children(true);
        node.layer = UiLayer::Popup;
    }
    let _ = tree.add_child(panel, parent_popup);

    // Cascading child submenu sticking out to (340, 220, 120, 100)
    let submenu = tree.create_node();
    if let Some(node) = tree.get_mut(submenu) {
        node.computed_rect = Rect::new(340.0, 220.0, 120.0, 100.0);
        node.role = WidgetRole::DropdownPopup;
        node.style = Style::new().background(Color::RED);
        node.layer = UiLayer::Popup;
    }
    let _ = tree.add_child(parent_popup, submenu);

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // Both popups must be decoupled from the panel's clip (0, 0, 300, 300)
    // Parent popup has clip_rect = [0.0, 0.0, 0.0, 0.0]
    // Submenu has clip_rect = [0.0, 0.0, 0.0, 0.0] because it is an elevated root (DropdownPopup)
    let parent_quad = cmd_list
        .quads
        .iter()
        .find(|q| q.rect[2] == 150.0)
        .expect("parent quad matching rect width 150.0 must exist");
    assert_eq!(parent_quad.clip_rect, [0.0, 0.0, 0.0, 0.0]);

    let submenu_quad = cmd_list
        .quads
        .iter()
        .find(|q| q.rect[2] == 120.0)
        .expect("submenu quad matching rect width 120.0 must exist");
    assert_eq!(submenu_quad.clip_rect, [0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn test_tree_compiler_hardware_scissor_reset_on_elevated_layer() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 800.0, 600.0);
        node.style = Style::new().background(Color::BLACK);
        node.layer = UiLayer::Content;
    }

    let popup = tree.create_node();
    if let Some(node) = tree.get_mut(popup) {
        node.computed_rect = Rect::new(100.0, 100.0, 200.0, 200.0);
        node.style = Style::new().background(Color::BLUE);
        node.layer = UiLayer::Popup;
    }
    let _ = tree.add_child(root, popup);

    // Pass an initial clip (simulating host panel scissor)
    let mut options = TreeCompilerOptions::new().with_clip(Some(Rect::new(0.0, 0.0, 300.0, 300.0)));
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // The command stream must contain a ResetScissor command before or when drawing elevated layers
    assert!(
        cmd_list
            .commands
            .iter()
            .any(|c| matches!(c, crate::command::DrawCommand::ResetScissor))
    );
}

#[test]
fn test_tree_compiler_culls_nested_clipped_children_outside_parent_viewport() {
    let mut tree = UiTree::new();
    let viewport = tree.create_node();
    if let Some(node) = tree.get_mut(viewport) {
        node.computed_rect = Rect::new(0.0, 0.0, 200.0, 100.0);
        node.style = Style::new().clip_children(true);
        node.layer = UiLayer::Content;
    }

    let bar = tree.create_node();
    if let Some(node) = tree.get_mut(bar) {
        node.computed_rect = Rect::new(10.0, 300.0, 180.0, 4.0);
        node.style = Style::new().background(Color::BLUE).clip_children(true);
        node.layer = UiLayer::Content;
    }
    let _ = tree.add_child(viewport, bar);

    let segment = tree.create_node();
    if let Some(node) = tree.get_mut(segment) {
        node.computed_rect = Rect::new(10.0, 300.0, 90.0, 4.0);
        node.style = Style::new().background(Color::RED);
        node.layer = UiLayer::Content;
    }
    let _ = tree.add_child(bar, segment);

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, viewport, &mut options);
    assert!(
        !cmd_list.quads.iter().any(|q| q.rect[2] == 90.0),
        "Child quad inside nested clip_children container outside parent viewport must be culled instead of emitting [0,0,0,0] unclipped"
    );
    assert!(
        cmd_list
            .quads
            .iter()
            .filter(|q| q.rect[2] == 180.0)
            .all(|q| q.clip_rect == [0.0, 0.0, 200.0, 100.0]),
        "Parent bar quad must remain clipped to parent viewport bounds"
    );
}

#[test]
fn test_tree_compiler_immediate_canvas_primitives() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 400.0, 300.0);
        node.role = WidgetRole::ImmediateCanvas;
    }

    tree.add_canvas_primitive(
        root,
        irisui_core::CanvasPrimitive::Rect {
            rect: Rect::new(10.0, 10.0, 100.0, 50.0),
            color: Color::WHITE,
            corner_radius: 2.0,
        },
    );
    tree.add_canvas_primitive(
        root,
        irisui_core::CanvasPrimitive::Border {
            rect: Rect::new(20.0, 20.0, 80.0, 40.0),
            border_width: 1.0,
            color: Color::RED,
            corner_radius: 0.0,
        },
    );
    tree.add_canvas_primitive(
        root,
        irisui_core::CanvasPrimitive::Line {
            start: irisui_core::Point::new(0.0, 0.0),
            end: irisui_core::Point::new(50.0, 50.0),
            thickness: 2.0,
            color: Color::GREEN,
        },
    );

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // 3 quads should be generated from immediate canvas primitives
    assert_eq!(cmd_list.quads.len(), 3);
}

#[test]
fn test_tree_compiler_analytical_capsule_lines_horizontal_vertical_diagonal() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 200.0, 200.0);
        node.role = WidgetRole::ImmediateCanvas;
    }

    // Horizontal (0 deg)
    tree.add_canvas_primitive(
        root,
        irisui_core::CanvasPrimitive::Line {
            start: irisui_core::Point::new(10.0, 20.0),
            end: irisui_core::Point::new(60.0, 20.0),
            thickness: 2.0,
            color: Color::RED,
        },
    );
    // Vertical (90 deg)
    tree.add_canvas_primitive(
        root,
        irisui_core::CanvasPrimitive::Line {
            start: irisui_core::Point::new(30.0, 10.0),
            end: irisui_core::Point::new(30.0, 80.0),
            thickness: 4.0,
            color: Color::GREEN,
        },
    );
    // Diagonal (45 deg)
    tree.add_canvas_primitive(
        root,
        irisui_core::CanvasPrimitive::Line {
            start: irisui_core::Point::new(0.0, 0.0),
            end: irisui_core::Point::new(50.0, 50.0),
            thickness: 3.0,
            color: Color::BLUE,
        },
    );

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);
    assert_eq!(cmd_list.quads.len(), 3);

    // Horizontal: half_thickness = 1.0 -> [9.0, 19.0, 52.0, 2.0]
    assert_eq!(cmd_list.quads[0].shape_params, [1.0, 1.0, 0.0, 0.0]);
    assert_eq!(cmd_list.quads[0].line_endpoints, [10.0, 20.0, 60.0, 20.0]);
    assert_eq!(cmd_list.quads[0].rect, [9.0, 19.0, 52.0, 2.0]);

    // Vertical: half_thickness = 2.0 -> [28.0, 8.0, 4.0, 74.0]
    assert_eq!(cmd_list.quads[1].shape_params, [1.0, 2.0, 0.0, 0.0]);
    assert_eq!(cmd_list.quads[1].line_endpoints, [30.0, 10.0, 30.0, 80.0]);
    assert_eq!(cmd_list.quads[1].rect, [28.0, 8.0, 4.0, 74.0]);

    // Diagonal 45 deg: half_thickness = 1.5 -> [-1.5, -1.5, 53.0, 53.0]
    assert_eq!(cmd_list.quads[2].shape_params, [1.0, 1.5, 0.0, 0.0]);
    assert_eq!(cmd_list.quads[2].line_endpoints, [0.0, 0.0, 50.0, 50.0]);
    assert_eq!(cmd_list.quads[2].rect, [-1.5, -1.5, 53.0, 53.0]);
}

#[test]
fn test_tree_compiler_canvas_node_center_origin_and_styled_rect() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(100.0, 50.0, 40.0, 20.0);
        node.role = WidgetRole::ImmediateCanvas;
        node.canvas_origin = irisui_core::CanvasOrigin::NodeCenter;
    }

    tree.add_canvas_primitive(
        root,
        irisui_core::CanvasPrimitive::StyledRect {
            rect: Rect::new(-2.0, -2.0, 4.0, 4.0),
            color: Color::WHITE,
            border_color: Color::BLACK,
            border_width: 1.0,
            corner_radius: 2.0,
        },
    );

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);
    assert_eq!(cmd_list.quads.len(), 1);
    // Center of (100, 50, 40, 20) is (120, 60); offset (-2, -2) => (118, 58)
    assert_eq!(cmd_list.quads[0].rect, [118.0, 58.0, 4.0, 4.0]);
    assert_eq!(cmd_list.quads[0].border_width, [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn test_tree_compiler_role_based_layer_elevation() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 500.0, 500.0);
        node.style = Style::new().background(Color::BLACK);
        // Explicitly leaves layer as Content (default)
    }

    // Role-inferred elevated popup without explicit set_layer call
    let popup = tree.create_node();
    if let Some(node) = tree.get_mut(popup) {
        node.computed_rect = Rect::new(10.0, 10.0, 100.0, 100.0);
        node.style = Style::new().background(Color::RED);
        node.role = WidgetRole::DropdownPopup;
        // layer is left as default Content
    }
    let _ = tree.add_child(root, popup);

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // Two quads compiled in strict Z-order: Content (root) then Popup (role-inferred)
    assert_eq!(cmd_list.quads.len(), 2);
    assert_eq!(cmd_list.quads[0].rect[2], 500.0);
    assert_eq!(cmd_list.quads[1].rect[2], 100.0);
}

#[test]
fn test_tree_compiler_layer_range_filtering_with_scissor() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 600.0, 600.0);
        node.style = Style::new().background(Color::BLACK);
        node.layer = UiLayer::Content;
    }

    let modal = tree.create_node();
    if let Some(node) = tree.get_mut(modal) {
        node.computed_rect = Rect::new(50.0, 50.0, 200.0, 200.0);
        node.style = Style::new().background(Color::GREEN);
        node.layer = UiLayer::Modal;
    }
    let _ = tree.add_child(root, modal);

    // Initial clip provided, but only elevated overlays (Modal..Tooltip) requested
    let mut options = TreeCompilerOptions::new()
        .with_clip(Some(Rect::new(0.0, 0.0, 300.0, 300.0)))
        .with_layer_range(UiLayer::Modal, UiLayer::Tooltip);
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // Only modal should be compiled
    assert_eq!(cmd_list.quads.len(), 1);
    assert_eq!(cmd_list.quads[0].rect[2], 200.0);

    // Initial SetScissor should NOT be emitted because base layers were excluded
    let has_set_scissor = cmd_list
        .commands
        .iter()
        .any(|c| matches!(c, crate::command::DrawCommand::SetScissor { .. }));
    assert!(!has_set_scissor);
}

#[test]
fn test_tree_compiler_scissor_cleanliness_at_end() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 400.0, 400.0);
        node.style = Style::new().background(Color::BLACK);
        node.layer = UiLayer::Content;
    }

    // Clip provided for content-only tree
    let mut options = TreeCompilerOptions::new().with_clip(Some(Rect::new(0.0, 0.0, 200.0, 200.0)));
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // Must start with SetScissor and end with ResetScissor
    assert!(matches!(
        cmd_list.commands.first(),
        Some(crate::command::DrawCommand::SetScissor { .. })
    ));
    assert!(matches!(
        cmd_list.commands.last(),
        Some(crate::command::DrawCommand::ResetScissor)
    ));
}

#[test]
fn test_tree_compiler_boundary_slices_attribution() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    if let Some(node) = tree.get_mut(root) {
        node.computed_rect = Rect::new(0.0, 0.0, 1000.0, 800.0);
        node.style = Style::new().background(Color::BLACK);
    }

    // Boundary Panel A
    let panel_a = tree.create_node();
    if let Some(node) = tree.get_mut(panel_a) {
        node.computed_rect = Rect::new(0.0, 0.0, 300.0, 800.0);
        node.style = Style::new().background(Color::rgba(0.1, 0.1, 0.1, 1.0));
    }
    tree.set_boundary(panel_a, true);
    let _ = tree.add_child(root, panel_a);

    let child_a1 = tree.create_node();
    if let Some(node) = tree.get_mut(child_a1) {
        node.computed_rect = Rect::new(10.0, 10.0, 100.0, 30.0);
        node.style = Style::new().background(Color::WHITE);
    }
    let _ = tree.add_child(panel_a, child_a1);

    let child_a2 = tree.create_node();
    if let Some(node) = tree.get_mut(child_a2) {
        node.computed_rect = Rect::new(10.0, 50.0, 100.0, 30.0);
        node.style = Style::new().background(Color::WHITE);
    }
    let _ = tree.add_child(panel_a, child_a2);

    // Boundary Panel B
    let panel_b = tree.create_node();
    if let Some(node) = tree.get_mut(panel_b) {
        node.computed_rect = Rect::new(300.0, 0.0, 700.0, 800.0);
        node.style = Style::new().background(Color::rgba(0.2, 0.2, 0.2, 1.0));
    }
    tree.set_boundary(panel_b, true);
    let _ = tree.add_child(root, panel_b);

    let child_b1 = tree.create_node();
    if let Some(node) = tree.get_mut(child_b1) {
        node.computed_rect = Rect::new(310.0, 10.0, 200.0, 40.0);
        node.style = Style::new().background(Color::BLUE);
    }
    let _ = tree.add_child(panel_b, child_b1);

    let mut options = TreeCompilerOptions::new();
    let cmd_list = compile_tree_draw_commands(&tree, root, &mut options);

    // Total quads: 1 (root) + 3 (panel_a) + 2 (panel_b) = 6 quads
    assert_eq!(cmd_list.quads.len(), 6);

    // Boundary slices must identify panel_a (3 quads) and panel_b (2 quads)
    let slice_a = cmd_list
        .boundary_slices
        .iter()
        .find(|(id, _)| *id == panel_a)
        .map(|(_, s)| *s)
        .expect("panel_a boundary slice must exist");
    assert_eq!(slice_a.count, 3);
    assert_eq!(slice_a.start, 1);

    let slice_b = cmd_list
        .boundary_slices
        .iter()
        .find(|(id, _)| *id == panel_b)
        .map(|(_, s)| *s)
        .expect("panel_b boundary slice must exist");
    assert_eq!(slice_b.count, 2);
    assert_eq!(slice_b.start, 4);
}

#[test]
fn test_patch_dirty_boundaries_updates_only_dirty_slice_in_place() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    if let Some(n) = tree.get_mut(root) {
        n.computed_rect = Rect::new(0.0, 0.0, 800.0, 600.0);
        n.style = Style::new().background(Color::BLACK);
    }

    let panel_a = tree.create_node();
    tree.set_boundary(panel_a, true);
    tree.add_child(root, panel_a).expect("panel_a");
    if let Some(n) = tree.get_mut(panel_a) {
        n.computed_rect = Rect::new(0.0, 0.0, 300.0, 600.0);
        n.style = Style::new().background(Color::rgb(0.1, 0.1, 0.1));
    }

    let btn_a = tree.create_node();
    tree.add_child(panel_a, btn_a).expect("btn_a");
    if let Some(n) = tree.get_mut(btn_a) {
        n.tag = 0xAA11;
        n.interactive = true;
        n.computed_rect = Rect::new(20.0, 20.0, 120.0, 30.0);
        n.style = Style::new()
            .background(Color::BLUE)
            .hover_background(Color::RED);
        n.texture_uv = Some([0.0, 0.0, 1.0, 1.0]);
        n.texture_tint = Some(Color::rgb(0.5, 0.5, 0.5));
        n.hover_texture_tint = Some(Color::WHITE);
    }

    let panel_b = tree.create_node();
    tree.set_boundary(panel_b, true);
    tree.add_child(root, panel_b).expect("panel_b");
    if let Some(n) = tree.get_mut(panel_b) {
        n.computed_rect = Rect::new(300.0, 0.0, 500.0, 600.0);
        n.style = Style::new().background(Color::GREEN);
    }

    let mut scratch = TreeCompilerScratch::new();
    let mut cmd_list = DrawCommandList::new();
    compile_tree_draw_commands_with_scratch(
        &tree,
        root,
        &mut TreeCompilerOptions::new(),
        &mut scratch,
        &mut cmd_list,
    );
    assert_eq!(cmd_list.quads.len(), 4);
    assert_eq!(cmd_list.texture_quads.len(), 1);
    let panel_b_quad_before = cmd_list.quads[3];

    // Hover btn_a inside panel_a -> mark panel_a dirty and patch in place
    tree.clear_dirty_boundaries();
    tree.mark_dirty(btn_a, irisui_core::DirtyFlags::PAINT);
    let patched = patch_dirty_boundaries_with_scratch(
        &tree,
        &mut TreeCompilerOptions::new().with_hovered_tag(Some(0xAA11)),
        &mut scratch,
        &mut cmd_list,
    );
    assert!(patched, "Same-count boundary mutation must patch in place");
    assert_eq!(cmd_list.quads[2].color, Color::RED.to_linear().to_array());
    assert_eq!(
        cmd_list.texture_quads[0].tint,
        [
            Color::WHITE.r,
            Color::WHITE.g,
            Color::WHITE.b,
            Color::WHITE.a
        ]
    );
    assert_eq!(cmd_list.quads[3], panel_b_quad_before);

    // Changing quad count inside a boundary must fail patch so caller runs full compile
    if let Some(n) = tree.get_mut(panel_a) {
        n.style = Style::new(); // No background -> drops 1 quad in panel_a
    }
    tree.mark_dirty(panel_a, irisui_core::DirtyFlags::PAINT);
    let patched_after_count_drop = patch_dirty_boundaries_with_scratch(
        &tree,
        &mut TreeCompilerOptions::new(),
        &mut scratch,
        &mut cmd_list,
    );
    assert!(
        !patched_after_count_drop,
        "Quad count delta must safely return false for full recompile"
    );
}

#[test]
fn test_patch_dirty_boundaries_steady_state_zero_capacity_churn_over_100_frames() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let panel_a = tree.create_node();
    let panel_b = tree.create_node();
    let btn_a = tree.create_node();

    tree.set_boundary(panel_a, true);
    tree.set_boundary(panel_b, true);
    tree.add_child(root, panel_a).expect("panel_a");
    tree.add_child(root, panel_b).expect("panel_b");
    tree.add_child(panel_a, btn_a).expect("btn_a");

    if let Some(n) = tree.get_mut(root) {
        n.computed_rect = Rect::new(0.0, 0.0, 800.0, 600.0);
        n.style = Style::new().background(Color::BLACK);
    }
    if let Some(n) = tree.get_mut(panel_a) {
        n.computed_rect = Rect::new(0.0, 0.0, 300.0, 600.0);
        n.style = Style::new().background(Color::rgb(0.1, 0.1, 0.1));
    }
    if let Some(n) = tree.get_mut(btn_a) {
        n.tag = 0xBEEF;
        n.interactive = true;
        n.computed_rect = Rect::new(10.0, 10.0, 100.0, 30.0);
        n.style = Style::new()
            .background(Color::BLUE)
            .hover_background(Color::RED);
    }
    if let Some(n) = tree.get_mut(panel_b) {
        n.computed_rect = Rect::new(300.0, 0.0, 500.0, 600.0);
        n.style = Style::new().background(Color::GREEN);
    }

    let mut scratch = TreeCompilerScratch::new();
    let mut cmd_list = DrawCommandList::new();
    compile_tree_draw_commands_with_scratch(
        &tree,
        root,
        &mut TreeCompilerOptions::new(),
        &mut scratch,
        &mut cmd_list,
    );

    // Warmup one patch cycle to establish patch scratch capacities
    tree.clear_dirty_boundaries();
    tree.mark_dirty(btn_a, irisui_core::DirtyFlags::PAINT);
    assert!(patch_dirty_boundaries_with_scratch(
        &tree,
        &mut TreeCompilerOptions::new().with_hovered_tag(Some(0xBEEF)),
        &mut scratch,
        &mut cmd_list,
    ));

    let steady_quad_len = cmd_list.quads.len();
    let steady_quad_cap = cmd_list.quads.capacity();
    let steady_slice_cap = cmd_list.boundary_slices.capacity();
    let steady_cmd_cap = cmd_list.commands.capacity();

    for frame in 0..100 {
        tree.clear_dirty_boundaries();
        tree.mark_dirty(btn_a, irisui_core::DirtyFlags::PAINT);
        let hovered = if frame % 2 == 0 { Some(0xBEEF) } else { None };
        let patched = patch_dirty_boundaries_with_scratch(
            &tree,
            &mut TreeCompilerOptions::new().with_hovered_tag(hovered),
            &mut scratch,
            &mut cmd_list,
        );
        assert!(patched, "Steady-state frame {frame} must patch in place");
    }

    assert_eq!(cmd_list.quads.len(), steady_quad_len);
    assert_eq!(cmd_list.quads.capacity(), steady_quad_cap);
    assert_eq!(cmd_list.boundary_slices.capacity(), steady_slice_cap);
    assert_eq!(cmd_list.commands.capacity(), steady_cmd_cap);
}

#[test]
fn test_layer_command_ranges_partition_content_and_popup_with_isolated_scissors() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    if let Some(n) = tree.get_mut(root) {
        n.computed_rect = Rect::new(0.0, 0.0, 800.0, 600.0);
    }

    let scroll = tree.create_node();
    tree.add_child(root, scroll).expect("attach scroll");
    if let Some(n) = tree.get_mut(scroll) {
        n.computed_rect = Rect::new(10.0, 10.0, 400.0, 300.0);
        n.layer = UiLayer::Content;
        n.style = Style::new().background(Color::BLUE).clip_children(true);
    }

    let row = tree.create_node();
    tree.add_child(scroll, row).expect("attach row");
    if let Some(n) = tree.get_mut(row) {
        n.computed_rect = Rect::new(20.0, 20.0, 200.0, 30.0);
        n.layer = UiLayer::Content;
        n.style = Style::new().background(Color::GREEN);
    }

    let popup = tree.create_node();
    tree.add_child(scroll, popup).expect("attach popup");
    if let Some(n) = tree.get_mut(popup) {
        n.computed_rect = Rect::new(100.0, 80.0, 260.0, 120.0);
        n.layer = UiLayer::Popup;
        n.role = WidgetRole::DropdownPopup;
        n.style = Style::new().background(Color::BLACK);
    }

    let mut scratch = TreeCompilerScratch::new();
    let mut cmd_list = DrawCommandList::new();
    compile_tree_draw_commands_with_scratch(
        &tree,
        root,
        &mut TreeCompilerOptions::new().with_clip(Some(Rect::new(0.0, 0.0, 400.0, 300.0))),
        &mut scratch,
        &mut cmd_list,
    );

    let content_range = &cmd_list.layer_command_ranges[UiLayer::Content.index()];
    let popup_range = &cmd_list.layer_command_ranges[UiLayer::Popup.index()];
    assert!(!content_range.is_empty());
    assert!(!popup_range.is_empty());
    assert!(
        content_range.end <= popup_range.start,
        "Content commands ({content_range:?}) must finish before Popup commands ({popup_range:?})"
    );
    assert!(
        matches!(
            cmd_list.commands[content_range.end - 1],
            crate::DrawCommand::ResetScissor
        ),
        "Content layer with scissor must reset scissor within its own command range"
    );
    assert_eq!(popup_range.end, cmd_list.commands.len());
    assert!(cmd_list.layer_command_ranges[UiLayer::Modal.index()].is_empty());
}
