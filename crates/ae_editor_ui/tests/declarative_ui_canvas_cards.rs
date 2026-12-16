// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative 2D Screen Transform and UI Canvas Inspector Cards Tests
//!
//! Integration tests verifying declarative UiScope rendering, hierarchy construction,
//! and semantic tag assignments for `UiElement`, `UiPanel`, `UiText`, `UiProgressBar`,
//! `UiButton`, `UiImage`, `UiSlider`, `UiCheckbox`, `UiTextInput`, and HUD tags.

use ae_editor_ui::ui::iris_bridge::inspector::components::ui_canvas::{
    draw_player_health_bar_tag_card, draw_reticle_tag_card, draw_score_display_tag_card,
    draw_ui_button_card, draw_ui_checkbox_card, draw_ui_element_card, draw_ui_image_card,
    draw_ui_layout_group_card, draw_ui_panel_card, draw_ui_progress_bar_card, draw_ui_slider_card,
    draw_ui_text_card, draw_ui_text_input_card,
};
use ae_editor_ui::ui::iris_bridge::inspector::ui_transform::build_ui_transform_card;
use irisui::prelude::*;

#[test]
fn test_ui_transform_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::UiElement {
        anchor: ae_plugin_api::UiAnchor::Center,
        offset: [15.0, 25.0],
        size: [120.0, 45.0],
        pivot: [0.5, 0.5],
        z_index: 3,
        alpha: 0.9,
        visible: true,
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        build_ui_transform_card(&mut scope, &world, entity, &mut bus);
    }

    // Options menu trigger and Remove Component item inside popup
    let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiElement");
    assert!(
        tree.iter().any(|(_, n)| n.tag == menu_tag),
        "UiElement options menu trigger must be tagged"
    );
    tree.set_popup_tag_active(menu_tag, true);
    tree.clear();
    let root_menu = WidgetId::default();
    build_ui_transform_card(
        &mut UiScope::new(&mut tree, root_menu),
        &world,
        entity,
        &mut bus,
    );
    let has_delete = tree
        .iter()
        .any(|(_, n)| n.tag == UiScope::action_tag("UiElement"));
    assert!(
        has_delete,
        "UiElement Remove Component menu item must be tagged"
    );

    // 2D Screen Transform inputs via DragVec2
    tree.assert_node_exists("NumBox_Offset_X");
    tree.assert_node_exists("NumBox_Offset_Y");
    tree.assert_node_exists("NumBox_Size_W");
    tree.assert_node_exists("NumBox_Size_H");
    tree.assert_node_exists("NumBox_Pivot_X");
    tree.assert_node_exists("NumBox_Pivot_Y");

    // ComboBox and Checkbox
    let has_dropdown = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_dropdown, "Anchor combobox must be present");

    let has_checkbox = tree.iter().any(|(_, n)| n.role == WidgetRole::Checkbox);
    assert!(has_checkbox, "UiVisible checkbox must be present");
}

#[test]
fn test_ui_panel_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::UiPanel {
        border_width: 2.0,
        corner_radius: 6.0,
        ..Default::default()
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_ui_panel_card(&mut scope, &world, entity, &mut bus);
    }

    let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiPanel");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_ui_panel_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiPanel")),
            "UiPanel Remove Component menu item must be tagged"
        );
    }

    // Direct in-place mutation verification
    {
        let p = world.get_mut::<ae_plugin_api::UiPanel>(entity).unwrap();
        p.border_width = 5.0;
        p.corner_radius = 8.0;
    }
    world
        .inspect::<ae_plugin_api::UiPanel, _>(entity, |panel| {
            assert_eq!(panel.border_width, 5.0);
            assert_eq!(panel.corner_radius, 8.0);
        })
        .unwrap();
}

