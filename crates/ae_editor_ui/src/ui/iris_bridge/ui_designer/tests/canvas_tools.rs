// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests verifying UI Designer canvas rulers, smart snap toggles, 8-point resize/rotation
//! handles, lock suppression, and pivot-preserving Undo/Redo batch commits.

use super::super::canvas::{
    UI_DESIGNER_TAG_GROUP_MOVE_HANDLE, UI_DESIGNER_TAG_PIVOT_HANDLE, UI_DESIGNER_TAG_ROTATE_HANDLE,
    make_resize_handle_tag,
};
use super::super::panel::build_ui_designer_panel;
use super::super::types::{
    UI_DESIGNER_TAG_RULERS_BTN, UI_DESIGNER_TAG_SMART_SNAP_BTN, UiDesignerPanelState,
    UiDesignerState,
};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiAnchor, UiElement, UiRect};
use ae_uidesign::UiResizeHandle;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[test]
fn test_canvas_transform_handles_respect_lock_and_pivot_keeps_rect() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let orig = UiElement::from_anchor(UiAnchor::TopLeft, [100.0, 80.0], [160.0, 60.0]);
    let ent = world.spawn((orig,));

    let mut state = UiDesignerState::default();
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 800.0);

    // 1. Single unlocked selection renders all 8 resize handles + rotation knob + toolbar toggles.
    UiScope::new(&mut tree, root)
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
            );
        });
    for handle in UiResizeHandle::ALL {
        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == make_resize_handle_tag(handle)),
            "missing resize handle {handle:?}"
        );
    }
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_ROTATE_HANDLE)
    );
    // Pivot handle is directly draggable without requiring Alt.
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_PIVOT_HANDLE)
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_SMART_SNAP_BTN)
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_RULERS_BTN)
    );

    // 2. Clicking Pivot TL commits an Undo/Redo batch preserving visual bounds.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(UiTag::from_str("ui_designer.pivot.tl").raw());
    UiScope::new(&mut tree, root)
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
            );
        });
    let emitted = bus.drain();
    let Some(EngineUiAction::CommitComponentModifyBatch(batch)) = emitted.into_iter().next() else {
        panic!("expected CommitComponentModifyBatch for pivot change");
    };
    assert_eq!(batch.len(), 1);
    let new_el: UiElement = postcard::from_bytes(&batch[0].3).expect("decode new UiElement");
    assert_eq!(new_el.pivot, [0.0, 0.0]);
    let parent = UiRect::new(0.0, 0.0, 1280.0, 720.0);
    assert_eq!(
        new_el.compute_rect_in_parent(parent),
        orig.compute_rect_in_parent(parent)
    );

    // 3. Locking the entity suppresses resize and rotation handles.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = None;
    state.locked_entities.insert(ent);
    UiScope::new(&mut tree, root)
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
            );
        });
    assert!(
        !tree
            .iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_ROTATE_HANDLE)
    );

    // 4. Toolbar toggles flip smart_snap_enabled and show_rulers cleanly.
    let _ = tree.clear_children(root);
    tree.event_state.frame_clicked_tag = Some(UI_DESIGNER_TAG_RULERS_BTN);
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
            );
        });
    assert!(!state.show_rulers);
}

