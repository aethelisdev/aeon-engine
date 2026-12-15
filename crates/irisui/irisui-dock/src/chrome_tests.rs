// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit test suite for `DockChrome` retained quad/tab generation, splitter hit targets, and hit testing.

use super::*;
use crate::tab_viewer::TabViewer;
use crate::tree::{DockNodeId, DockTree, SplitDirection};
use irisui_core::geometry::{CornerRadii, Point, Rect};
use irisui_core::node::{WidgetCursor, WidgetRole};
use irisui_core::tree::UiTree;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MockTab {
    Viewport,
    Hierarchy,
}

struct MockViewer;
impl TabViewer<MockTab> for MockViewer {
    fn title(&self, tab: &MockTab) -> String {
        match tab {
            MockTab::Viewport => "Viewport".to_string(),
            MockTab::Hierarchy => "Hierarchy".to_string(),
        }
    }

    fn closeable(&self, tab: &MockTab) -> bool {
        *tab != MockTab::Viewport
    }

    fn ui(&mut self, _scope: &mut irisui_widgets::UiScope<'_>, _tab: &MockTab) {}
}

#[test]
fn test_build_dock_chrome_single_pane_and_tabs() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let mut dock_tree = DockTree::new();
    let root_leaf = dock_tree.create_leaf(vec![MockTab::Viewport, MockTab::Hierarchy]);
    dock_tree.set_root(root_leaf);

    let workspace = Rect::new(0.0, 0.0, 800.0, 600.0);
    let params = DockChromeParams {
        dock_tree: &dock_tree,
        workspace_rect: workspace,
        cursor_pos: Point::new(10.0, 10.0),
        is_cursor_occluded: false,
        is_dragging_splitter: false,
        active_splitter_node: None,
        is_dragging_tab: false,
        viewer: &MockViewer,
        style: &DockChromeStyle::default(),
    };
    let frame = build_dock_chrome(&mut tree, root, &params);

    assert_eq!(frame.panel_rects.len(), 1);
    assert_eq!(frame.panel_rects[0].0, MockTab::Viewport);
    assert_eq!(frame.tab_targets.len(), 2);
    assert_eq!(frame.close_targets.len(), 1); // Only Hierarchy is closeable
    assert_eq!(frame.splitter_targets.len(), 0);
}

#[test]
fn test_build_dock_chrome_splitters() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let mut dock_tree = DockTree::new();
    let root_leaf = dock_tree.create_leaf(vec![MockTab::Viewport]);
    dock_tree.set_root(root_leaf);
    let (_left, _right) = dock_tree
        .split(
            root_leaf,
            SplitDirection::Horizontal,
            0.3,
            vec![MockTab::Hierarchy],
        )
        .unwrap();

    let workspace = Rect::new(0.0, 0.0, 1000.0, 800.0);
    let params = DockChromeParams {
        dock_tree: &dock_tree,
        workspace_rect: workspace,
        cursor_pos: Point::new(50.0, 50.0),
        is_cursor_occluded: false,
        is_dragging_splitter: false,
        active_splitter_node: None,
        is_dragging_tab: false,
        viewer: &MockViewer,
        style: &DockChromeStyle::default(),
    };
    let frame = build_dock_chrome(&mut tree, root, &params);

    assert_eq!(frame.panel_rects.len(), 2);
    assert_eq!(frame.tab_targets.len(), 2);
    assert_eq!(frame.splitter_targets.len(), 1);
    assert_eq!(
        frame.splitter_targets[0].direction,
        SplitDirection::Horizontal
    );
    assert!(frame.panel_rect(MockTab::Hierarchy).is_some());
    assert!(frame.panel_rect(MockTab::Viewport).is_some());
}

#[test]
fn test_dock_panel_quads_are_passive_for_hit_testing() {
    let mut tree = UiTree::new();
    let root = tree.create_node();
    let mut dock_tree = DockTree::new();
    let root_leaf = dock_tree.create_leaf(vec![MockTab::Viewport]);
    dock_tree.set_root(root_leaf);

    let workspace = Rect::new(0.0, 0.0, 500.0, 500.0);
    let params = DockChromeParams {
        dock_tree: &dock_tree,
        workspace_rect: workspace,
        cursor_pos: Point::new(100.0, 100.0),
        is_cursor_occluded: false,
        is_dragging_splitter: false,
        active_splitter_node: None,
        is_dragging_tab: false,
        viewer: &MockViewer,
        style: &DockChromeStyle::default(),
    };
    let _frame = build_dock_chrome(&mut tree, root, &params);

    // Hit test over panel area must NOT hit dock background quads
    let hit = tree.hit_test(Point::new(200.0, 200.0));
    assert!(
        hit.is_none(),
        "Dock panel background quads must not intercept cursor hit test"
    );
}

#[test]
fn test_dock_splitter_target_contains_point_with_margin() {
    let target = DockSplitterTarget {
        node: DockNodeId::default(),
        direction: SplitDirection::Horizontal,
        rect: Rect::new(100.0, 50.0, 3.0, 400.0),
        total_dimension: 800.0,
    };

    // Point right on the 3px bar
    assert!(target.contains_point(Point::new(101.0, 100.0)));

    // Points within HIT_MARGIN (4.0px) to left and right
    assert!(target.contains_point(Point::new(96.0, 100.0)));
    assert!(target.contains_point(Point::new(107.0, 100.0)));

    // Points outside HIT_MARGIN
    assert!(!target.contains_point(Point::new(95.0, 100.0)));
    assert!(!target.contains_point(Point::new(108.0, 100.0)));

    // Points outside vertical span
    assert!(!target.contains_point(Point::new(101.0, 49.0)));
    assert!(!target.contains_point(Point::new(101.0, 451.0)));

    // Test Vertical splitter
    let v_target = DockSplitterTarget {
        node: DockNodeId::default(),
        direction: SplitDirection::Vertical,
        rect: Rect::new(50.0, 200.0, 400.0, 3.0),
        total_dimension: 600.0,
    };
    assert!(v_target.contains_point(Point::new(100.0, 201.0)));
    assert!(v_target.contains_point(Point::new(100.0, 196.0)));
    assert!(v_target.contains_point(Point::new(100.0, 207.0)));
    assert!(!v_target.contains_point(Point::new(100.0, 195.0)));
    assert!(!v_target.contains_point(Point::new(100.0, 208.0)));
}

