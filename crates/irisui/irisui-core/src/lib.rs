// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Iris UI Core (`irisui-core`)
//!
//! Generational arena-based UI graph, geometry primitives, dirty-state caching,
//! and fluent styling attributes for Iris UI.
//!
//! Adheres strictly to a zero-unsafe policy (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod canvas;
pub mod color;
pub mod dirty;
pub mod dispatch;
pub mod error;
pub mod event;
pub mod frame_sync;
pub mod geometry;
pub mod icon;
pub mod id;
pub mod measurer;
pub mod memo;
pub mod node;
pub mod platform;
pub mod response;
pub mod stack_text;
pub mod style;
pub mod tag;
pub mod theme;
pub mod tree;

pub use canvas::{CanvasOrigin, CanvasPrimitive};
pub use color::Color;
pub use dirty::DirtyFlags;
pub use dispatch::{
    ActiveTextEditSession, DispatchResult, EventState, NumericUndoEntry, NumericUndoStack,
    PendingNumericRestore, PopupMenuState, TextSnapshot, TextUndoStack, UndoActionKind,
};
pub use error::IrisCoreError;
pub use event::{
    EventDispatcher, FileDropTarget, FocusManager, HitTestResult, ImeEvent, InputModifiers,
    InteractionEvent, KeyCode, MouseButton, UiEvent, WidgetState,
};
pub use frame_sync::{IrisSurfaceFrameFlags, SurfaceRefreshMode};
pub use geometry::{Border, BoxShadow, CornerRadii, Insets, Point, Rect, Size};
pub use icon::UiIcon;
pub use id::WidgetId;
pub use measurer::TextMeasurer;
pub use memo::MemoCache;
pub use node::{
    ExternalTextureComposite, ExternalTextureId, UiLayer, WidgetCursor, WidgetNode, WidgetRole,
};
pub use platform::{ClipboardProvider, InMemoryClipboard};
pub use response::{ResponseFlags, WidgetResponse};
pub use stack_text::StackString;
pub use style::{
    AlignItems, FlexDirection, FlexWrap, JustifyContent, Position, Style, TextAlign, TextWrap,
};
pub use tag::UiTag;
pub use theme::Theme;
pub use tree::{HitTargetInfo, RetainedRevisionStatus, RetainedTreeRow, RetainedTreeState, UiTree};

/// Core prelude re-exporting essential geometry, styling, events, nodes, and tree primitives.
///
/// Designed to be imported via wildcard `use irisui_core::prelude::*;` or through the `irisui` facade.
pub mod prelude {
    pub use crate::{
        AlignItems, Border, BoxShadow, CanvasOrigin, CanvasPrimitive, ClipboardProvider, Color,
        CornerRadii, DirtyFlags, DispatchResult, EventDispatcher, EventState,
        ExternalTextureComposite, ExternalTextureId, FileDropTarget, FlexDirection, FlexWrap,
        FocusManager, HitTargetInfo, HitTestResult, ImeEvent, InMemoryClipboard, InputModifiers,
        Insets, InteractionEvent, IrisCoreError, IrisSurfaceFrameFlags, JustifyContent, KeyCode,
        MemoCache, MouseButton, Point, PopupMenuState, Position, Rect, ResponseFlags,
        RetainedRevisionStatus, RetainedTreeRow, RetainedTreeState, Size, StackString, Style,
        SurfaceRefreshMode, TextAlign, TextMeasurer, TextWrap, Theme, UiEvent, UiIcon, UiLayer,
        UiTag, UiTree, WidgetCursor, WidgetId, WidgetNode, WidgetResponse, WidgetRole, WidgetState,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_arena_creation_and_reparenting() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root should be created");
        let child1 = tree.create_node();
        let child2 = tree.create_node();

        assert_eq!(tree.len(), 3);
        assert!(tree.add_child(root, child1).is_ok());
        assert!(tree.add_child(root, child2).is_ok());

        assert_eq!(tree.get(root).unwrap().children.len(), 2);
        assert_eq!(tree.get(child1).unwrap().parent, Some(root));
        assert_eq!(tree.get(child2).unwrap().parent, Some(root));
    }