#[test]
fn test_multi_selection_group_gizmo_and_resize_smart_snap() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let el_a = UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, [100.0, 100.0], [100.0, 60.0])
    };
    let el_b = UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, [200.0, 160.0], [100.0, 60.0])
    };
    let sib = UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, [400.0, 80.0], [80.0, 180.0])
    };
    let a = world.spawn((el_a,));
    let b = world.spawn((el_b,));
    let _s = world.spawn((sib,));

    let mut state = UiDesignerState::default();
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 800.0);

    let render =
        |tree: &mut UiTree,
         world: &ae_ecs::World,
         sel: &[ae_ecs::Entity],
         state: &mut UiDesignerState,
         designer: &mut UiDesignerPanelState,
         bus: &mut ActionBus<EngineUiAction>,
         notifier: &mut DeferredNotifier<crate::ui::panel_layout::PanelId>| {
            let _ = tree.clear_children(root);
            let mut scope = UiScope::new(tree, root);
            scope
                .panel("UiDesignerHost")
                .bounds(panel_rect)
                .show(|p| build_ui_designer_panel(p, world, sel, state, designer, bus, notifier));
            scope.finish_layout(panel_rect);
        };

    // Multi-selection renders group move grip, 8 group resize handles, rotate, and pivot handles.
    render(
        &mut tree,
        &world,
        &[a, b],
        &mut state,
        &mut designer,
        &mut bus,
        &mut notifier,
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_GROUP_MOVE_HANDLE)
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_ROTATE_HANDLE)
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_PIVOT_HANDLE)
    );
    for handle in UiResizeHandle::ALL {
        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == make_resize_handle_tag(handle)),
            "missing group resize handle {handle:?}"
        );
    }

    // Dragging group MiddleRight handle near sibling x=400 (+97px virtual delta) triggers snap.
    let zoom = designer.last_transform.zoom;
    let right_tag = make_resize_handle_tag(UiResizeHandle::MiddleRight);
    let rrect = tree
        .tag_rects
        .get(&right_tag)
        .copied()
        .expect("right handle rect");
    let rstart = Point::new(rrect.x + rrect.width * 0.5, rrect.y + rrect.height * 0.5);
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: rstart,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove {
        point: Point::new(rstart.x + 97.0 * zoom, rstart.y),
    });
    render(
        &mut tree,
        &world,
        &[a, b],
        &mut state,
        &mut designer,
        &mut bus,
        &mut notifier,
    );
    assert!(
        !state.active_snap_guides.is_empty(),
        "expected smart snap guide while resizing toward sibling x=400"
    );
    let mods: Vec<_> = bus.drain().collect();
    assert!(
        mods.iter().any(
            |act| matches!(act, EngineUiAction::ModifyComponent(e, "UiElement", _) if *e == a)
        )
    );
    assert!(
        mods.iter().any(
            |act| matches!(act, EngineUiAction::ModifyComponent(e, "UiElement", _) if *e == b)
        )
    );

    // Releasing drag clears active snap guides.
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: Point::new(rstart.x + 97.0 * zoom, rstart.y),
    });
    render(
        &mut tree,
        &world,
        &[a, b],
        &mut state,
        &mut designer,
        &mut bus,
        &mut notifier,
    );
    assert!(state.active_snap_guides.is_empty());

    // Dragging group move grip translates both selected entities together.
    let move_tag = UI_DESIGNER_TAG_GROUP_MOVE_HANDLE;
    let mrect = tree
        .tag_rects
        .get(&move_tag)
        .copied()
        .expect("group move rect");
    let mstart = Point::new(mrect.x + mrect.width * 0.5, mrect.y + mrect.height * 0.5);
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: mstart,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove {
        point: Point::new(mstart.x + 24.0 * zoom, mstart.y + 16.0 * zoom),
    });
    render(
        &mut tree,
        &world,
        &[a, b],
        &mut state,
        &mut designer,
        &mut bus,
        &mut notifier,
    );
    let move_mods: Vec<_> = bus.drain().collect();
    assert!(
        move_mods.iter().any(
            |act| matches!(act, EngineUiAction::ModifyComponent(e, "UiElement", _) if *e == a)
        )
    );
    assert!(
        move_mods.iter().any(
            |act| matches!(act, EngineUiAction::ModifyComponent(e, "UiElement", _) if *e == b)
        )
    );
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: Point::new(mstart.x + 24.0 * zoom, mstart.y + 16.0 * zoom),
    });

    // Locking both entities suppresses group gizmo handles.
    state.locked_entities.insert(a);
    state.locked_entities.insert(b);
    render(
        &mut tree,
        &world,
        &[a, b],
        &mut state,
        &mut designer,
        &mut bus,
        &mut notifier,
    );
    assert!(
        !tree
            .iter()
            .any(|(_, n)| n.tag == UI_DESIGNER_TAG_GROUP_MOVE_HANDLE)
    );
}

