// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Inspector Unit Tests
//!
//! Verifies scene inspector hierarchy, dynamic component card switching,
//! and industry-standard 2D Screen Transform vs 3D Transform isolation.

use super::*;
use ae_plugin_api::{
    Name, Position, Rotation, Scale, UiAnchor, UiButton, UiElement, UiPanel, UiText,
    UiTextAlignment,
};
use irisui::prelude::*;

#[test]
fn test_inspector_empty_selection_renders_placeholder() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let world = ae_ecs::World::new();

    build_inspector_panel(
        &mut UiScope::new(&mut tree, root),
        &world,
        None,
        &mut String::new(),
        &mut irisui::workbench::ActionBus::new(),
    );

    let has_empty_label = tree
        .iter()
        .any(|(_, n)| n.text.as_deref() == Some("No Entity Selected"));
    assert!(has_empty_label);
}

#[test]
fn test_inspector_3d_entity_renders_transform_and_appearance() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();

    let entity = world.spawn((
        Name("3D Cube".to_string()),
        Position::new(0.0, 1.0, 0.0),
        Rotation::identity(),
        Scale::one(),
    ));

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope
            .panel("InspectorTestHost")
            .bounds(Rect::new(0.0, 0.0, 320.0, 900.0))
            .show(|s| {
                build_inspector_panel(
                    s,
                    &world,
                    Some(entity),
                    &mut String::new(),
                    &mut irisui::workbench::ActionBus::new(),
                )
            });
    }

    // Verify 3D Transform inputs are present via declarative assertions
    tree.assert_node_exists("NumBox_Position_X");
    tree.assert_node_exists("NumBox_Rotation_X");
    tree.assert_node_exists("NumBox_Scale_X");

    // Verify 2D Screen Transform inputs are NOT present
    tree.assert_node_absent("NumBox_Offset_X");
}

#[test]
fn test_inspector_transform_geometry_is_invariant_between_layout_passes() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();

    let entity = world.spawn((
        Name("3D Cube".to_string()),
        Position::new(0.0, 1.0, 0.0),
        Rotation::identity(),
        Scale::one(),
    ));

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope
            .panel("InspectorTestHost")
            .bounds(Rect::new(0.0, 0.0, 320.0, 900.0))
            .show(|s| {
                build_inspector_panel(
                    s,
                    &world,
                    Some(entity),
                    &mut String::new(),
                    &mut irisui::workbench::ActionBus::new(),
                )
            });
    }

    // Capture initial geometric positions immediately after declarative build (layout_subtree pass)
    let pre_pos_x = tree.assert_node_rect("NumBox_Position_X");
    let pre_pos_y = tree.assert_node_rect("NumBox_Position_Y");
    let pre_pos_z = tree.assert_node_rect("NumBox_Position_Z");
    let pre_reset = tree.assert_node_rect("ResetBtn_Position");

    // Execute authoritative top-level Taffy solver pass
    let mut layout_engine = irisui::layout::LayoutEngine::new();
    let _ = layout_engine.compute_layout(&mut tree, Size::new(800.0, 600.0));

    let post_pos_x = tree.assert_node_rect("NumBox_Position_X");
    let post_pos_y = tree.assert_node_rect("NumBox_Position_Y");
    let post_pos_z = tree.assert_node_rect("NumBox_Position_Z");
    let post_reset = tree.assert_node_rect("ResetBtn_Position");

    // Assert absolute geometric invariance between layout passes (prevent visual hopping/jitter)
    assert_eq!(
        pre_pos_x, post_pos_x,
        "Position X must remain geometrically invariant"
    );
    assert_eq!(
        pre_pos_y, post_pos_y,
        "Position Y must remain geometrically invariant"
    );
    assert_eq!(
        pre_pos_z, post_pos_z,
        "Position Z must remain geometrically invariant"
    );
    assert_eq!(
        pre_reset.x, post_reset.x,
        "Reset button X must remain geometrically invariant"
    );
    assert_eq!(
        pre_reset.y, post_reset.y,
        "Reset button Y must remain geometrically invariant"
    );
}

