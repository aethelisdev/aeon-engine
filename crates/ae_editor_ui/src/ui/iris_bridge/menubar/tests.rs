// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::bar::{
    ABOUT_MODAL_TAG, TopMenuBarState, VIEW_PANEL_IDS, build_top_menu_bar,
    render_about_modal_if_active,
};
use crate::ui::EditorScriptingStatus;
use crate::ui::iris_bridge::export_modal::EXPORT_MODAL_TAG;
use crate::ui::iris_bridge::icons::{ICON_CLOSE, ICON_REFRESH, ICON_STEP_FORWARD};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::Shape;
use irisui::prelude::*;

fn default_state() -> TopMenuBarState<'static> {
    let dock_state = crate::ui::panel_layout::create_default_dock_state();
    TopMenuBarState {
        view_panel_mask: dock_state.tab_visibility_mask(&VIEW_PANEL_IDS),
        can_undo: true,
        can_redo: false,
        is_editing: true,
        ..TopMenuBarState::default()
    }
}

fn click_menu_item(
    menu_title: &str,
    item_label: &str,
    state: TopMenuBarState<'_>,
) -> (Option<UiTag>, Vec<EngineUiAction>, UiTree) {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut action_bus = irisui::workbench::ActionBus::new();
    let menu_tag = UiTag::from_str(menu_title);
    let item_tag = menu_tag.child(item_label);
    tree.active_menu_bar_tag = Some(menu_tag.raw());
    tree.event_state.frame_clicked_tag = Some(item_tag.raw());

    let clicked = {
        let mut scope = UiScope::new(&mut tree, root);
        build_top_menu_bar(&mut scope, 1920.0, state, &mut action_bus)
    };
    (clicked, action_bus.drain().collect(), tree)
}

#[test]
fn test_top_menu_bar_declarative_build_and_roles() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut action_bus = irisui::workbench::ActionBus::new();
    let mut scope = UiScope::new(&mut tree, root);

    let clicked = build_top_menu_bar(&mut scope, 1920.0, default_state(), &mut action_bus);

    assert!(clicked.is_none(), "No action triggered on initial build");
    assert!(action_bus.is_empty(), "Action bus must be empty initially");
    assert_eq!(tree.active_menu_bar_tag, None, "Menus start closed");
}

#[test]
fn test_menu_bar_click_activates_dropdown() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut action_bus = irisui::workbench::ActionBus::new();

    let file_tag = UiTag::from_str("File").raw();
    tree.event_state.frame_clicked_tag = Some(file_tag);
    let mut scope = UiScope::new(&mut tree, root);

    let _ = build_top_menu_bar(&mut scope, 1920.0, default_state(), &mut action_bus);

    assert_eq!(
        tree.active_menu_bar_tag,
        Some(file_tag),
        "Clicking File header must activate dropdown"
    );
}

#[test]
fn test_top_menu_bar_button_widths_and_gaps() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut action_bus = irisui::workbench::ActionBus::new();

    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = build_top_menu_bar(&mut scope, 1920.0, default_state(), &mut action_bus);
    }

    let mut text_system = irisui::text::TextSystem::new();
    text_system.measure_subtree_text(&mut tree, root);
    let mut layout_engine = LayoutEngine::new();
    let _ = layout_engine.compute_layout(&mut tree, Size::new(1920.0, 1080.0));

    let mut menu_items: Vec<(String, Rect)> = Vec::new();
    let mut logo_rect = None;

    for (_id, node) in tree.iter() {
        if node.name.as_deref() == Some("MenuBarBrandingLogo") {
            logo_rect = Some(node.computed_rect);
        } else if node.role == WidgetRole::MenuBarItem
            && let Some(ref text) = node.text
        {
            menu_items.push((text.clone(), node.computed_rect));
        }
    }

    assert!(logo_rect.is_some(), "Logo must be present");
    let logo = logo_rect.expect("Logo rect checked");
    assert_eq!(
        menu_items.len(),
        6,
        "6 menu items: File, Edit, View, Entity, Window, Help"
    );

    let logo_to_file = menu_items[0].1.x - logo.right();
    assert!(
        (logo_to_file - 10.0).abs() < 0.1,
        "Logo to File gap must be 10.0, found {:.2}",
        logo_to_file
    );

    for i in 0..menu_items.len() - 1 {
        let gap = menu_items[i + 1].1.x - menu_items[i].1.right();
        assert!(
            (gap - 4.0).abs() < 0.1,
            "Button gap between {} and {} must be 4.0, found {:.2}",
            menu_items[i].0,
            menu_items[i + 1].0,
            gap
        );
    }

    for (name, rect) in &menu_items {
        let text_advance = irisui::text::measure_text_advance(name, 12.0);
        let expected_min_w = text_advance + 12.0;
        assert!(
            (rect.width - expected_min_w).abs() < 1.0,
            "Button {} width must be close to {:.1}, found {:.1}",
            name,
            expected_min_w,
            rect.width
        );
    }
}

