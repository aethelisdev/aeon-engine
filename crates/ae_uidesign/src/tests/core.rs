// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit Tests for the Aeon UI Designer (AUD) Crate.

use crate::spawning::spawn_ui_element;
use crate::state::UiDesignerState;
use crate::types::{CanvasAspectRatio, UiElementType};
use ae_ecs::World;
use ae_plugin_api::*;

#[test]
fn test_canvas_aspect_ratio_resolutions() {
    assert_eq!(CanvasAspectRatio::Ratio16x9.resolution(), [1920.0, 1080.0]);
    assert_eq!(CanvasAspectRatio::Ratio16x10.resolution(), [1920.0, 1200.0]);
    assert_eq!(CanvasAspectRatio::Ratio4x3.resolution(), [1440.0, 1080.0]);
    assert_eq!(CanvasAspectRatio::Ratio21x9.resolution(), [2560.0, 1080.0]);
}

#[test]
fn test_ui_designer_state_default() {
    let state = UiDesignerState::default();
    assert_eq!(state.aspect_ratio, CanvasAspectRatio::Ratio16x9);
    assert_eq!(state.zoom, 1.0);
    assert!(state.show_anchor_guides);
    assert!(state.show_grid);
    assert_eq!(state.snap_grid, Some(8.0));
    assert!(state.drag_state.is_none());
}

#[test]
fn test_ui_element_type_labels_and_icons() {
    for &t in UiElementType::ALL {
        assert!(!t.label().is_empty());
        assert!(!t.icon().is_empty());
    }
    assert_eq!(UiElementType::ALL.len(), 27);
}

#[test]
fn test_spawn_ui_element_all_types() {
    let mut world = World::new();

    // 1. Panel
    let panel = spawn_ui_element(&mut world, UiElementType::Panel);
    assert!(world.has::<UiPanel>(panel));
    assert!(world.has::<UiElement>(panel));

    // 2. ProgressBar
    let ent = spawn_ui_element(&mut world, UiElementType::ProgressBar);
    assert!(world.has::<UiProgressBar>(ent));

    // 3. Text
    let ent = spawn_ui_element(&mut world, UiElementType::Text);
    assert!(world.has::<UiText>(ent));

    // 4. Button
    let ent = spawn_ui_element(&mut world, UiElementType::Button);
    assert!(world.has::<UiButton>(ent));

    // 7. Image
    let ent = spawn_ui_element(&mut world, UiElementType::Image);
    assert!(world.has::<UiImage>(ent));

    // 8. Slider
    let ent = spawn_ui_element(&mut world, UiElementType::Slider);
    assert!(world.has::<UiSlider>(ent));

    // 9. Checkbox
    let ent = spawn_ui_element(&mut world, UiElementType::Checkbox);
    assert!(world.has::<UiCheckbox>(ent));

    // 10. TextInput
    let ent = spawn_ui_element(&mut world, UiElementType::TextInput);
    assert!(world.has::<UiTextInput>(ent));

    // Composite widgets
    let ent = spawn_ui_element(&mut world, UiElementType::Dropdown);
    assert!(world.has::<UiDropdown>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::Tabs);
    assert!(world.has::<UiTabs>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::Tooltip);
    assert!(world.has::<UiTooltip>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::ContextMenu);
    assert!(world.has::<UiContextMenu>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::RadialMenu);
    assert!(world.has::<UiRadialMenu>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::ScrollBar);
    assert!(world.has::<UiScrollBar>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::ScrollView);
    assert!(world.has::<UiScrollView>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::Splitter);
    assert!(world.has::<UiSplitter>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::Toast);
    assert!(world.has::<UiToast>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::VirtualList);
    assert!(world.has::<UiVirtualList>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::TreeView);
    assert!(world.has::<UiTreeView>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::Table);
    assert!(world.has::<UiTable>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::ColorPicker);
    assert!(world.has::<UiColorPicker>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::SpinBox);
    assert!(world.has::<UiSpinBox>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::ToggleGroup);
    assert!(world.has::<UiToggleGroup>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::RadioOption);
    assert!(world.has::<UiRadioOption>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::VirtualJoystick);
    assert!(world.has::<UiVirtualJoystick>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::ActionBar);
    assert!(world.has::<UiActionBar>(ent));
    let ent = spawn_ui_element(&mut world, UiElementType::Keybind);
    assert!(world.has::<UiKeybindWidget>(ent));

    // All spawned elements share exactly one authoritative UiCanvas root (Play-mode visible).
    let canvases: Vec<_> = world
        .query::<(ae_ecs::Entity, &ae_plugin_api::UiCanvas)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    assert_eq!(canvases.len(), 1);
    let canvas = canvases[0];
    assert_eq!(
        world.get_copied::<Parent>(panel).expect("canvas parent").0,
        canvas
    );
    assert!(!world.has::<UiElement>(canvas));

    // Negative & idempotent boundary checks for attach_to_ui_canvas.
    assert_eq!(crate::attach_to_ui_canvas(&mut world, canvas), Some(canvas));
    let non_ui_parent = world.spawn((Name("Mesh".to_string()),));
    let non_ui_child = world.spawn((Name("Sub".to_string()), Parent(non_ui_parent)));
    assert_eq!(crate::attach_to_ui_canvas(&mut world, non_ui_child), None);
    let missing = ae_ecs::Entity::from_bits(0xDEAD_BEEF_CAFE_0001).expect("entity bits");
    assert_eq!(crate::attach_to_ui_canvas(&mut world, missing), None);
    assert!(crate::is_ui_scene_component("UiImage"));
    assert!(crate::is_ui_scene_component("UiPanel"));
    assert!(!crate::is_ui_scene_component("RigidBody"));
}