#[test]
fn test_outliner_shift_click_emits_range_and_ctrl_click_emits_toggle() {
    use super::super::types::make_outliner_row_tag;

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let e0 = world.spawn((UiElement::from_anchor(
        UiAnchor::TopLeft,
        [0.0, 0.0],
        [40.0, 20.0],
    ),));
    let e1 = world.spawn((UiElement::from_anchor(
        UiAnchor::TopLeft,
        [0.0, 30.0],
        [40.0, 20.0],
    ),));
    let e2 = world.spawn((UiElement::from_anchor(
        UiAnchor::TopLeft,
        [0.0, 60.0],
        [40.0, 20.0],
    ),));
    let mut state = UiDesignerState::default();
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 800.0);

    // Shift+Click emits SelectEntityRange carrying ordered outliner rows.
    tree.event_state.modifiers.shift = true;
    tree.event_state.modifiers.ctrl = false;
    tree.event_state.frame_clicked_tag = Some(make_outliner_row_tag(e2));
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[e0],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    let shift_actions: Vec<_> = bus.drain().collect();
    assert!(matches!(
        shift_actions.as_slice(),
        [EngineUiAction::SelectEntityRange { ordered, target }]
            if ordered == &vec![e0, e1, e2] && *target == e2
    ));

    // Ctrl+Click continues to emit ToggleSelectEntity.
    let _ = tree.clear_children(root);
    tree.event_state.modifiers.shift = false;
    tree.event_state.modifiers.ctrl = true;
    tree.event_state.frame_clicked_tag = Some(make_outliner_row_tag(e1));
    UiScope::new(&mut tree, root)
        .panel("UiDesignerHost")
        .bounds(panel_rect)
        .show(|p| {
            build_ui_designer_panel(
                p,
                &world,
                &[e0],
                &mut state,
                &mut designer,
                &mut bus,
                &mut notifier,
            );
        });
    let ctrl_actions: Vec<_> = bus.drain().collect();
    assert!(matches!(
        ctrl_actions.as_slice(),
        [EngineUiAction::ToggleSelectEntity(ent)] if *ent == e1
    ));
}

