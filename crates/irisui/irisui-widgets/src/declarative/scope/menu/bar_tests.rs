// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use crate::declarative::scope::core::UiScope;
use crate::declarative::types::hash_label_with_seed;
use irisui_core::{Color, Point, UiTree, WidgetRole};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestAction {
    NewFile,
    SaveFile,
    Exit,
}

#[test]
fn test_menu_bar_structure_and_action_dispatch() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node must exist");

    let mut scope = UiScope::new(&mut tree, root);
    let action = scope.menu_bar(1920.0, 28.0).show(|bar| {
        bar.menu("File", |m| {
            m.item("🗎", "New", Some("Ctrl N"), TestAction::NewFile);
            m.item("🖫", "Save", Some("Ctrl S"), TestAction::SaveFile);
            m.separator();
            m.item("⏻", "Exit", Some("Alt F4"), TestAction::Exit);
        });
        bar.menu("Edit", |m| {
            m.item_disabled("↩", "Undo", Some("Ctrl Z"));
        });
    });

    assert_eq!(action, None, "No action should be triggered without clicks");
    assert_eq!(tree.active_menu_bar_tag, None, "Menus should start closed");
}

#[test]
fn test_menu_bar_click_to_open() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node must exist");

    let file_tag = hash_label_with_seed(0, "File");
    tree.event_state.frame_clicked_tag = Some(file_tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(10.0, 10.0));

    let mut scope = UiScope::new(&mut tree, root);
    let _ = scope.menu_bar(1920.0, 28.0).show::<TestAction, _>(|bar| {
        bar.menu("File", |m| {
            m.item("🗎", "New", None, TestAction::NewFile);
        });
    });

    assert_eq!(
        tree.active_menu_bar_tag,
        Some(file_tag),
        "Clicking menu header must activate it"
    );

    let has_popup = tree
        .iter()
        .any(|(_, n)| n.role == WidgetRole::DropdownPopup);
    assert!(
        has_popup,
        "Dropdown popup card must be rendered immediately on the first click frame!"
    );
}

#[test]
fn test_menu_bar_equal_item_gaps() {
    use irisui_layout::LayoutEngine;
    use irisui_text::TextSystem;

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node must exist");
    let mut scope = UiScope::new(&mut tree, root);

    let item_padding = 6.0;
    let item_gap = 4.0;
    let logo_gap = 10.0;

    scope
        .menu_bar(1920.0, 36.0)
        .item_padding(item_padding)
        .item_gap(item_gap)
        .logo_gap(logo_gap)
        .show::<(), _>(|bar| {
            bar.branding_icon([0.0, 0.0, 1.0, 1.0], Color::WHITE, 28.0);
            bar.menu("File", |_| {});
            bar.menu("Edit", |_| {});
            bar.menu("View", |_| {});
            bar.menu("Window", |_| {});
            bar.menu("Help", |_| {});
        });

    let mut text_sys = TextSystem::new();
    text_sys.measure_subtree_text(&mut tree, root);

    let mut layout_engine = LayoutEngine::new();
    let _ = layout_engine.compute_layout(&mut tree, irisui_core::Size::new(1920.0, 1080.0));

    let mut prev_btn_right: Option<f32> = None;
    let mut button_box_gaps = Vec::new();
    let mut text_ranges = Vec::new();

    for (_id, node) in tree.iter() {
        if node.name.as_deref() == Some("MenuBarBrandingLogo") {
            text_ranges.push((node.computed_rect.x, node.computed_rect.right()));
        } else if node.role == WidgetRole::MenuBarItem {
            if let Some(right) = prev_btn_right {
                let gap = node.computed_rect.x - right;
                button_box_gaps.push(gap);
            }
            prev_btn_right = Some(node.computed_rect.right());

            let text_start = node.computed_rect.x + item_padding;
            let text_end = node.computed_rect.right() - item_padding;
            text_ranges.push((text_start, text_end));
        }
    }

    assert_eq!(
        button_box_gaps.len(),
        4,
        "4 button gaps between 5 menu items"
    );
    for (idx, &gap) in button_box_gaps.iter().enumerate() {
        assert!(
            (gap - item_gap).abs() < 0.01,
            "Button box gap {} must equal item_gap ({:.1}), found {:.2}",
            idx,
            item_gap,
            gap
        );
    }

    assert_eq!(text_ranges.len(), 6, "Logo + 5 menu items");
    let expected_item_gap = (item_padding * 2.0) + item_gap;

    let logo_to_file = text_ranges[1].0 - text_ranges[0].1;
    assert!(
        (logo_to_file - (logo_gap + item_padding)).abs() < 0.01,
        "Logo to File gap must be strictly {:.1}px, found {:.2}",
        logo_gap + item_padding,
        logo_to_file
    );

    for i in 1..5 {
        let text_gap = text_ranges[i + 1].0 - text_ranges[i].1;
        assert!(
            (text_gap - expected_item_gap).abs() < 0.01,
            "Text-to-text gap {} must be strictly {:.1}px, found {:.2}",
            i,
            expected_item_gap,
            text_gap
        );
    }
}

#[test]
fn test_menu_bar_hover_marks_boundary_paint_dirty_immediately() {
    use irisui_layout::LayoutEngine;
    use irisui_text::TextSystem;

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node must exist");
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.menu_bar(1280.0, 36.0).show::<(), _>(|bar| {
            bar.menu("File", |_| {});
            bar.menu("Edit", |_| {});
        });
    }

    let mut text_sys = TextSystem::new();
    text_sys.measure_subtree_text(&mut tree, root);
    let mut layout_engine = LayoutEngine::new();
    let _ = layout_engine.compute_layout(&mut tree, irisui_core::Size::new(1280.0, 720.0));

    let menubar_id = tree
        .iter()
        .find(|(_, n)| n.is_boundary)
        .map(|(id, _)| id)
        .expect("MenuBar root container must register an invalidation boundary");
    let file_center = tree
        .iter()
        .find(|(_, n)| n.role == WidgetRole::MenuBarItem && n.text.as_deref() == Some("File"))
        .map(|(_, n)| {
            Point::new(
                n.computed_rect.x + n.computed_rect.width * 0.5,
                n.computed_rect.y + n.computed_rect.height * 0.5,
            )
        })
        .expect("File MenuBarItem must exist");

    tree.clear_dirty_boundaries();
    assert!(!tree.has_dirty_boundaries());

    let _ = tree.dispatch_event(&irisui_core::UiEvent::MouseMove { point: file_center });
    assert!(
        tree.has_dirty_boundaries(),
        "Hovering closed MenuBarItem must immediately mark the MenuBar boundary dirty"
    );
    assert!(tree.dirty_boundaries().contains(&menubar_id));
}

#[test]
fn test_menu_bar_status_badge_emits_non_interactive_label() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node must exist");
    let badge_tag = hash_label_with_seed(0, "compiling.badge");
    tree.event_state.frame_clicked_tag = Some(badge_tag);

    let mut scope = UiScope::new(&mut tree, root);
    let action = scope.menu_bar(1280.0, 36.0).show::<TestAction, _>(|bar| {
        bar.right(|right| {
            right.status_badge_tagged(badge_tag, "Compiling...", Color::BLUE, Color::WHITE);
        });
    });

    assert_eq!(action, None);
    let badge = tree
        .find_node_by_tag(badge_tag)
        .and_then(|id| tree.get(id))
        .expect("Status badge node must be emitted");
    assert_eq!(badge.role, WidgetRole::Default);
    assert!(!badge.interactive);
    assert_eq!(badge.text.as_deref(), Some("Compiling..."));
}