#[test]
fn test_outliner_hierarchy_search_locks_and_multi_drag() {
    use crate::outliner::{collect_ui_outliner_rows, detect_ui_element_kind};

    let mut world = World::new();
    let root = world.spawn((
        Name("RootHud".to_string()),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [400.0, 300.0]).with_z_index(1),
        UiPanel::default(),
    ));
    let child_btn = world.spawn((
        Name("OkLabel".to_string()),
        Parent(root),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [100.0, 32.0]).with_z_index(5),
        UiButton::default(),
    ));
    let sibling_txt = world.spawn((
        Name("ScoreText".to_string()),
        Parent(root),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 50.0], [100.0, 24.0]).with_z_index(2),
        UiText::new("0", 16.0),
    ));

    // Kind detection relies strictly on components, never names.
    assert_eq!(detect_ui_element_kind(&world, child_btn), "Button");
    assert_eq!(detect_ui_element_kind(&world, sibling_txt), "Text");

    let mut state = UiDesignerState::default();
    let rows = collect_ui_outliner_rows(&world, &state);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].entity, root);
    assert_eq!(rows[0].depth, 0);
    assert!(rows[0].has_children);
    // Siblings sort deterministically by z_index (2 before 5).
    assert_eq!(rows[1].entity, sibling_txt);
    assert_eq!(rows[2].entity, child_btn);

    // Search filter keeps matching child and its ancestor while dropping non-matching sibling.
    state.outliner_search = "button".to_string();
    let filtered = collect_ui_outliner_rows(&world, &state);
    assert_eq!(filtered.len(), 2);
    assert_eq!(filtered[0].entity, root);
    assert_eq!(filtered[1].entity, child_btn);
    state.outliner_search.clear();

    // Negative case: cyclic Parent links terminate cleanly without vanishing or stack overflow.
    let cyc_a = world.spawn((UiElement::default(), UiPanel::default()));
    let cyc_b = world.spawn((Parent(cyc_a), UiElement::default(), UiPanel::default()));
    let _ = world.insert_one(cyc_a, Parent(cyc_b));
    let with_cycle = collect_ui_outliner_rows(&world, &state);
    assert_eq!(with_cycle.len(), 5);

    // Lock prevents primary drag and excludes locked peers from multi-element drag snapshots.
    assert!(state.toggle_lock(child_btn));
    assert!(state.is_locked(child_btn));
    assert!(!state.begin_drag(&world, child_btn, &[root, child_btn], [0.0, 0.0]));
    assert!(state.begin_drag(&world, root, &[root, child_btn, sibling_txt], [0.0, 0.0]));
    let drag = state.take_drag_state().expect("drag state captured");
    assert_eq!(drag.initial_elements.len(), 2);
    assert!(drag.initial_elements.iter().all(|(e, _)| *e != child_btn));
}