#[test]
fn test_canvas_preview_uses_real_style_engine_and_taffy_reflow() {
    use ae_plugin_api::{Parent, UiButton, UiCanvas, UiLayoutGroup, UiLayoutType, UiText};
    use ae_ui::reactive::style::{
        UiStyleDeclValue, UiStyleProperty, UiStyleRuleDecl, UiThemeAsset, UiTokenValue,
    };
    use ae_uidesign::{UiPseudoStateLock, UiSizingMode};

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let canvas = world.spawn((
        UiCanvas::default(),
        UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
    ));
    let row = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [500.0, 60.0]),
        UiLayoutGroup {
            layout_type: UiLayoutType::Horizontal,
            spacing: 10.0,
            padding: [0.0; 4],
        },
    ));
    let first = world.spawn((
        Parent(row),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [120.0, 40.0]),
        UiButton::default(),
        UiText::new("Hi", 16.0),
    ));
    let _second = world.spawn((
        Parent(row),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [80.0, 40.0]),
    ));

    let mut state = UiDesignerState::default();
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 800.0);

    let mut render_and_collect =
        |tree: &mut UiTree, state: &mut UiDesignerState, designer: &mut UiDesignerPanelState| {
            let _ = tree.clear_children(root);
            let mut scope = UiScope::new(tree, root);
            scope.panel("UiDesignerHost").bounds(panel_rect).show(|p| {
                build_ui_designer_panel(
                    p,
                    &world,
                    &[first],
                    state,
                    designer,
                    &mut bus,
                    &mut notifier,
                )
            });
            scope.finish_layout(panel_rect);
            tree.iter()
                .map(|(_, n)| {
                    (
                        n.style.background_color,
                        n.style.border.color,
                        n.style.border.width,
                        n.computed_rect.width,
                    )
                })
                .collect::<Vec<_>>()
        };

    // Custom stylesheet color must appear directly in UiTree when pseudo_state_lock is Hover.
    let custom_hover = [0.12, 0.88, 0.34, 1.0];
    state.theme_loc_editor.stylesheet.add_rule(
        "UiButton:hover",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::Literal(UiTokenValue::Color(custom_hover)),
        }],
    );
    state.pseudo_state_lock = UiPseudoStateLock::Hover;
    state.sizing_mode_preview = UiSizingMode::Hug;
    let hug_nodes = render_and_collect(&mut tree, &mut state, &mut designer);
    let hug_hover = hug_nodes
        .iter()
        .find(|(bg, _, _, _)| {
            (bg.r - custom_hover[0]).abs() < 0.02
                && (bg.g - custom_hover[1]).abs() < 0.02
                && (bg.b - custom_hover[2]).abs() < 0.02
        })
        .copied()
        .expect("custom UiStyleEngine hover color must render on canvas");

    // Switching sizing mode to Fill expands the same styled overlay rectangle to fill remaining width.
    state.sizing_mode_preview = UiSizingMode::Fill { weight: 1.0 };
    let fill_nodes = render_and_collect(&mut tree, &mut state, &mut designer);
    let fill_hover = fill_nodes
        .iter()
        .find(|(bg, _, _, _)| {
            (bg.r - custom_hover[0]).abs() < 0.02
                && (bg.g - custom_hover[1]).abs() < 0.02
                && (bg.b - custom_hover[2]).abs() < 0.02
        })
        .copied()
        .expect("custom UiStyleEngine hover color must render on reflowed Fill rect");
    assert!(
        fill_hover.3 > hug_hover.3 * 2.0,
        "expected Fill width {} > 2x Hug width {}",
        fill_hover.3,
        hug_hover.3
    );

    // Switching theme to Light changes resolved baseline :pressed color through UiStyleEngine.
    state.theme_loc_editor.stylesheet.rules.clear();
    state.pseudo_state_lock = UiPseudoStateLock::Pressed;
    state.theme_loc_editor.theme = UiThemeAsset::dark_default();
    let dark_nodes = render_and_collect(&mut tree, &mut state, &mut designer);
    state.theme_loc_editor.theme = UiThemeAsset::light_default();
    let light_nodes = render_and_collect(&mut tree, &mut state, &mut designer);
    assert_ne!(
        dark_nodes
            .iter()
            .map(|(c, _, _, _)| (c.r, c.g, c.b))
            .collect::<Vec<_>>(),
        light_nodes
            .iter()
            .map(|(c, _, _, _)| (c.r, c.g, c.b))
            .collect::<Vec<_>>()
    );

    // Real ECS world and action bus (Undo stack) remain completely unmutated.
    assert_eq!(
        world
            .get_copied::<UiElement>(first)
            .expect("orig")
            .size_delta[0],
        120.0
    );
    assert!(bus.drain().next().is_none());
}