#[test]
fn test_file_open_recent_scene_submenu_opens_and_emits_load_action() {
    let valid_path = std::path::PathBuf::from("/proj/Worlds/Episode1/world.aeworld");
    let recent = vec![
        ae_editor::recent_scenes::RecentSceneEntry {
            name: "Episode1".to_owned(),
            folder_label: "Worlds".to_owned(),
            path: valid_path.clone(),
            exists: true,
            menu_label: "Episode1 (from Worlds)".to_owned(),
        },
        ae_editor::recent_scenes::RecentSceneEntry {
            name: "OldScene".to_owned(),
            folder_label: "Worlds".to_owned(),
            path: std::path::PathBuf::from("/proj/Worlds/OldScene.aeworld"),
            exists: false,
            menu_label: "Missing or broken path (/proj/Worlds/OldScene.aeworld)".to_owned(),
        },
    ];
    let state = TopMenuBarState {
        recent_scenes: &recent,
        ..default_state()
    };

    let mut tree = UiTree::new();
    let mut bus = irisui::workbench::ActionBus::new();
    let file_tag = UiTag::from_str("File");
    let sub_tag = file_tag.child("Open Recent Scene");
    let ep1_tag = sub_tag.child("Episode1 (from Worlds)");
    tree.active_menu_bar_tag = Some(file_tag.raw());
    tree.event_state.frame_clicked_tag = Some(sub_tag.raw());
    let root = tree.create_root().expect("root");
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = build_top_menu_bar(&mut scope, 1920.0, state, &mut bus);
    }

    let mut found_missing = false;
    let mut found_ep1 = false;
    for (_id, node) in tree.iter() {
        if let Some(txt) = node.text.as_deref() {
            if txt == "Episode1 (from Worlds)" {
                found_ep1 = true;
            } else if txt.starts_with("Missing or broken path (") {
                found_missing = true;
            }
        }
    }
    assert!(found_ep1, "Valid recent scene item must appear in submenu");
    assert!(
        found_missing,
        "Missing recent scene item must appear disabled with warning label"
    );
    let parent_rect = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("DropdownMenu"))
        .map(|(_, n)| n.computed_rect)
        .expect("DropdownMenu rect");
    let sub_rect = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("MenuBarSubmenuPopup"))
        .map(|(_, n)| n.computed_rect)
        .expect("MenuBarSubmenuPopup rect");
    assert!(
        sub_rect.x >= parent_rect.right(),
        "Submenu (x={}) must open to the right of File dropdown (right={})",
        sub_rect.x,
        parent_rect.right()
    );
    assert!(
        sub_rect.width >= 250.0,
        "Submenu width ({}) must match parent dropdown width",
        sub_rect.width
    );
    assert!(
        sub_rect.y >= 60.0,
        "Submenu y ({}) must align with Open Recent Scene row, not y=6",
        sub_rect.y
    );

    // Click the valid recent scene item and verify LoadSceneFromPath is emitted and menu closes.
    let mut tree2 = UiTree::new();
    tree2.active_menu_bar_tag = Some(file_tag.raw());
    tree2.set_active_submenu(
        irisui::widgets::declarative::types::hash_label("DropdownMenu"),
        sub_tag.raw(),
    );
    tree2.event_state.frame_clicked_tag = Some(ep1_tag.raw());
    let root2 = tree2.create_root().expect("root2");
    {
        let mut scope = UiScope::new(&mut tree2, root2);
        let _ = build_top_menu_bar(&mut scope, 1920.0, state, &mut bus);
    }
    assert!(
        matches!(
            bus.drain().next(),
            Some(EngineUiAction::LoadSceneFromPath(ref p)) if p == &valid_path
        ),
        "Clicking valid recent scene must emit LoadSceneFromPath"
    );
    assert_eq!(
        tree2.active_menu_bar_tag, None,
        "Selecting a recent scene must close the menu bar dropdown"
    );

    // Clicking Clear Recent Scenes emits ClearRecentScenes.
    let mut tree3 = UiTree::new();
    let mut bus3 = irisui::workbench::ActionBus::new();
    let clear_tag = sub_tag.child("Clear Recent Scenes");
    tree3.active_menu_bar_tag = Some(file_tag.raw());
    tree3.set_active_submenu(
        irisui::widgets::declarative::types::hash_label("DropdownMenu"),
        sub_tag.raw(),
    );
    tree3.event_state.frame_clicked_tag = Some(clear_tag.raw());
    let root3 = tree3.create_root().expect("root3");
    {
        let mut scope = UiScope::new(&mut tree3, root3);
        let _ = build_top_menu_bar(&mut scope, 1920.0, state, &mut bus3);
    }
    assert!(matches!(
        bus3.drain().next(),
        Some(EngineUiAction::ClearRecentScenes)
    ));
}