#[test]
fn test_outliner_includes_canvas_roots_inherited_visibility_and_worldspace_isolation() {
    use crate::outliner::{
        collect_designer_canvas_elements, collect_ui_outliner_rows, default_designer_canvas,
        should_draw_in_designer_canvas,
    };
    use ae_plugin_api::{UiCanvas, UiCanvasRenderMode, UiWorldSpaceBillboardMode};

    let mut world = World::new();
    let hud_canvas = world.spawn((
        Name("UI_Canvas_Shared".to_string()),
        UiCanvas {
            sorting_order: 10,
            ..Default::default()
        },
    ));
    let hidden_panel = world.spawn((
        Name("Pause_Modal".to_string()),
        Parent(hud_canvas),
        UiElement {
            visible: false,
            z_index: 20,
            ..Default::default()
        },
        UiPanel::default(),
    ));
    let hidden_child_btn = world.spawn((
        Name("Btn_Resume".to_string()),
        Parent(hidden_panel),
        UiElement {
            visible: true,
            z_index: 25,
            ..Default::default()
        },
        UiButton::default(),
    ));
    let visible_btn_hi = world.spawn((
        Name("Btn_Top".to_string()),
        Parent(hud_canvas),
        UiElement {
            visible: true,
            z_index: 15,
            ..Default::default()
        },
        UiButton::default(),
    ));
    let visible_btn_lo = world.spawn((
        Name("Btn_Back".to_string()),
        Parent(hud_canvas),
        UiElement {
            visible: true,
            z_index: 5,
            ..Default::default()
        },
        UiButton::default(),
    ));
    let ws_canvas = world.spawn((
        Name("UI_Terminal_WorldSpace".to_string()),
        UiCanvas {
            sorting_order: 1,
            render_mode: UiCanvasRenderMode::WorldSpace {
                pixels_per_unit: 100.0,
                billboard_mode: UiWorldSpaceBillboardMode::None,
                depth_test: true,
            },
            ..Default::default()
        },
    ));
    let ws_btn = world.spawn((
        Name("Btn_UpgDmg".to_string()),
        Parent(ws_canvas),
        UiElement {
            visible: true,
            z_index: 10,
            ..Default::default()
        },
        UiButton::default(),
    ));

    let state = UiDesignerState::default();
    let rows = collect_ui_outliner_rows(&world, &state);
    assert_eq!(rows.len(), 7);
    let ws_row = rows
        .iter()
        .find(|r| r.entity == ws_canvas)
        .expect("ws canvas");
    assert!(ws_row.is_canvas && ws_row.is_world_space_canvas);
    assert_eq!(ws_row.kind_label, "WorldSpace");

    let child_row = rows
        .iter()
        .find(|r| r.entity == hidden_child_btn)
        .expect("child row");
    assert!(child_row.visible);
    assert!(!child_row.effectively_visible);

    // Default designer canvas picks ScreenSpace hud_canvas even though WorldSpace has lower order.
    let active = default_designer_canvas(&world, &[ws_btn]);
    assert_eq!(active, Some(hud_canvas));
    assert!(!should_draw_in_designer_canvas(
        &world,
        hidden_child_btn,
        active
    ));
    assert!(!should_draw_in_designer_canvas(&world, ws_btn, active));
    assert!(should_draw_in_designer_canvas(
        &world,
        visible_btn_lo,
        active
    ));

    let drawn = collect_designer_canvas_elements(&world, active);
    let drawn_ids: Vec<_> = drawn.iter().map(|(e, _)| *e).collect();
    assert_eq!(drawn_ids, vec![visible_btn_lo, visible_btn_hi]);
}