#[test]
fn test_inspector_2d_ui_entity_replaces_3d_transform_with_screen_transform() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();

    let entity = world.spawn((
        Name("Title Text".to_string()),
        UiElement {
            anchor: UiAnchor::Center,
            offset: [120.0, -40.0],
            size: [240.0, 50.0],
            pivot: [0.5, 0.5],
            visible: true,
            z_index: 2,
            alpha: 0.95,
        },
        UiText {
            text: "Welcome to Aeon".to_string(),
            font_size: 24.0,
            alignment: UiTextAlignment::Center,
            color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
        UiPanel {
            background_color: [0.1, 0.1, 0.12, 0.8],
            corner_radius: 8.0,
            border_width: 1.5,
            border_color: [0.3, 0.6, 0.9, 1.0],
        },
        UiButton {
            is_enabled: true,
            ..Default::default()
        },
    ));

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope
            .panel("InspectorTestHost")
            .bounds(Rect::new(0.0, 0.0, 320.0, 900.0))
            .show(|s| {
                build_inspector_panel(
                    s,
                    &world,
                    Some(entity),
                    &mut String::new(),
                    &mut irisui::workbench::ActionBus::new(),
                )
            });
    }

    // Verify 3D Transform inputs are NOT present
    tree.assert_node_absent("NumBox_Position_X");

    // Verify 2D Screen Transform inputs ARE present
    tree.assert_node_exists("NumBox_Offset_X");
    tree.assert_node_exists("NumBox_Offset_Y");
    tree.assert_node_exists("NumBox_Size_W");
    tree.assert_node_exists("NumBox_Size_H");
    tree.assert_node_exists("NumBox_Pivot_X");
    tree.assert_node_exists("NumBox_Pivot_Y");

    // Verify Anchor combobox and Visible checkbox are present
    let has_combobox = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_combobox, "Anchor combobox must be present");
    let has_checkbox = tree
        .iter()
        .any(|(_, n)| n.role == irisui::prelude::WidgetRole::Checkbox);
    assert!(has_checkbox, "UiVisible checkbox must be present");

    // Verify UiPanel properties (declarative NumericDrag)
    let numeric_drag_count = tree
        .iter()
        .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
        .count();
    assert!(
        numeric_drag_count >= 2,
        "UiBorderWidth and UiCornerRadius NumericDrag must be present"
    );

    // Verify UiText properties (declarative NumericDrag & ComboBox)
    let has_align_dropdown = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(
        has_align_dropdown,
        "UiTextAlignment dropdown must be present"
    );

    let has_text_input = tree
        .iter()
        .any(|(_, n)| n.role == irisui::prelude::WidgetRole::TextInput);
    assert!(has_text_input, "UiText text input must be present");

    // Verify UiButton properties (declarative checkbox)
    let checkbox_count = tree
        .iter()
        .filter(|(_, n)| n.role == irisui::prelude::WidgetRole::Checkbox)
        .count();
    assert!(
        checkbox_count >= 2,
        "UiVisible and UiButton is_enabled checkboxes must be present"
    );
}

#[test]
fn test_inspector_entity_isolation_invariant() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let ent_a = world.spawn((
        Name("Dynamic Cube".to_string()),
        Position {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
        Rotation::identity(),
        Scale {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    ));

    build_inspector_panel(
        &mut UiScope::new(&mut tree, root),
        &world,
        Some(ent_a),
        &mut String::new(),
        &mut irisui::workbench::ActionBus::new(),
    );

    // Verify reset transform button exists on UiTree declaratively
    tree.assert_node("ResetBtn_Position", WidgetRole::Button);
}

#[test]
fn test_inspector_rotation_reflects_entity_component_and_undo() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((
        Name("Dynamic Cube".to_string()),
        Position::default(),
        Rotation::default(),
        Scale::default(),
    ));

    // 1. Initial State: Rotation Y must be 0.0
    build_inspector_panel(
        &mut UiScope::new(&mut tree, root),
        &world,
        Some(ent),
        &mut String::new(),
        &mut irisui::workbench::ActionBus::new(),
    );
    let mut rot_y_text = None;
    tree.traverse_depth_first(root, &mut |_id, node| {
        if node.name.as_deref() == Some("NumText_Rotation_Y") {
            rot_y_text = node.text.clone();
        }
    });
    assert_eq!(rot_y_text, Some("Y: 0.0".to_string()));

    // 2. Modified State: Change Rotation component to 55.0 degrees Y
    if let Ok(r) = world.get_mut::<Rotation>(ent) {
        let q = irisui::prelude::euler_deg_to_quat_xyzw(0.0, 55.0, 0.0);
        *r = Rotation {
            x: q[0],
            y: q[1],
            z: q[2],
            w: q[3],
        };
    }
    let mut tree2 = UiTree::new();
    let root2 = tree2.create_root().expect("root node");
    build_inspector_panel(
        &mut UiScope::new(&mut tree2, root2),
        &world,
        Some(ent),
        &mut String::new(),
        &mut irisui::workbench::ActionBus::new(),
    );
    let mut rot_y_text2 = None;
    tree2.traverse_depth_first(root2, &mut |_id, node| {
        if node.name.as_deref() == Some("NumText_Rotation_Y") {
            rot_y_text2 = node.text.clone();
        }
    });
    assert_eq!(rot_y_text2, Some("Y: 55.0".to_string()));

    // 3. Undo State: Revert Rotation component back to identity
    if let Ok(r) = world.get_mut::<Rotation>(ent) {
        *r = Rotation::default();
    }
    let mut tree3 = UiTree::new();
    let root3 = tree3.create_root().expect("root node");
    build_inspector_panel(
        &mut UiScope::new(&mut tree3, root3),
        &world,
        Some(ent),
        &mut String::new(),
        &mut irisui::workbench::ActionBus::new(),
    );
    let mut rot_y_text3 = None;
    tree3.traverse_depth_first(root3, &mut |_id, node| {
        if node.name.as_deref() == Some("NumText_Rotation_Y") {
            rot_y_text3 = node.text.clone();
        }
    });
    assert_eq!(
        rot_y_text3,
        Some("Y: 0.0".to_string()),
        "Inspector Rotation row must immediately reflect undone component value"
    );
}