#[test]
fn test_menu_bar_action_emission_to_action_bus() {
    let (clicked, actions, _tree) = click_menu_item("File", "Exit", default_state());
    assert_eq!(clicked, Some(UiTag::from_str("File").child("Exit")));
    assert_eq!(actions.len(), 1);
    assert!(matches!(actions[0], EngineUiAction::Exit));
}

#[test]
fn test_menu_bar_file_import_and_prefab_actions() {
    let (_clicked, model_actions, _tree) =
        click_menu_item("File", "Import Model...", default_state());
    assert!(matches!(
        model_actions.as_slice(),
        [EngineUiAction::OpenModelDialog]
    ));

    let (_clicked, prefab_actions, _tree) =
        click_menu_item("File", "Load Prefab...", default_state());
    assert!(matches!(
        prefab_actions.as_slice(),
        [EngineUiAction::OpenLoadPrefabDialog]
    ));
}

#[test]
fn test_menu_bar_view_repurposed_without_duplicate_panels() {
    let state = TopMenuBarState {
        grid_enabled: true,
        wireframe_enabled: false,
        show_all_colliders: true,
        live_updates_enabled: true,
        is_orthographic: false,
        is_local_gizmo_space: false,
        is_lit_shading: false,
        ..default_state()
    };

    let (_clicked, grid_actions, tree) = click_menu_item("View", "Show Grid", state);
    assert!(matches!(
        grid_actions.as_slice(),
        [EngineUiAction::SetGridEnabled(false)]
    ));
    assert!(
        !tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("Hierarchy")),
        "View menu must no longer duplicate Window panel toggles"
    );

    let (_clicked, wire_actions, _tree) = click_menu_item("View", "Wireframe", state);
    assert!(matches!(
        wire_actions.as_slice(),
        [EngineUiAction::SetWireframe(true)]
    ));

    let (_clicked, collider_actions, _tree) = click_menu_item("View", "Show All Colliders", state);
    assert!(matches!(
        collider_actions.as_slice(),
        [EngineUiAction::SetShowAllColliders(false)]
    ));

    let (_clicked, proj_actions, _tree) = click_menu_item("View", "Orthographic Camera", state);
    assert!(matches!(
        proj_actions.as_slice(),
        [EngineUiAction::ToggleCameraProjection]
    ));

    let (_clicked, gizmo_actions, _tree) = click_menu_item("View", "Local Gizmo Space", state);
    assert!(matches!(
        gizmo_actions.as_slice(),
        [EngineUiAction::ToggleGizmoSpace]
    ));

    let (_clicked, lit_actions, _tree) = click_menu_item("View", "Lit Shading", state);
    assert!(matches!(
        lit_actions.as_slice(),
        [EngineUiAction::SetPbrDebugView(
            ae_renderer::graphics_settings::PbrDebugView::Lit
        )]
    ));
}