#[test]
fn test_ui_text_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::UiText {
        text: "Hello Aeon".to_string(),
        font_size: 16.0,
        alignment: ae_ui::UiTextAlignment::Center,
        ..Default::default()
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_ui_text_card(&mut scope, &world, entity, &mut bus);
    }

    let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiText");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_ui_text_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiText")),
            "UiText Remove Component menu item must be tagged"
        );
    }

    let has_text_input = tree.iter().any(|(_, n)| n.role == WidgetRole::TextInput);
    assert!(has_text_input, "UiText text input must be present");

    let has_alignment = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_alignment, "UiText alignment combobox must be present");
}

#[test]
fn test_ui_progress_bar_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::UiProgressBar {
        value: 65.0,
        min: 0.0,
        max: 100.0,
        ..Default::default()
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_ui_progress_bar_card(&mut scope, &world, entity, &mut bus);
    }

    let menu_tag =
        ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiProgressBar");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_ui_progress_bar_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiProgressBar")),
            "UiProgressBar Remove Component menu item must be tagged"
        );
    }

    // In-place mutation verification
    {
        let pb = world
            .get_mut::<ae_plugin_api::UiProgressBar>(entity)
            .unwrap();
        pb.value = 75.0;
    }
    world
        .inspect::<ae_plugin_api::UiProgressBar, _>(entity, |bar| {
            assert_eq!(bar.value, 75.0);
        })
        .unwrap();
}

#[test]
fn test_ui_button_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::UiButton {
        is_enabled: true,
        ..Default::default()
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_ui_button_card(&mut scope, &world, entity, &mut bus);
    }

    let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiButton");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_ui_button_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiButton")),
            "UiButton Remove Component menu item must be tagged"
        );
    }

    let has_interactable = tree.iter().any(|(_, n)| n.role == WidgetRole::Checkbox);
    assert!(
        has_interactable,
        "UiButton enabled checkbox must be present"
    );
}

#[test]
fn test_ui_image_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::UiImage {
        slice_mode: ae_ui::UiSliceMode::Stretch,
        ..Default::default()
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_ui_image_card(&mut scope, &world, entity, &mut bus);
    }

    let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiImage");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_ui_image_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiImage")),
            "UiImage Remove Component menu item must be tagged"
        );
    }
}

#[test]
fn test_ui_controls_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_plugin_api::UiSlider {
            value: 0.5,
            min: 0.0,
            max: 1.0,
            ..Default::default()
        },
        ae_plugin_api::UiCheckbox {
            is_checked: true,
            label: "TestOption".to_string(),
            ..Default::default()
        },
        ae_plugin_api::UiTextInput {
            placeholder: "Input...".to_string(),
            ..Default::default()
        },
    ));

    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_ui_slider_card(&mut scope, &world, entity, &mut bus);
        draw_ui_checkbox_card(&mut scope, &world, entity, &mut bus);
        draw_ui_text_input_card(&mut scope, &world, entity, &mut bus);
    }

    for comp in ["UiSlider", "UiCheckbox", "UiTextInput"] {
        let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag(comp);
        assert!(
            tree.iter().any(|(_, n)| n.tag == menu_tag),
            "{comp} menu button must be tagged"
        );
    }
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(
            ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiSlider"),
            true,
        );
        menu_tree.set_popup_tag_active(
            ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiCheckbox"),
            true,
        );
        menu_tree.set_popup_tag_active(
            ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiTextInput"),
            true,
        );
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_ui_slider_card(&mut menu_scope, &world, entity, &mut bus);
        draw_ui_checkbox_card(&mut menu_scope, &world, entity, &mut bus);
        draw_ui_text_input_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiSlider"))
        );
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiCheckbox"))
        );
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiTextInput"))
        );
    }

    let has_placeholder_label = tree
        .iter()
        .any(|(_, n)| n.text.as_deref() == Some("Placeholder"));
    assert!(
        has_placeholder_label,
        "UiTextInput Placeholder property label must be present"
    );

    let has_text_input = tree.iter().any(|(_, n)| n.role == WidgetRole::TextInput);
    assert!(
        has_text_input,
        "UiTextInput interactive TextInput widget must be present"
    );
}