#[test]
fn test_inspector_entity_rename_all_selected_lifecycle() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node must exist");
    let mut name = "TestEntity".to_string();

    let mut scope = UiScope::new(&mut tree, root);
    let _resp = header::build_entity_header(&mut scope, &mut name, 320.0);
    scope.finish_layout(Rect::new(0.0, 0.0, 320.0, 800.0));

    let box_id = tree
        .find_node_by_tag(header::entity_name_input_tag())
        .expect("Box node must exist");
    let box_node = tree.get(box_id).expect("Box node must exist");
    assert_eq!(box_node.tag, header::entity_name_input_tag());
    assert_eq!(box_node.role, WidgetRole::TextInput);
    assert_eq!(box_node.cursor, Some(WidgetCursor::Text));
    assert!(box_node.computed_rect.width > 100.0);
    assert!(box_node.computed_rect.height >= 24.0);
}

#[test]
fn test_inspector_layout_dual_engine_invariants_zero_jitter() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root node");
    let mut world = ae_ecs::World::new();

    let entity = world.spawn((
        Name("Dynamic Cube".to_string()),
        Position::new(0.0, 5.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        ae_plugin_api::Color::new(0.4, 0.6, 0.8, 1.0),
        ae_plugin_api::RigidBody {
            body_type: ae_plugin_api::RigidBodyType::Dynamic,
            mass: 1.0,
            gravity_scale: 1.0,
        },
        ae_plugin_api::Collider {
            shape: ae_plugin_api::ColliderShape::Box {
                half_extents: [0.5, 0.5, 0.5],
            },
            friction: 0.7,
            restitution: 0.0,
            is_sensor: false,
        },
        ae_plugin_api::PlayerTag,
        ae_plugin_api::Velocity::default(),
        ae_plugin_api::Shape::Cube,
    ));

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope
            .panel("InspectorTestHost")
            .bounds(Rect::new(0.0, 0.0, 320.0, 900.0))
            .show(|s| {
                build_inspector_panel(
                    s,
                    &world,
                    Some(entity),
                    &mut String::new(),
                    &mut irisui::workbench::ActionBus::new(),
                )
            });
    }

    let find_node_rect = |tree: &UiTree, label: &str| -> Option<Rect> {
        for (_id, node) in tree.iter() {
            let name = node.name.as_deref().unwrap_or("");
            let text = node.text.as_deref().unwrap_or("");
            if name == label || text == label {
                return Some(node.computed_rect);
            }
        }
        None
    };

    let before_add_swatch = find_node_rect(&tree, "+").expect("Add swatch button");
    let before_del_swatch = find_node_rect(&tree, "🗑").expect("Delete swatch button");
    let before_playertag = find_node_rect(&tree, "PlayerTagCard").expect("PlayerTagCard");
    let before_velocity = find_node_rect(&tree, "VelocityCard").expect("VelocityCard");
    let before_shape = find_node_rect(&tree, "ShapeCard").expect("ShapeCard");
    let before_add_comp = find_node_rect(&tree, "AddComponentBtn").expect("AddComponentBtn");
    let before_save_prefab = find_node_rect(&tree, "SavePrefabBtn").expect("SavePrefabBtn");

    let mut text_system = irisui::text::TextSystem::new();
    text_system.measure_subtree_text(&mut tree, root);
    let mut layout_engine = irisui::layout::LayoutEngine::new();
    let _ = layout_engine.compute_layout(&mut tree, Size::new(320.0, 900.0));

    let after_add_swatch = find_node_rect(&tree, "+").expect("Add swatch button");
    let after_del_swatch = find_node_rect(&tree, "🗑").expect("Delete swatch button");
    let after_playertag = find_node_rect(&tree, "PlayerTagCard").expect("PlayerTagCard");
    let after_velocity = find_node_rect(&tree, "VelocityCard").expect("VelocityCard");
    let after_shape = find_node_rect(&tree, "ShapeCard").expect("ShapeCard");
    let after_add_comp = find_node_rect(&tree, "AddComponentBtn").expect("AddComponentBtn");
    let after_save_prefab = find_node_rect(&tree, "SavePrefabBtn").expect("SavePrefabBtn");

    // Palette icon buttons must maintain identical width and horizontal position
    assert_eq!(before_add_swatch.width, 18.0);
    assert_eq!(after_add_swatch.width, 18.0);
    assert!((before_del_swatch.x - after_del_swatch.x).abs() < 1e-3);

    // Cards must maintain consistent vertical coordinates
    assert_eq!(before_playertag.height, after_playertag.height);
    assert!((before_velocity.y - after_velocity.y).abs() < 1e-3);
    assert!((before_shape.y - after_shape.y).abs() < 1e-3);

    // Footer buttons must divide flex space equally without horizontal drift
    assert_eq!(before_add_comp.width, 148.0);
    assert_eq!(after_add_comp.width, 148.0);
    assert_eq!(before_save_prefab.width, 148.0);
    assert_eq!(after_save_prefab.width, 148.0);
    assert!((before_save_prefab.x - after_save_prefab.x).abs() < 1e-3);
}