#[test]
fn test_menu_bar_view_ui_scale_clamping_boundaries() {
    // Out-of-range low scale (0%) clamps to 60%: Zoom Out disabled, Zoom In targets 70%.
    let low_state = TopMenuBarState {
        ui_scale_percent: 0,
        ..default_state()
    };
    let (_clicked, zoom_out_low, _tree) = click_menu_item("View", "Zoom Out UI", low_state);
    assert!(
        zoom_out_low.is_empty(),
        "Zoom Out UI must be disabled at minimum scale"
    );
    let (_clicked, zoom_in_low, _tree) = click_menu_item("View", "Zoom In UI", low_state);
    assert!(matches!(
        zoom_in_low.as_slice(),
        [EngineUiAction::SetUiScale(s)] if (*s - 0.7).abs() < 0.001
    ));

    // Out-of-range high scale (9999%) clamps to 200%: Zoom In disabled, Zoom Out targets 190%.
    let high_state = TopMenuBarState {
        ui_scale_percent: 9999,
        ..default_state()
    };
    let (_clicked, zoom_in_high, _tree) = click_menu_item("View", "Zoom In UI", high_state);
    assert!(
        zoom_in_high.is_empty(),
        "Zoom In UI must be disabled at maximum scale"
    );
    let (_clicked, zoom_out_high, _tree) = click_menu_item("View", "Zoom Out UI", high_state);
    assert!(matches!(
        zoom_out_high.as_slice(),
        [EngineUiAction::SetUiScale(s)] if (*s - 1.9).abs() < 0.001
    ));
}

#[test]
fn test_menu_bar_entity_switches_between_3d_and_2d() {
    let (_clicked, cube_actions, tree_3d) = click_menu_item("Entity", "Cube", default_state());
    assert!(matches!(
        cube_actions.as_slice(),
        [EngineUiAction::SpawnShape(Shape::Cube)]
    ));
    assert!(
        !tree_3d
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("Player Sprite")),
        "3D Entity menu must not show 2D sprite entries"
    );

    let state_2d = TopMenuBarState {
        is_2d_mode: true,
        ..default_state()
    };
    let (_clicked, sprite_actions, tree_2d) = click_menu_item("Entity", "Player Sprite", state_2d);
    assert!(matches!(
        sprite_actions.as_slice(),
        [EngineUiAction::SpawnPlayerSprite]
    ));
    assert!(
        !tree_2d
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("Cube")),
        "2D Entity menu must not show 3D primitive entries"
    );
    assert!(
        !tree_2d
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("Orthographic Camera"))
    );
}

#[test]
fn test_menu_bar_edit_delete_enablement_and_gc() {
    let (_clicked, disabled_delete, _tree) =
        click_menu_item("Edit", "Delete Selected", default_state());
    assert!(
        disabled_delete.is_empty(),
        "Delete Selected must be disabled when nothing is selected"
    );

    let with_sel = TopMenuBarState {
        has_selection: true,
        ..default_state()
    };
    let (_clicked, delete_actions, _tree) = click_menu_item("Edit", "Delete Selected", with_sel);
    assert!(matches!(
        delete_actions.as_slice(),
        [EngineUiAction::DeleteSelected]
    ));

    let (_clicked, gc_actions, _tree) = click_menu_item("Edit", "Garbage Collect", with_sel);
    assert!(matches!(
        gc_actions.as_slice(),
        [EngineUiAction::GarbageCollect]
    ));
}