#[test]
fn test_dock_tab_close_button_has_tag_and_hover_style() {
    use slotmap::Key;

    let mut tree = UiTree::new();
    let root = tree.create_node();
    tree.set_root(root).unwrap();
    let mut dock_tree = DockTree::new();
    let root_leaf = dock_tree.create_leaf(vec![MockTab::Viewport, MockTab::Hierarchy]);
    dock_tree.set_root(root_leaf);

    let workspace = Rect::new(0.0, 0.0, 800.0, 600.0);
    let style = DockChromeStyle::default();
    let params = DockChromeParams {
        dock_tree: &dock_tree,
        workspace_rect: workspace,
        cursor_pos: Point::new(10.0, 10.0),
        is_cursor_occluded: false,
        is_dragging_splitter: false,
        active_splitter_node: None,
        is_dragging_tab: false,
        viewer: &MockViewer,
        style: &style,
    };
    let frame = build_dock_chrome(&mut tree, root, &params);
    assert_eq!(frame.close_targets.len(), 1);

    let close_target = &frame.close_targets[0];
    let close_center = Point::new(
        close_target.rect.x + close_target.rect.width * 0.5,
        close_target.rect.y + close_target.rect.height * 0.5,
    );

    let hit = tree
        .hit_test_target(close_center)
        .expect("Close button must be hit-testable");
    assert!(is_dock_tab_close_tag(hit.tag));
    assert_eq!(
        hit.tag,
        encode_dock_tab_close_tag(root_leaf.data().as_ffi(), 1)
    );

    let node = tree.get(hit.id).expect("Close button node must exist");
    assert_eq!(node.name.as_deref(), Some("IrisDockTabCloseBtn"));
    assert_eq!(node.hover_text_color, Some(style.close_btn_hover_color));
    assert_eq!(node.style.hover_background, Some(style.close_btn_hover_bg));
    assert_eq!(node.style.corner_radii, CornerRadii::all(3.0));
}

#[test]
fn test_dock_tab_strip_boundary_hover_styles_and_tag_detection() {
    use irisui_core::UiEvent;
    use slotmap::Key;

    let mut tree = UiTree::new();
    let root = tree.create_node();
    tree.set_root(root).unwrap();
    let mut dock_tree = DockTree::new();
    let root_leaf = dock_tree.create_leaf(vec![MockTab::Viewport, MockTab::Hierarchy]);
    dock_tree.set_root(root_leaf);

    let workspace = Rect::new(0.0, 0.0, 800.0, 600.0);
    let style = DockChromeStyle::default();
    let params = DockChromeParams {
        dock_tree: &dock_tree,
        workspace_rect: workspace,
        cursor_pos: Point::new(0.0, 400.0),
        is_cursor_occluded: false,
        is_dragging_splitter: false,
        active_splitter_node: None,
        is_dragging_tab: false,
        viewer: &MockViewer,
        style: &style,
    };
    let frame = build_dock_chrome(&mut tree, root, &params);
    assert_eq!(frame.tab_targets.len(), 2);

    let strip_id = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("IrisDockTabStrip"))
        .map(|(id, _)| id)
        .expect("IrisDockTabStrip must exist");
    assert!(
        tree.is_boundary(strip_id),
        "IrisDockTabStrip must be an invalidation boundary for immediate tab hover repaints"
    );

    // Hit-test the inactive second tab header away from its close button
    let inactive_tab = &frame.tab_targets[1];
    let tab_pt = Point::new(
        inactive_tab.rect.x + 12.0,
        inactive_tab.rect.y + inactive_tab.rect.height * 0.5,
    );
    let hit = tree
        .hit_test_target(tab_pt)
        .expect("DockTab must be interactive and hit-testable");
    assert_eq!(hit.role, WidgetRole::DockTab);
    assert!(is_dock_tab_tag(hit.tag));
    assert!(is_dock_chrome_tag(hit.tag));
    assert_eq!(hit.tag, encode_dock_tab_tag(root_leaf.data().as_ffi(), 1));
    let tab_node = tree.get(hit.id).expect("Tab node must exist");
    assert_eq!(tab_node.style.hover_background, Some(style.tab_hovered_bg));

    let label_node = tab_node
        .children
        .iter()
        .filter_map(|&cid| tree.get(cid))
        .find(|n| n.name.as_deref() == Some("IrisDockTabLabel"))
        .expect("IrisDockTabLabel must exist");
    assert_eq!(label_node.hover_text_color, Some(style.text_hovered_color));

    tree.clear_dirty_boundaries();
    let move_res = tree.dispatch_event(&UiEvent::MouseMove { point: tab_pt });
    assert_eq!(move_res.cursor, Some(WidgetCursor::Pointer));
    assert!(
        tree.dirty_boundaries().contains(&strip_id),
        "Hovering a dock tab must mark IrisDockTabStrip boundary dirty immediately"
    );
}
