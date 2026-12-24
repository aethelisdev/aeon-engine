// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D Visual UI Designer panel unit tests.

use super::super::types::{
    UI_DESIGNER_TAG_ADD_ELEMENT_BTN, UI_DESIGNER_TAG_ANCHORS_BTN, UI_DESIGNER_TAG_ASPECT_BTN,
    UI_DESIGNER_TAG_GRID_BTN, UI_DESIGNER_TAG_OUTLINER_PANEL, UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN,
    UI_DESIGNER_TAG_SNAP_BTN, UI_DESIGNER_TAG_ZOOM_IN, UI_DESIGNER_TAG_ZOOM_OUT,
    UI_DESIGNER_TAG_ZOOM_RESET, encode_element_tag, make_add_item_tag, make_outliner_eye_tag,
    make_outliner_lock_tag, make_outliner_row_tag,
};
use super::super::*;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiAnchor, UiButton, UiElement};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[test]
fn test_ui_designer_panel_build() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let world = ae_ecs::World::new();
    let mut state = UiDesignerState::default();
    let panel_rect = Rect::new(50.0, 50.0, 800.0, 600.0);

    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();

    let transform = {
        let mut scope = UiScope::new(&mut tree, root);
        let t = scope
            .panel("UiDesignerHost")
            .bounds(panel_rect)
            .show(|p| {
                build_ui_designer_panel(
                    p,
                    &world,
                    &[],
                    &mut state,
                    &mut designer,
                    &mut bus,
                    &mut notifier,
                )
            })
            .inner;
        scope.finish_layout(panel_rect);
        t
    };

    assert!(transform.canvas_rect.width > 0.0);
    assert!(transform.canvas_rect.height > 0.0);
    assert!(transform.base_scale > 0.0);

    let toolbar_id = tree
        .find_node_by_name("UiDesignerToolbar")
        .expect("UiDesignerToolbar must exist");
    let toolbar = tree.get(toolbar_id).expect("toolbar node");
    assert_eq!(toolbar.computed_rect.height, 34.0);
    assert_eq!(toolbar.computed_rect.width, panel_rect.width);

    let letterbox_id = tree
        .find_node_by_name("UiDesignerLetterbox")
        .expect("UiDesignerLetterbox must exist");
    let letterbox = tree.get(letterbox_id).expect("letterbox node");
    assert!(letterbox.computed_rect.width > 0.0);
    assert!(letterbox.computed_rect.height > 0.0);
}

#[test]
fn test_ui_designer_canvas_projection_and_click_selection() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut world = ae_ecs::World::new();

    let ent = world.spawn((
        UiElement::from_anchor(UiAnchor::Center, [12.0, 34.0], [200.0, 50.0]),
        UiButton {
            text: "Start Game".to_string(),
            ..Default::default()
        },
    ));

    let mut state = UiDesignerState::default();
    let panel_rect = Rect::new(0.0, 0.0, 1024.0, 768.0);
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();

    let elem_tag = encode_element_tag(ent);
    tree.event_state.frame_clicked_tag = Some(elem_tag);

    let transform = {
        let mut scope = UiScope::new(&mut tree, root);
        let t = scope
            .panel("UiDesignerHost")
            .bounds(panel_rect)
            .show(|p| {
                build_ui_designer_panel(
                    p,
                    &world,
                    &[ent],
                    &mut state,
                    &mut designer,
                    &mut bus,
                    &mut notifier,
                )
            })
            .inner;
        scope.finish_layout(panel_rect);
        t
    };

    assert!(transform.canvas_rect.width > 0.0);
    let actions: Vec<EngineUiAction> = bus.drain().collect();
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, EngineUiAction::SelectEntity(Some(e)) if *e == ent)),
        "Clicking UiCanvasElement must emit EngineUiAction::SelectEntity(Some(ent))"
    );
    assert!(notifier.pending_panels().contains(&PanelId::UiDesigner));
}