    #[test]
    fn test_circular_reference_prevention() {
        let mut tree = UiTree::new();
        let root = tree.create_root().unwrap();
        let child = tree.create_node();
        let grand_child = tree.create_node();

        assert!(tree.add_child(root, child).is_ok());
        assert!(tree.add_child(child, grand_child).is_ok());

        // Attempting to make root a child of grand_child must fail with CircularHierarchy error
        let result = tree.add_child(grand_child, root);
        assert!(matches!(
            result,
            Err(IrisCoreError::CircularHierarchy { .. })
        ));
    }

    #[test]
    fn test_color_hex_and_lerp() {
        let col = Color::hex("#ff0000");
        assert_eq!(col, Color::RED);

        let black = Color::BLACK;
        let white = Color::WHITE;
        let mid = black.lerp(white, 0.5);
        assert!((mid.r - 0.5).abs() < 0.01);
        assert!((mid.g - 0.5).abs() < 0.01);
        assert!((mid.b - 0.5).abs() < 0.01);
    }

    #[test]
    fn test_dirty_flag_propagation() {
        let mut node = WidgetNode::new(WidgetId::default());
        assert!(node.dirty.contains(DirtyFlags::ALL));

        node.clear_dirty(DirtyFlags::ALL);
        assert!(!node.dirty.intersects(DirtyFlags::ALL));

        node.mark_dirty(DirtyFlags::LAYOUT);
        assert!(node.dirty.contains(DirtyFlags::LAYOUT));
        assert!(!node.dirty.contains(DirtyFlags::PAINT));
    }

    #[test]
    fn test_focus_manager_and_event_dispatcher() {
        let mut tree = UiTree::new();
        let root = tree.create_root().unwrap();
        if let Some(node) = tree.get_mut(root) {
            node.interactive = false;
            node.computed_rect = Rect::new(0.0, 0.0, 500.0, 500.0);
        }
        let btn1 = tree.create_node();
        let btn2 = tree.create_node();

        if let Some(node) = tree.get_mut(btn1) {
            node.interactive = true;
            node.computed_rect = Rect::new(0.0, 0.0, 100.0, 30.0);
        }
        if let Some(node) = tree.get_mut(btn2) {
            node.interactive = true;
            node.computed_rect = Rect::new(0.0, 40.0, 100.0, 30.0);
        }

        let _ = tree.add_child(root, btn1);
        let _ = tree.add_child(root, btn2);

        let mut focus = FocusManager::new();

        // Advance focus with Tab key
        focus.advance_focus(&tree, false);
        assert_eq!(focus.focused, Some(btn1));

        focus.advance_focus(&tree, false);
        assert_eq!(focus.focused, Some(btn2));

        focus.advance_focus(&tree, false);
        assert_eq!(focus.focused, Some(btn1));

        // Clear focus and test mouse click event generation
        focus.clear_focus();

        let events_down = EventDispatcher::dispatch(
            &mut tree,
            &mut focus,
            UiEvent::MouseDown {
                button: MouseButton::Left,
                point: Point::new(50.0, 15.0),
            },
        );
        assert!(
            events_down
                .iter()
                .any(|(id, e)| *id == btn1 && *e == InteractionEvent::FocusGained)
        );

        let events_up = EventDispatcher::dispatch(
            &mut tree,
            &mut focus,
            UiEvent::MouseUp {
                button: MouseButton::Left,
                point: Point::new(50.0, 15.0),
            },
        );
        assert!(events_up.iter().any(|(id, e)| *id == btn1
            && *e
                == InteractionEvent::Click {
                    button: MouseButton::Left
                }));
    }