#[test]
fn test_audit_dropdown_fits_card_and_splitters_resize_side_panes() {
    use crate::ui::iris_bridge::ui_designer::panes::splitter::{
        MAX_SIDE_PANE_WIDTH, MIN_SIDE_PANE_WIDTH, apply_pane_resize_delta,
    };
    use crate::ui::iris_bridge::ui_designer::tags::{
        UI_DESIGNER_TAG_AUDIT_PANEL, UI_DESIGNER_TAG_BREAKPOINT_BTN, UI_DESIGNER_TAG_SPLIT_AUDIT,
        UI_DESIGNER_TAG_SPLIT_DEBUG, UI_DESIGNER_TAG_SPLIT_DIFF, UI_DESIGNER_TAG_SPLIT_OUTLINER,
        UI_DESIGNER_TAG_SPLIT_PROTO,
    };

    // Pure clamping & NaN boundary checks.
    assert_eq!(apply_pane_resize_delta(240.0, -40.0, true), 280.0);
    assert_eq!(apply_pane_resize_delta(212.0, 48.0, false), 260.0);
    assert_eq!(
        apply_pane_resize_delta(240.0, -900.0, true),
        MAX_SIDE_PANE_WIDTH
    );
    assert_eq!(
        apply_pane_resize_delta(240.0, 900.0, true),
        MIN_SIDE_PANE_WIDTH
    );
    assert_eq!(apply_pane_resize_delta(240.0, f32::NAN, true), 240.0);
    assert_eq!(
        apply_pane_resize_delta(f32::NAN, 10.0, false),
        MIN_SIDE_PANE_WIDTH
    );

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let world = ae_ecs::World::new();
    let mut state = UiDesignerState {
        show_outliner: true,
        show_audit_pane: true,
        show_prototype_pane: true,
        show_diff_pane: true,
        ..UiDesignerState::default()
    };
    let mut designer = UiDesignerPanelState::default();
    designer.debugger.enabled = true;
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let panel_rect = Rect::new(0.0, 0.0, 1920.0, 900.0);

    let render =
        |tree: &mut UiTree,
         state: &mut UiDesignerState,
         designer: &mut UiDesignerPanelState,
         bus: &mut ActionBus<EngineUiAction>,
         notifier: &mut DeferredNotifier<crate::ui::panel_layout::PanelId>| {
            let _ = tree.clear_children(root);
            let mut scope = UiScope::new(tree, root);
            scope
                .panel("UiDesignerHost")
                .bounds(panel_rect)
                .show(|p| build_ui_designer_panel(p, &world, &[], state, designer, bus, notifier));
            scope.finish_layout(panel_rect);
        };

    render(
        &mut tree,
        &mut state,
        &mut designer,
        &mut bus,
        &mut notifier,
    );

    // Auto (Aspect) dropdown stays strictly inside the Audit pane right edge.
    let audit_rect = tree
        .iter()
        .find(|(_, n)| n.tag == UI_DESIGNER_TAG_AUDIT_PANEL)
        .expect("audit pane")
        .1
        .computed_rect;
    let bp_rect = tree
        .iter()
        .find(|(_, n)| n.tag == UI_DESIGNER_TAG_BREAKPOINT_BTN)
        .expect("breakpoint dropdown")
        .1
        .computed_rect;
    assert!(
        bp_rect.x + bp_rect.width <= audit_rect.x + audit_rect.width - 8.0,
        "Auto (Aspect) dropdown overflows Audit pane: bp={bp_rect:?} audit={audit_rect:?}"
    );

    // All 5 draggable splitters exist with ColResize hover cursor.
    for tag in [
        UI_DESIGNER_TAG_SPLIT_OUTLINER,
        UI_DESIGNER_TAG_SPLIT_AUDIT,
        UI_DESIGNER_TAG_SPLIT_PROTO,
        UI_DESIGNER_TAG_SPLIT_DIFF,
        UI_DESIGNER_TAG_SPLIT_DEBUG,
    ] {
        let node = tree
            .iter()
            .find(|(_, n)| n.tag == tag)
            .expect("splitter node")
            .1;
        assert_eq!(node.cursor, Some(WidgetCursor::ColResize));
    }

    // Dragging Audit splitter left by 40px widens audit pane and its dropdown automatically.
    let initial_audit_width = designer.pane_widths.audit;
    let audit_split_rect = tree
        .iter()
        .find(|(_, n)| n.tag == UI_DESIGNER_TAG_SPLIT_AUDIT)
        .expect("audit splitter")
        .1
        .computed_rect;
    let start = Point::new(
        audit_split_rect.x + audit_split_rect.width * 0.5,
        audit_split_rect.y + 40.0,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: start,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove {
        point: Point::new(start.x - 40.0, start.y),
    });
    render(
        &mut tree,
        &mut state,
        &mut designer,
        &mut bus,
        &mut notifier,
    );
    assert!(
        designer.pane_widths.audit > initial_audit_width + 30.0,
        "expected audit width to grow from {initial_audit_width}, got {}",
        designer.pane_widths.audit
    );
    let bp_rect_after = tree
        .iter()
        .find(|(_, n)| n.tag == UI_DESIGNER_TAG_BREAKPOINT_BTN)
        .expect("breakpoint dropdown after resize")
        .1
        .computed_rect;
    assert!(bp_rect_after.width > bp_rect.width + 20.0);
}