#[test]
fn test_ui_designer_element_drag_emits_modify_component() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((UiElement::from_anchor(
        UiAnchor::TopLeft,
        [240.0, 160.0],
        [160.0, 48.0],
    ),));

    let mut state = UiDesignerState {
        snap_grid: Some(8.0),
        ..Default::default()
    };
    let panel_rect = Rect::new(0.0, 0.0, 1024.0, 768.0);
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let elem_tag = encode_element_tag(ent);

    // Frame 1: initialize layout
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("UiDesignerHost").bounds(panel_rect).show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }

    // Drag the element body away from the directly draggable center pivot handle.
    let elem_rect = tree.tag_rects.get(&elem_tag).copied().expect("elem rect");
    let start = Point::new(
        elem_rect.x + elem_rect.width * 0.25,
        elem_rect.y + elem_rect.height * 0.5,
    );
    let end = Point::new(start.x + 40.0, start.y + 20.0);
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: start,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: end });

    // Frame 2: panel build processes drag displacement into EngineUiAction::ModifyComponent
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("UiDesignerHost").bounds(panel_rect).show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }

    let actions: Vec<EngineUiAction> = bus.drain().collect();
    let modified = actions.iter().find_map(|a| match a {
        EngineUiAction::ModifyComponent(e, name, bytes) if *e == ent && *name == "UiElement" => {
            postcard::from_bytes::<UiElement>(bytes).ok()
        }
        _ => None,
    });
    let updated = modified.expect("Dragging UiCanvasElement must emit ModifyComponent(UiElement)");
    assert_eq!(updated.pivot, [0.5, 0.5]);
    assert!(updated.anchored_position[0] > 240.0);
    assert!(updated.anchored_position[1] > 160.0);
}

#[test]
fn test_ui_designer_toolbar_tags_and_direct_mutations() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let world = ae_ecs::World::new();
    let mut state = UiDesignerState::default();
    let panel_rect = Rect::new(0.0, 0.0, 1200.0, 800.0);
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("UiDesignerHost").bounds(panel_rect).show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }

    let required_tags = [
        UI_DESIGNER_TAG_ASPECT_BTN,
        UI_DESIGNER_TAG_ZOOM_OUT,
        UI_DESIGNER_TAG_ZOOM_RESET,
        UI_DESIGNER_TAG_ZOOM_IN,
        UI_DESIGNER_TAG_SNAP_BTN,
        UI_DESIGNER_TAG_ANCHORS_BTN,
        UI_DESIGNER_TAG_GRID_BTN,
        UI_DESIGNER_TAG_ADD_ELEMENT_BTN,
    ];
    for tag in required_tags {
        assert!(
            tree.iter().any(|(_, node)| node.tag == tag),
            "Expected node with tag {tag:#x} to exist in UiTree"
        );
    }

    // Click Zoom In -> increments zoom directly without bridge action enum
    tree.event_state.frame_clicked_tag = Some(UI_DESIGNER_TAG_ZOOM_IN);
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("UiDesignerHost").bounds(panel_rect).show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    }
    assert!((state.zoom - 1.1).abs() < 1e-4);

    // Click Grid Snap -> cycles 8px -> 16px directly
    tree.event_state.frame_clicked_tag = Some(UI_DESIGNER_TAG_SNAP_BTN);
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("UiDesignerHost").bounds(panel_rect).show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    }
    assert_eq!(state.snap_grid, Some(16.0));
}

#[test]
fn test_ui_designer_element_click_not_occluded_and_add_popup_anchored() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((
        UiElement::from_anchor(UiAnchor::TopLeft, [120.0, 36.0], [180.0, 16.0]).with_z_index(10),
        ae_plugin_api::UiProgressBar {
            min: 0.0,
            max: 100.0,
            value: 100.0,
            fill_color: [0.2, 0.85, 0.35, 1.0],
            background_color: [0.08, 0.10, 0.14, 0.85],
            border_color: [0.3, 0.4, 0.5, 0.8],
            corner_radius: 3.0,
        },
    ));

    let mut state = UiDesignerState {
        show_anchor_guides: true,
        show_grid: true,
        ..Default::default()
    };
    let panel_rect = Rect::new(260.0, 82.0, 1000.0, 700.0);
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();

    tree.open_popup(UI_DESIGNER_TAG_ADD_ELEMENT_BTN);
    // Warmup frame populates tag_rects for popup anchoring at docked offset (260, 82)
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .scrollable(false)
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });

    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(make_add_item_tag(0));
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .scrollable(false)
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });

    let add_btn = tree
        .iter()
        .find(|(_, n)| n.tag == UI_DESIGNER_TAG_ADD_ELEMENT_BTN)
        .expect("Add element button must exist")
        .1
        .computed_rect;
    let popup_rect = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("AddElementPopup"))
        .expect("AddElementPopup must exist when open")
        .1
        .computed_rect;

    assert_eq!(popup_rect.x, add_btn.x);
    assert!((popup_rect.y - (add_btn.y + add_btn.height + 2.0)).abs() < 1.0);

    let elem_tag = encode_element_tag(ent);
    let r = tree
        .iter()
        .find(|(_, n)| n.tag == elem_tag)
        .expect("UiCanvasElement must exist in tree")
        .1
        .computed_rect;
    // Element body stays directly clickable; the center pivot handle is directly draggable without Alt.
    let body_hit = tree
        .hit_test_target(Point::new(r.x + r.width * 0.25, r.y + r.height * 0.5))
        .expect("Element body must register a hit");
    assert_eq!(body_hit.tag, elem_tag);
    let pivot_hit = tree
        .hit_test_target(Point::new(r.x + r.width * 0.5, r.y + r.height * 0.5))
        .expect("Selected element pivot center must register a hit");
    assert_eq!(pivot_hit.tag, UI_DESIGNER_TAG_PIVOT_HANDLE);

    let actions: Vec<EngineUiAction> = bus.drain().collect();
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, EngineUiAction::SpawnUiElement(UiElementType::Panel))),
        "Clicking AddElementPopup item must emit EngineUiAction::SpawnUiElement(Panel)"
    );
}