#[test]
fn test_menu_bar_window_reset_uses_svg_icon_and_help_actions() {
    let (_clicked, reset_actions, window_tree) =
        click_menu_item("Window", "Reset Layout to Default", default_state());
    assert!(matches!(
        reset_actions.as_slice(),
        [EngineUiAction::ResetLayout]
    ));
    assert!(
        window_tree
            .iter()
            .any(|(_, n)| n.texture_uv == Some(ICON_REFRESH)),
        "Reset Layout to Default must use ICON_REFRESH atlas SVG"
    );
    assert!(
        !window_tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("↺")),
        "Unicode reset arrow must be replaced by SVG icon"
    );

    let (_clicked, keymap_actions, _tree) =
        click_menu_item("Help", "Keyboard Shortcuts", default_state());
    assert!(matches!(
        keymap_actions.as_slice(),
        [EngineUiAction::OpenPreferencesTab(4)]
    ));

    let (_clicked, doc_actions, _tree) = click_menu_item("Help", "Documentation", default_state());
    assert!(matches!(
        doc_actions.as_slice(),
        [EngineUiAction::OpenExternalUrl(url)] if url.starts_with("https://")
    ));

    let (_clicked, issue_actions, _tree) = click_menu_item("Help", "Report Issue", default_state());
    assert!(matches!(
        issue_actions.as_slice(),
        [EngineUiAction::OpenExternalUrl(url)] if url.contains("/issues")
    ));
}

#[test]
fn test_menu_bar_export_trigger_opens_export_modal_directly() {
    let (_clicked, actions, tree) = click_menu_item("File", "Export Project...", default_state());
    assert!(
        tree.is_modal_open(EXPORT_MODAL_TAG.raw()),
        "Clicking Export Project... must open EXPORT_MODAL_TAG directly"
    );
    assert!(actions.is_empty());
}

#[test]
fn test_top_menu_bar_about_modal_opens_and_renders() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut action_bus = irisui::workbench::ActionBus::new();

    assert!(!tree.is_modal_open(ABOUT_MODAL_TAG.raw()));
    tree.open_modal(ABOUT_MODAL_TAG.raw());
    assert!(tree.is_modal_open(ABOUT_MODAL_TAG.raw()));

    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = build_top_menu_bar(&mut scope, 1920.0, default_state(), &mut action_bus);
    }

    let mut has_scrim = false;
    let mut has_about_card = false;
    let mut card_rect = Rect::ZERO;
    for (_id, node) in tree.iter() {
        if node.layer == UiLayer::Modal {
            if node.name.as_deref() == Some("ModalScrim") {
                has_scrim = true;
                assert!(
                    node.computed_rect.width >= 1920.0,
                    "ModalScrim must span full screen width, got {:?}",
                    node.computed_rect
                );
            } else if node.name.as_deref() == Some("ModalDialogCard") {
                has_about_card = true;
                card_rect = node.computed_rect;
            }
        }
    }

    assert!(has_scrim, "Modal scrim must be rendered on UiLayer::Modal");
    assert!(has_about_card, "Modal dialog card must be rendered");
    assert!(
        card_rect.x > 0.0 && card_rect.y > 0.0,
        "Modal dialog card must be centered in positive viewport space, found: {:?}",
        card_rect
    );
    let expected_x = (1920.0 - 480.0) / 2.0;
    assert!(
        (card_rect.x - expected_x).abs() < 1.0,
        "Expected x to be centered near {}, found {}",
        expected_x,
        card_rect.x
    );
}