#[test]
fn test_bottom_drawers_expose_horizontal_splitters_and_clip_overflow() {
    use crate::ui::iris_bridge::ui_designer::panes::splitter::{
        MAX_DRAWER_HEIGHT, MIN_DRAWER_HEIGHT, apply_drawer_resize_delta,
    };
    use crate::ui::iris_bridge::ui_designer::tags::{
        UI_DESIGNER_TAG_SPLIT_ANIM, UI_DESIGNER_TAG_SPLIT_LOGIC,
    };

    assert_eq!(apply_drawer_resize_delta(200.0, -50.0), 250.0);
    assert_eq!(apply_drawer_resize_delta(200.0, 500.0), MIN_DRAWER_HEIGHT);
    assert_eq!(apply_drawer_resize_delta(200.0, -900.0), MAX_DRAWER_HEIGHT);
    assert_eq!(
        apply_drawer_resize_delta(f32::NAN, -20.0),
        MIN_DRAWER_HEIGHT
    );
    assert_eq!(apply_drawer_resize_delta(220.0, f32::NAN), 220.0);

    let world = ae_ecs::World::new();
    let mut state = UiDesignerState::default();
    state.anim_editor.show_panel = true;
    state.show_logic_pane = true;
    let mut designer = UiDesignerPanelState::default();
    let mut bus = ActionBus::new();
    let mut notifier = DeferredNotifier::new();
    let viewport = Rect::new(0.0, 0.0, 1440.0, 900.0);
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("DesignerTest").bounds(viewport).show(|p| {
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
        scope.finish_layout(viewport);
    }

    for tag in [UI_DESIGNER_TAG_SPLIT_ANIM, UI_DESIGNER_TAG_SPLIT_LOGIC] {
        let node = tree
            .iter()
            .find(|(_, n)| n.tag == tag)
            .expect("drawer splitter node")
            .1;
        assert_eq!(node.cursor, Some(WidgetCursor::RowResize));
    }
    for name in ["UiDesignerAnimPanel", "UiDesignerLogicPanel"] {
        let panel = tree
            .iter()
            .find(|(_, n)| n.name.as_deref() == Some(name))
            .expect("drawer panel")
            .1;
        assert!(
            panel.style.clip_children,
            "{name} must clip children to prevent bleeding into adjacent drawer"
        );
    }

    // Dragging Anim splitter upward by 40px increases drawer_heights.anim.
    let initial_h = designer.drawer_heights.anim;
    let split_rect = tree
        .iter()
        .find(|(_, n)| n.tag == UI_DESIGNER_TAG_SPLIT_ANIM)
        .expect("anim splitter rect")
        .1
        .computed_rect;
    let p0 = Point::new(split_rect.x + 80.0, split_rect.y + 3.0);
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: p0,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseMove {
        point: Point::new(p0.x, p0.y - 40.0),
    });
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("DesignerTest").bounds(viewport).show(|p| {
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
        scope.finish_layout(viewport);
    }
    assert!(
        (designer.drawer_heights.anim - (initial_h + 40.0)).abs() < 1.0,
        "expected anim height {}, got {}",
        initial_h + 40.0,
        designer.drawer_heights.anim
    );
}