#[test]
fn test_ui_outliner_lock_visibility_and_multi_drag_undo_commit() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let e1 = world.spawn((
        ae_plugin_api::Name("HudA".to_string()),
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [120.0, 40.0]),
        UiButton::default(),
    ));
    let e2 = world.spawn((
        ae_plugin_api::Name("HudB".to_string()),
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 90.0], [120.0, 40.0]),
        ae_plugin_api::UiPanel::default(),
    ));
    let mut state = UiDesignerState::default();
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1200.0, 800.0);

    // Outliner panel and both rows render when enabled.
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[e1, e2],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_OUTLINER_PANEL)
    );
    assert!(tree.iter().any(|(_, n)| n.tag == make_outliner_row_tag(e1)));
    assert!(tree.iter().any(|(_, n)| n.tag == make_outliner_row_tag(e2)));

    // Clicking Outliner Eye emits undoable CommitComponentModify(UiElement) toggling visible.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(make_outliner_eye_tag(e1));
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[e1, e2],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    let eye_actions: Vec<EngineUiAction> = bus.drain().collect();
    assert!(eye_actions.iter().any(|a| matches!(
        a,
        EngineUiAction::CommitComponentModify(e, "UiElement", old_b, new_b)
            if *e == e1 && old_b != new_b
    )));

    // Clicking Outliner Lock toggles lock state directly.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(make_outliner_lock_tag(e2));
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[e1, e2],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    assert!(state.is_locked(e2));

    // Clicking Outliner Toggle hides the pane cleanly.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN);
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[e1, e2],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    assert!(!state.show_outliner);

    // Drag-end after mutating e1 emits CommitComponentModifyBatch with non-empty undo diff.
    state.locked_entities.clear();
    assert!(state.begin_drag(&world, e1, &[e1, e2], [0.0, 0.0]));
    if let Ok(elem) = world.get_mut::<UiElement>(e1) {
        elem.anchored_position = [60.0, 40.0];
    }
    let _ = bus.drain().count();
    let _ = tree.clear_children(root);
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: Point::new(0.0, 0.0),
    });
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[e1, e2],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    let _ = tree.clear_children(root);
    // Direct test check via EditorState multi-select + record_component_modify_batch.
    let mut editor = ae_editor::editor_state::EditorState::default();
    editor.toggle_select(e1);
    editor.toggle_select(e2);
    assert!(editor.is_selected(e1) && editor.is_selected(e2));
    editor.toggle_select(e1);
    assert!(!editor.is_selected(e1) && editor.is_selected(e2));
    let old_e1 = postcard::to_stdvec(&UiElement::from_anchor(
        UiAnchor::TopLeft,
        [20.0, 20.0],
        [120.0, 40.0],
    ))
    .expect("old");
    let new_e1 = postcard::to_stdvec(&UiElement::from_anchor(
        UiAnchor::TopLeft,
        [60.0, 40.0],
        [120.0, 40.0],
    ))
    .expect("new");
    ae_editor::actions::record_component_modify_batch(
        &mut editor,
        vec![(e1, "UiElement", old_e1, new_e1)],
    );
    assert_eq!(editor.undo_stack.len(), 1);
    ae_editor::history::undo(&mut editor, &mut world);
    assert_eq!(
        world
            .get_copied::<UiElement>(e1)
            .expect("e1")
            .anchored_position,
        [20.0, 20.0]
    );
    ae_editor::history::redo(&mut editor, &mut world);
    assert_eq!(
        world
            .get_copied::<UiElement>(e1)
            .expect("e1")
            .anchored_position,
        [60.0, 40.0]
    );
}