#[test]
fn test_modal_second_open_click_inside_card_does_not_dismiss_root_cause() {
    use irisui::core::event::{MouseButton, UiEvent};
    use irisui::core::geometry::Point;

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");

    tree.open_modal(ABOUT_MODAL_TAG.raw());
    assert!(tree.is_modal_open(ABOUT_MODAL_TAG.raw()));

    {
        let mut scope = UiScope::new(&mut tree, root);
        render_about_modal_if_active(&mut scope);
    }
    assert!(tree.is_modal_open(ABOUT_MODAL_TAG.raw()));

    tree.close_modal(ABOUT_MODAL_TAG.raw());
    assert!(!tree.is_modal_open(ABOUT_MODAL_TAG.raw()));

    tree.open_modal(ABOUT_MODAL_TAG.raw());
    assert!(tree.is_modal_open(ABOUT_MODAL_TAG.raw()));

    tree.clear();
    let root = tree.create_root().expect("Root node creation must succeed");
    {
        let mut scope = UiScope::new(&mut tree, root);
        render_about_modal_if_active(&mut scope);
    }
    assert!(tree.is_modal_open(ABOUT_MODAL_TAG.raw()));

    tree.dispatch_event(&UiEvent::MouseDown {
        point: Point::new(960.0, 540.0),
        button: MouseButton::Left,
    });
    tree.dispatch_event(&UiEvent::MouseUp {
        point: Point::new(960.0, 540.0),
        button: MouseButton::Left,
    });

    {
        let mut scope = UiScope::new(&mut tree, root);
        render_about_modal_if_active(&mut scope);
    }
    assert!(
        tree.is_modal_open(ABOUT_MODAL_TAG.raw()),
        "Clicking inside the modal card on the 2nd open must NOT dismiss the modal"
    );

    tree.dispatch_event(&UiEvent::MouseDown {
        point: Point::new(50.0, 50.0),
        button: MouseButton::Left,
    });
    tree.dispatch_event(&UiEvent::MouseUp {
        point: Point::new(50.0, 50.0),
        button: MouseButton::Left,
    });

    {
        let mut scope = UiScope::new(&mut tree, root);
        render_about_modal_if_active(&mut scope);
    }
    assert!(
        !tree.is_modal_open(ABOUT_MODAL_TAG.raw()),
        "Clicking outside on the backdrop scrim MUST dismiss the modal"
    );
}

#[test]
fn test_menu_bar_renders_compiling_badge_and_pause_step_controls() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    let mut action_bus = irisui::workbench::ActionBus::new();

    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = build_top_menu_bar(
            &mut scope,
            1920.0,
            TopMenuBarState {
                is_editing: false,
                scripting_status: EditorScriptingStatus {
                    is_play_paused: false,
                    is_script_compiling: true,
                },
                ..default_state()
            },
            &mut action_bus,
        );
    }
    assert!(
        tree.iter()
            .any(|(_, n)| n.text.as_deref() == Some("⟳ Compiling...") && !n.interactive),
        "Compiling badge must appear as non-interactive label"
    );
    assert!(tree.iter().any(|(_, n)| n.text.as_deref() == Some("Pause")));
    assert!(
        !tree.iter().any(|(_, n)| n.text.as_deref() == Some("Step")),
        "Step button must remain hidden while Play is unpaused"
    );

    tree.clear();
    let root = tree.create_root().expect("Root node creation must succeed");
    let step_tag = UiTag::from_str("menubar.right").child("Step").raw();
    tree.event_state.frame_clicked_tag = Some(step_tag);
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = build_top_menu_bar(
            &mut scope,
            1920.0,
            TopMenuBarState {
                is_editing: false,
                scripting_status: EditorScriptingStatus {
                    is_play_paused: true,
                    is_script_compiling: false,
                },
                ..default_state()
            },
            &mut action_bus,
        );
    }
    assert!(
        !tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("⟳ Compiling...")),
        "Compiling badge must hide when compilation finishes"
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.text.as_deref() == Some("Resume"))
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.texture_uv == Some(ICON_STEP_FORWARD))
    );
    assert!(tree.iter().any(|(_, n)| n.texture_uv == Some(ICON_CLOSE)));
    let emitted: Vec<_> = action_bus.drain().collect();
    assert!(
        emitted
            .iter()
            .any(|a| matches!(a, EngineUiAction::StepPlayFrame))
    );
}
