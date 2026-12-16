// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Rendering, LOD, and Hierarchy Inspector Cards Tests
//!
//! Integration tests verifying declarative UiScope rendering, hierarchy construction,
//! and target registrations for `Light`, `ModelId`, `LodGroup`, and `Parent`.

use ae_editor_ui::ui::iris_bridge::inspector::components::hierarchy::{
    draw_parent_card, draw_parent_card_if_present,
};
use ae_editor_ui::ui::iris_bridge::inspector::components::lod::draw_lod_group_card;
use ae_editor_ui::ui::iris_bridge::inspector::components::rendering::{
    draw_light_card, draw_model_mesh_card, draw_shape_card,
};
use ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag;
use irisui::prelude::*;

#[test]
fn test_light_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_light::Light {
        position: [0.0, 5.0, 0.0],
        color: [1.0, 0.8, 0.6],
        intensity: 1.5,
        range: 18.0,
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_light_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("Light");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_light_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("Light")),
            "Light Remove Component item must be tagged inside menu"
        );
    }

    let numeric_pills = tree
        .iter()
        .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
        .count();
    assert_eq!(
        numeric_pills, 6,
        "Light card must emit 6 numeric pills (Light Offset Y, Color R/G/B, Intensity, Range)"
    );
}

#[test]
fn test_model_mesh_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::ModelId::default(),));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_model_mesh_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("ModelId");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_model_mesh_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("ModelId")),
            "ModelId Remove Component item must be tagged inside menu"
        );
    }

    let has_info = tree.iter().any(|(_, n)| {
        n.name.as_deref() == Some("ModelAssetInfo")
            && n.text
                .as_deref()
                .is_some_and(|t| t.contains("Asset Handle"))
    });
    assert!(has_info);
}

#[test]
fn test_lod_group_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::LodGroup {
        threshold_1: 15.0,
        threshold_2: 35.0,
        lod_1: None,
        lod_2: None,
        ..Default::default()
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_lod_group_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("LodGroup");
    assert!(
        tree.iter().any(|(_, n)| n.tag == menu_tag),
        "LodGroup options menu must be tagged"
    );
    tree.set_popup_tag_active(menu_tag, true);
    let mut menu_scope = UiScope::new(&mut tree, root);
    draw_lod_group_card(&mut menu_scope, &world, entity, &mut bus);
    let has_delete = tree
        .iter()
        .any(|(_, n)| n.tag == UiScope::action_tag("LodGroup"));
    assert!(
        has_delete,
        "LodGroup Remove Component item must be tagged inside menu"
    );

    let has_slots = tree.iter().any(|(_, n)| {
        n.name.as_deref() == Some("LodSlotsInfo")
            && n.text
                .as_deref()
                .is_some_and(|t| t.contains("Slots: LOD0 (Active)"))
    });
    assert!(has_slots);

    let has_t1 = tree.iter().any(|(_, n)| {
        n.name.as_deref() == Some("LodThresh1Lbl")
            && n.text.as_deref().is_some_and(|t| t.contains("15.0 m"))
    });
    assert!(has_t1);
}

#[test]
fn test_parent_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let parent = world.spawn((ae_plugin_api::Name("RootSceneNode".to_string()),));
    let child = world.spawn((ae_plugin_api::Parent(parent),));

    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    draw_parent_card(&mut scope, &world, child);

    let has_unparent = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("UnparentBtn") && n.tag != 0);
    assert!(has_unparent, "Unparent button must be tagged");

    let has_parent_lbl = tree.iter().any(|(_, n)| {
        n.name.as_deref() == Some("ParentLbl")
            && n.text
                .as_deref()
                .is_some_and(|t| t.contains("RootSceneNode"))
    });
    assert!(has_parent_lbl);
}

#[test]
fn test_shape_card_in_rendering_integration() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::Shape::Sphere,));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_shape_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("Shape");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_shape_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("Shape")),
            "Shape Remove Component item must be tagged inside menu"
        );
    }

    let has_combo = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_combo, "Shape dropdown combo pill must be rendered");
}

#[test]
fn test_rendering_and_hierarchy_cards_missing_components_safely_ignored() {
    let mut world = ae_ecs::World::new();
    let entity = world.reserve_entity();
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_light_card(&mut scope, &world, entity, &mut bus);
    draw_model_mesh_card(&mut scope, &world, entity, &mut bus);
    draw_shape_card(&mut scope, &world, entity, &mut bus);
    draw_lod_group_card(&mut scope, &world, entity, &mut bus);
    draw_parent_card_if_present(&mut scope, &world, entity);

    assert_eq!(
        tree.len(),
        0,
        "No widget nodes must be emitted when components are missing"
    );
}