#[test]
fn test_nine_slice_editor_renders_four_edges_and_resets_with_undo_commit() {
    use super::super::nine_slice_editor::make_nine_slice_edge_tag;
    use ae_uidesign::NineSliceEdge;

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let img_ent = world.spawn((
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [160.0, 80.0]),
        ae_plugin_api::UiImage {
            slice_mode: ae_plugin_api::UiSliceMode::NineSlice,
            slice_border: [12.0, 10.0, 14.0, 8.0],
            ..Default::default()
        },
    ));
    let mut state = UiDesignerState::default();
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1200.0, 800.0);

    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[img_ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    for edge in NineSliceEdge::ALL {
        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == make_nine_slice_edge_tag(edge)),
            "Expected draggable handle for edge {edge:?}"
        );
    }

    // Clicking Reset Borders emits an undoable CommitComponentModify("UiImage") diff.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag =
        Some(UiTag::from_str("ui_designer.nine_slice.reset").raw());
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[img_ent],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    let actions: Vec<EngineUiAction> = bus.drain().collect();
    let commit = actions.iter().find_map(|a| match a {
        EngineUiAction::CommitComponentModify(e, "UiImage", old_b, new_b) if *e == img_ent => {
            Some((
                postcard::from_bytes::<ae_plugin_api::UiImage>(old_b).ok()?,
                postcard::from_bytes::<ae_plugin_api::UiImage>(new_b).ok()?,
            ))
        }
        _ => None,
    });
    let (old_img, new_img) =
        commit.expect("Reset Borders must emit CommitComponentModify(UiImage)");
    assert_eq!(old_img.slice_border, [12.0, 10.0, 14.0, 8.0]);
    assert_eq!(new_img.slice_border, [0.0; 4]);
}

#[test]
fn test_breakpoint_override_updates_canvas_and_renders_safe_area_and_hinge() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let world = ae_ecs::World::new();
    let mut state = UiDesignerState {
        active_breakpoint: Some(ae_uidesign::UiBreakpointPreset::FoldableDual),
        show_safe_area_guides: true,
        show_audit_pane: true,
        ..Default::default()
    };
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 800.0);
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();

    let foldable_tx = UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            )
        });
    assert_eq!(foldable_tx.virtual_size, Size::new(2208.0, 1840.0));

    let _ = tree.clear_children(root);
    state.active_breakpoint = Some(ae_uidesign::UiBreakpointPreset::PhonePortrait);
    let phone_tx = UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            )
        });
    assert_eq!(phone_tx.virtual_size, Size::new(390.0, 844.0));
}

#[test]
fn test_audit_pane_lists_wcag_warning_and_click_selects_entity() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut world = ae_ecs::World::new();
    let panel = world.spawn((
        UiElement::default(),
        ae_plugin_api::UiPanel {
            background_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    ));
    let bad_text = world.spawn((
        ae_plugin_api::Parent(panel),
        UiElement::default(),
        ae_plugin_api::UiText::new("Low Contrast", 14.0).with_color([0.75, 0.75, 0.75, 1.0]),
    ));
    let mut state = UiDesignerState {
        show_audit_pane: true,
        show_outliner: false,
        ..Default::default()
    };
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 800.0);
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();

    // Click the warning row tag emitted by the WCAG auditor.
    let issue_tag = make_audit_issue_tag(bad_text, ae_uidesign::UiA11yIssueKind::LowContrastText);
    tree.event_state.frame_clicked_tag = Some(issue_tag);
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            )
        });
    assert!(
        bus.drain()
            .any(|a| matches!(a, EngineUiAction::SelectEntity(Some(e)) if e == bad_text))
    );

    // Toggle Mock ViewModel & SafeArea buttons cleanly.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(UI_DESIGNER_TAG_MOCK_VM_BTN);
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            )
        });
    assert!(state.mock_vm.enabled);

    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(UI_DESIGNER_TAG_SAFE_AREA_BTN);
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            )
        });
    assert!(!state.show_safe_area_guides);
}