    #[test]
    fn test_ime_event_dispatching() {
        let mut tree = UiTree::new();
        let root = tree.create_root().unwrap();
        let input_id = tree.create_node();

        if let Some(node) = tree.get_mut(input_id) {
            node.interactive = true;
            node.computed_rect = Rect::new(10.0, 10.0, 200.0, 30.0);
        }
        let _ = tree.add_child(root, input_id);

        let mut focus = FocusManager::new();
        focus.set_focus(input_id);

        assert_eq!(
            focus.get_ime_cursor_area(&tree),
            Some(Rect::new(10.0, 10.0, 200.0, 30.0))
        );

        // Preedit event
        let events_preedit = EventDispatcher::dispatch(
            &mut tree,
            &mut focus,
            UiEvent::Ime(ImeEvent::Preedit("にほん".into(), Some((0, 3)))),
        );
        assert_eq!(
            events_preedit,
            vec![(
                input_id,
                InteractionEvent::ImePreedit {
                    text: "にほん".into(),
                    cursor: Some((0, 3)),
                }
            )]
        );

        // Commit event
        let events_commit = EventDispatcher::dispatch(
            &mut tree,
            &mut focus,
            UiEvent::Ime(ImeEvent::Commit("日本".into())),
        );
        assert_eq!(
            events_commit,
            vec![(
                input_id,
                InteractionEvent::ImeCommit {
                    text: "日本".into()
                }
            )]
        );
    }

    #[test]
    fn test_node_texture_uv_and_tint() {
        let mut tree = UiTree::new();
        let id1 = tree.create_node();
        let id2 = tree.create_node();

        let node = WidgetNode::new(id1)
            .with_texture_uv([0.25, 0.0, 0.50, 1.0])
            .with_texture_tint(Color::rgba(0.9, 0.9, 1.0, 0.8));

        assert_eq!(node.texture_uv, Some([0.25, 0.0, 0.50, 1.0]));
        assert_eq!(node.texture_tint, Some(Color::rgba(0.9, 0.9, 1.0, 0.8)));

        let mut node2 = WidgetNode::new(id2);
        node2.set_texture_uv([0.5, 0.0, 0.75, 1.0]);
        node2.set_texture_tint(Color::WHITE);
        assert_eq!(node2.texture_uv, Some([0.5, 0.0, 0.75, 1.0]));
        assert_eq!(node2.texture_tint, Some(Color::WHITE));
    }

    #[test]
    fn test_focus_manager_auto_sync_focus_state() {
        let mut tree = UiTree::new();
        let root = tree.create_root().unwrap();
        let input_id = tree.create_node();
        if let Some(node) = tree.get_mut(input_id) {
            node.tag = 42;
            node.role = crate::node::WidgetRole::TextInput;
            node.interactive = true;
            node.computed_rect = Rect::new(10.0, 10.0, 200.0, 30.0);
        }
        let _ = tree.add_child(root, input_id);

        let mut focus = FocusManager::new();
        assert!(!focus.has_focus());
        assert!(!tree.is_tag_focused(42));

        // 1. Begin active text edit session
        tree.event_state
            .start_text_edit(Some(input_id), 42, "hello", 5, None);
        assert!(tree.is_tag_focused(42));
        assert!(tree.event_state.has_text_input_focus());

        // 2. Auto-sync aligns focus to the active text edit session
        let cleared = focus.auto_sync_focus_state(&tree);
        assert!(!cleared);
        assert!(focus.has_focus());
        assert_eq!(focus.focused_tag(), Some(42));
        assert_eq!(focus.focused, Some(input_id));

        // 3. Clear text edit session in tree
        tree.event_state.clear_text_edit();
        assert!(!tree.event_state.has_text_input_focus());

        // 4. Auto-sync automatically drops focus and returns true
        let cleared = tree.auto_sync_focus_state(&mut focus);
        assert!(cleared);
        assert!(!focus.has_focus());
        assert_eq!(focus.focused_tag(), None);
        assert_eq!(focus.focused, None);

        // 5. dispatch_event_with_focus keeps focus synced during dispatch
        tree.event_state
            .start_text_edit(Some(input_id), 42, "world", 5, None);
        focus.set_focus_tag(42);

        // Escape clears popups/text edit in dispatch if configured or outside click occurs
        tree.event_state.clear_text_edit();
        let mouse_move = UiEvent::MouseMove {
            point: Point::new(300.0, 300.0),
        };
        tree.dispatch_event_with_focus(&mouse_move, &mut focus);
        assert!(!focus.has_focus());
    }
}