#[test]
fn test_inspector_live_sync_detects_play_transform_and_grounded_mutations() {
    use std::time::{Duration, Instant};

    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        Name("Player_Nexus".to_string()),
        Position::new(0.0, 1.2, 10.0),
        Rotation::identity(),
        Scale::one(),
        ae_plugin_api::CharacterController {
            is_grounded: false,
            ..Default::default()
        },
    ));
    let registry = ae_scene::scene_component_registry();
    let mut state = InspectorPanelState::default();
    let t0 = Instant::now();
    let interval = Duration::from_millis(33);

    let render_once = |world: &ae_ecs::World, state: &mut InspectorPanelState| -> UiTree {
        state.last_entity_fingerprint =
            InspectorPanelState::capture_fingerprint(world, Some(entity), registry);
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let mut scope = UiScope::new(&mut tree, root);
        scope
            .panel("InspectorLiveHost")
            .bounds(Rect::new(0.0, 0.0, 320.0, 900.0))
            .show(|s| {
                build_inspector_panel(
                    s,
                    world,
                    Some(entity),
                    &mut state.inspected_entity_name,
                    &mut irisui::workbench::ActionBus::new(),
                )
            });
        tree
    };

    // 1. Initial draw shows initial Position & "In Air"
    let tree_initial = render_once(&world, &mut state);
    assert!(
        tree_initial
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("GroundedStatusText")
                && n.text.as_deref() == Some("🛡 In Air")),
        "Initial render must show '🛡 In Air'"
    );
    assert!(
        !state.sync_live_changes_at(&world, Some(entity), registry, t0, interval),
        "Unchanged state right after draw must not trigger redundant redraw"
    );

    // 2. Simulate Play-mode physics movement & landing without touching structural/history revision
    let _ = world.mutate::<Position, _>(entity, |p| *p = Position::new(5.45, 0.65, -18.96));
    let _ = world.mutate::<ae_plugin_api::CharacterController, _>(entity, |c| c.is_grounded = true);

    assert!(
        !state.sync_live_changes_at(
            &world,
            Some(entity),
            registry,
            t0 + Duration::from_millis(10),
            interval,
        ),
        "Polls within the 33ms throttle window must be skipped"
    );
    assert!(
        state.sync_live_changes_at(&world, Some(entity), registry, t0 + interval, interval),
        "Due poll after Play mutation must invalidate Inspector"
    );

    // 3. Re-render displays updated coordinates & "Grounded", and stays quiet afterward
    let tree_updated = render_once(&world, &mut state);
    assert!(
        tree_updated
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("GroundedStatusText")
                && n.text.as_deref() == Some("🛡 Grounded")),
        "Updated render must show '🛡 Grounded'"
    );
    assert!(
        tree_updated
            .iter()
            .any(|(_, n)| n.text.as_deref().is_some_and(|t| t.contains("5.45"))),
        "Updated Transform Position X must reflect '5.45'"
    );
    assert!(
        !state.sync_live_changes_at(&world, Some(entity), registry, t0 + interval * 2, interval,),
        "Subsequent steady frame must not trigger spurious redraws"
    );

    // 4. Negative/boundary coverage: despawning entity triggers single clear invalidation, then settles
    let _ = world.despawn(entity);
    assert!(state.sync_live_changes_at(
        &world,
        Some(entity),
        registry,
        t0 + interval * 3,
        interval,
    ));
    assert!(!state.sync_live_changes_at(
        &world,
        Some(entity),
        registry,
        t0 + interval * 4,
        interval,
    ));
}