#[test]
fn test_ui_hud_tags_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_plugin_api::PlayerHealthBarTag,
        ae_plugin_api::ScoreDisplayTag,
        ae_plugin_api::ReticleTag,
    ));

    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_player_health_bar_tag_card(&mut scope, &world, entity, &mut bus);
        draw_score_display_tag_card(&mut scope, &world, entity, &mut bus);
        draw_reticle_tag_card(&mut scope, &world, entity, &mut bus);
    }

    for comp in ["PlayerHealthBarTag", "ScoreDisplayTag", "ReticleTag"] {
        let menu_tag = ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag(comp);
        assert!(
            tree.iter().any(|(_, n)| n.tag == menu_tag),
            "{comp} menu button must be tagged"
        );
    }
    {
        let mut menu_tree = UiTree::new();
        for comp in ["PlayerHealthBarTag", "ScoreDisplayTag", "ReticleTag"] {
            menu_tree.set_popup_tag_active(
                ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag(comp),
                true,
            );
        }
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_player_health_bar_tag_card(&mut menu_scope, &world, entity, &mut bus);
        draw_score_display_tag_card(&mut menu_scope, &world, entity, &mut bus);
        draw_reticle_tag_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("PlayerHealthBarTag"))
        );
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("ScoreDisplayTag"))
        );
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("ReticleTag"))
        );
    }
}

#[test]
fn test_ui_element_and_layout_group_cards_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_plugin_api::UiElement {
            anchor: ae_plugin_api::UiAnchor::Center,
            offset: [10.0, 20.0],
            size: [100.0, 50.0],
            pivot: [0.5, 0.5],
            z_index: 1,
            alpha: 1.0,
            visible: true,
        },
        ae_plugin_api::UiLayoutGroup {
            layout_type: ae_plugin_api::UiLayoutType::Vertical,
            spacing: 8.0,
            ..Default::default()
        },
    ));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        // Note: draw_ui_element_card is a documented no-op because UiElement is rendered
        // as the primary 2D Screen Transform card via build_ui_transform_card at the top
        draw_ui_element_card(&mut scope, &world, entity, &mut bus);
        draw_ui_layout_group_card(&mut scope, &world, entity, &mut bus);
    }

    let menu_tag =
        ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag("UiLayoutGroup");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_ui_layout_group_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("UiLayoutGroup")),
            "UiLayoutGroup Remove Component menu item must be tagged"
        );
    }

    assert!(
        tree.iter()
            .any(|(_, n)| n.name.as_deref() == Some("UiLayoutGroupCard")),
        "UiLayoutGroupCard container must be rendered"
    );

    // Direct in-place mutation verification
    {
        let g = world
            .get_mut::<ae_plugin_api::UiLayoutGroup>(entity)
            .unwrap();
        g.spacing = 16.0;
        g.layout_type = ae_plugin_api::UiLayoutType::Horizontal;
    }
    world
        .inspect::<ae_plugin_api::UiLayoutGroup, _>(entity, |layout| {
            assert_eq!(layout.spacing, 16.0);
            assert_eq!(layout.layout_type, ae_plugin_api::UiLayoutType::Horizontal);
        })
        .unwrap();
}

#[test]
fn test_ui_canvas_cards_missing_components_safely_ignored() {
    let mut world = ae_ecs::World::new();
    let empty_entity = world.spawn(());
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        build_ui_transform_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_element_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_panel_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_text_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_progress_bar_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_button_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_image_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_slider_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_checkbox_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_text_input_card(&mut scope, &world, empty_entity, &mut bus);
        draw_ui_layout_group_card(&mut scope, &world, empty_entity, &mut bus);
        draw_player_health_bar_tag_card(&mut scope, &world, empty_entity, &mut bus);
        draw_score_display_tag_card(&mut scope, &world, empty_entity, &mut bus);
        draw_reticle_tag_card(&mut scope, &world, empty_entity, &mut bus);
    }
    assert!(bus.is_empty());

    assert_eq!(
        tree.len(),
        0,
        "Missing UI Canvas components must be safely ignored without generating UI nodes"
    );
}
