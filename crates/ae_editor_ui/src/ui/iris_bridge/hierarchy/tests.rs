// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scene Hierarchy Menu & Submenu Invariant Unit Tests
//!
//! Verifies static cascading Add Menu dropdowns, `UiTree` SSOT context menus,
//! declarative `TreeModel` row rendering, eye visibility toggles, and frustum culling.

use super::add_menu::{draw_hierarchy_add_menu, hierarchy_add_menu_entries};
use super::types::{
    AddSubmenuId, HIERARCHY_TAG_ADD_BUTTON, HIERARCHY_TAG_DELETE_BUTTON, HIERARCHY_TAG_PANEL_ROOT,
    HIERARCHY_TAG_SEARCH_INPUT, HIERARCHY_TAG_VIEWPORT, HierarchyPanelState, make_eye_tag,
    make_row_tag,
};
use crate::ui::types::EngineUiAction;
use ae_ecs::World;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

fn build_add_menu(
    tree: &mut UiTree,
    parent_id: WidgetId,
    is_2d: bool,
    bus: &mut ActionBus<EngineUiAction>,
) -> Vec<Rect> {
    tree.open_popup(HIERARCHY_TAG_ADD_BUTTON.raw());
    let mut rects = Vec::new();
    if let Some(r) = draw_hierarchy_add_menu(&mut UiScope::new(tree, parent_id), is_2d, bus) {
        rects.push(r);
    }
    for (_, node) in tree.iter() {
        if node.layer == UiLayer::Popup
            && node.role == WidgetRole::DropdownPopup
            && node
                .name
                .as_deref()
                .is_some_and(|nm| nm.ends_with("Submenu"))
        {
            rects.push(node.computed_rect);
        }
    }
    rects
}

#[test]
fn test_hierarchy_add_submenu_renders_text_without_self_occlusion() {
    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("Root node must be created");
    tree.set_active_submenu(
        irisui::widgets::declarative::hash_label("HierarchyAddMenu"),
        AddSubmenuId::Objects3D.tag().raw(),
    );

    let mut bus = ActionBus::new();
    tree.set_root_bounds(Rect::new(0.0, 0.0, 1280.0, 720.0));
    let menu_rects = build_add_menu(&mut tree, root_id, false, &mut bus);

    assert!(menu_rects.len() >= 2);
    let active_dropdowns = [menu_rects[0], menu_rects[1]];
    let sections = irisui::IrisSurfaceHost::collect_text_sections_from_tree(
        &tree,
        &active_dropdowns,
        &[],
        &[],
    );
    let rendered_texts: Vec<&str> = sections.iter().map(|s| s.text.as_ref()).collect();

    for expected in [
        "3D Objects",
        "UI & Canvas",
        "Cube",
        "Sphere",
        "Cylinder",
        "Capsule",
        "Torus",
        "Triangle",
    ] {
        assert!(
            rendered_texts.contains(&expected),
            "Item '{expected}' must be visible without self-occlusion"
        );
    }
}

#[test]
fn test_hierarchy_ui_canvas_submenu_cascading_and_spawning() {
    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("Root node must be created");
    let root_tag = irisui::widgets::declarative::hash_label("HierarchyAddMenu");
    tree.set_active_submenu(root_tag, AddSubmenuId::UiCanvas.tag().raw());

    let mut bus = ActionBus::new();
    tree.set_root_bounds(Rect::new(0.0, 0.0, 1280.0, 720.0));
    let menu_rects = build_add_menu(&mut tree, root_id, false, &mut bus);

    assert_eq!(menu_rects.len(), 2);
    let root_card_rect = tree
        .find_node_by_name("HierarchyAddMenu")
        .and_then(|id| tree.get(id))
        .map(|n| n.computed_rect)
        .expect("HierarchyAddMenu card must exist");
    let submenu_rect = menu_rects[1];
    assert!(submenu_rect.x >= root_card_rect.right());

    let active_dropdowns = [root_card_rect, submenu_rect];
    let sections = irisui::IrisSurfaceHost::collect_text_sections_from_tree(
        &tree,
        &active_dropdowns,
        &[],
        &[],
    );
    let rendered_texts: Vec<&str> = sections.iter().map(|s| s.text.as_ref()).collect();
    assert!(rendered_texts.contains(&"Panel / Canvas Box"));
    assert!(rendered_texts.contains(&"Progress Bar"));

    let panel_click = Point::new(submenu_rect.x + 20.0, submenu_rect.y + 10.0);
    let hit = tree
        .hit_test_target(panel_click)
        .expect("Must hit Panel item");
    assert_eq!(hit.layer, UiLayer::Popup);
    assert_eq!(hit.role, WidgetRole::DropdownItem);
    assert_eq!(hit.tag, UiTag::from_str("Panel / Canvas Box").raw());
}

#[test]
fn test_hierarchy_add_menu_2d_mode_shows_2d_objects() {
    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("Root node must be created");
    tree.set_active_submenu(
        irisui::widgets::declarative::hash_label("HierarchyAddMenu"),
        AddSubmenuId::Objects2D.tag().raw(),
    );

    let mut bus = ActionBus::new();
    tree.set_root_bounds(Rect::new(0.0, 0.0, 300.0, 600.0));
    let menu_rects = build_add_menu(&mut tree, root_id, true, &mut bus);
    assert_eq!(menu_rects.len(), 2);

    let entries = hierarchy_add_menu_entries(true);
    let has_2d_branch = entries.iter().any(|entry| {
        matches!(
            entry,
            CascadingMenuEntry::Submenu { tag, children, .. }
            if *tag == AddSubmenuId::Objects2D.tag() && children.len() == 3
        )
    });
    assert!(has_2d_branch);
}

#[test]
fn test_hierarchy_row_context_menu_via_tree_ssot_and_action_bus() {
    let mut world = World::new();
    let entity = world.spawn((ae_plugin_api::Name("TestEntity".into()),));

    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("Root node must be created");
    UiScope::new(&mut tree, root_id).finish_layout(Rect::new(0.0, 0.0, 1920.0, 1080.0));

    let mut state = HierarchyPanelState::default();
    let mut bus = ActionBus::new();

    // Right click on row 0 opens UiTree context menu SSOT and selects entity
    let row_tag = make_row_tag(0);
    crate::ui::panel_layout::PanelId::Hierarchy
        .surface()
        .expect("Hierarchy surface")
        .show(&mut UiScope::new(&mut tree, root_id), |s| {
            super::panel::build_hierarchy_panel(s, &world, 1, None, false, &mut state, &mut bus);
        });
    let row_node_id = tree.find_node_by_tag(row_tag).expect("Row node exists");
    tree.event_state.frame_secondary_clicked_id = Some(row_node_id);
    tree.event_state.frame_secondary_clicked_tag = Some(row_tag);
    tree.event_state.frame_clicked_pos = Some(Point::new(120.0, 200.0));
    let _ = bus.drain();

    crate::ui::panel_layout::PanelId::Hierarchy
        .surface()
        .expect("Hierarchy surface")
        .show(&mut UiScope::new(&mut tree, root_id), |s| {
            super::panel::build_hierarchy_panel(s, &world, 1, None, false, &mut state, &mut bus);
        });
    assert!(tree.event_state.active_context_menu.is_some());

    // Find the actual tag assigned to "Toggle Visibility" inside ContextMenuPopup
    let ctx_popup_id = tree
        .event_state
        .active_context_menu
        .and_then(|m| m.container_id)
        .expect("ContextMenuPopup container exists");
    let vis_item_tag = tree
        .get(ctx_popup_id)
        .and_then(|p| p.children.get(1).copied())
        .and_then(|cid| tree.get(cid))
        .map(|n| n.tag)
        .expect("Second ContextMenuItem ('Toggle Visibility') exists");

    // Clicking "Toggle Visibility" emits ToggleVisibility(entity) directly to ActionBus
    tree.event_state.frame_secondary_clicked_id = None;
    tree.event_state.frame_secondary_clicked_tag = None;
    tree.event_state.frame_clicked_tag = Some(vis_item_tag);
    let _ = bus.drain();
    crate::ui::panel_layout::PanelId::Hierarchy
        .surface()
        .expect("Hierarchy surface")
        .show(&mut UiScope::new(&mut tree, root_id), |s| {
            super::panel::build_hierarchy_panel(s, &world, 1, None, false, &mut state, &mut bus);
        });

    let mut emitted = bus.drain();
    assert!(emitted.any(|a| matches!(a, EngineUiAction::ToggleVisibility(e) if e == entity)));
    assert!(tree.event_state.active_context_menu.is_none());
}

#[test]
fn test_hierarchy_eye_visibility_click_and_rebuild_invalidation() {
    use crate::ui::iris_bridge::icons::{ICON_EYE_CLOSED, ICON_EYE_OPEN};

    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::Name("TestEntity".into()),));

    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("Root node must be created");
    UiScope::new(&mut tree, root_id).finish_layout(Rect::new(0.0, 0.0, 1920.0, 1080.0));

    let panel_rect = Rect::new(0.0, 40.0, 300.0, 600.0);
    tree.set_root_bounds(panel_rect);

    let mut state = HierarchyPanelState::default();
    let mut bus = ActionBus::new();

    tree.event_state.frame_clicked_tag = Some(make_eye_tag(0));
    crate::ui::panel_layout::PanelId::Hierarchy
        .surface()
        .expect("Hierarchy surface")
        .show(&mut UiScope::new(&mut tree, root_id), |s| {
            super::panel::build_hierarchy_panel(s, &world, 1, None, false, &mut state, &mut bus);
        });
    assert!(
        bus.drain()
            .any(|a| matches!(a, EngineUiAction::ToggleVisibility(e) if e == entity))
    );

    let mut eye_uv_opt = None;
    let mut eye_tag_opt = None;
    tree.traverse_depth_first(root_id, &mut |_, node| {
        if node.name.as_deref() == Some("EyeVisibilityButton") {
            eye_tag_opt = Some(node.tag);
        }
        if eye_uv_opt.is_none() && node.texture_uv == Some(ICON_EYE_OPEN) {
            eye_uv_opt = Some(ICON_EYE_OPEN);
        }
    });
    assert_eq!(eye_uv_opt, Some(ICON_EYE_OPEN));
    assert_eq!(eye_tag_opt, Some(make_eye_tag(0)));

    let _ = world.insert_one(entity, ae_plugin_api::Hidden);

    let mut new_tree = UiTree::new();
    let new_root = new_tree.create_root().expect("Root node must be created");
    new_tree.set_root_bounds(panel_rect);
    super::panel::build_hierarchy_panel(
        &mut UiScope::new(&mut new_tree, new_root),
        &world,
        1,
        None,
        false,
        &mut state,
        &mut bus,
    );

    let mut closed_eye_uv_opt = None;
    new_tree.traverse_depth_first(new_root, &mut |_, node| {
        if node.texture_uv == Some(ICON_EYE_CLOSED) {
            closed_eye_uv_opt = Some(ICON_EYE_CLOSED);
        }
    });
    assert_eq!(closed_eye_uv_opt, Some(ICON_EYE_CLOSED));
}

#[test]
fn test_hierarchy_panel_declarative_scope_build() {
    let mut world = ae_ecs::World::new();
    let _e1 = world.spawn((ae_plugin_api::Name("Entity Alpha".into()),));
    let _e2 = world.spawn((ae_plugin_api::Name("Entity Beta".into()),));

    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("Root node must be created");
    tree.set_root_bounds(Rect::new(10.0, 10.0, 280.0, 500.0));

    let mut state = HierarchyPanelState::default();
    let mut bus = ActionBus::new();

    crate::ui::panel_layout::PanelId::Hierarchy
        .surface()
        .expect("Hierarchy surface")
        .show(&mut UiScope::new(&mut tree, root_id), |s| {
            super::panel::build_hierarchy_panel(s, &world, 1, None, false, &mut state, &mut bus);
        });
    let max_scroll = tree.max_scroll(HIERARCHY_TAG_VIEWPORT.raw());
    assert_eq!(
        tree.retained_tree(HIERARCHY_TAG_VIEWPORT.raw())
            .expect("retained tree")
            .visible_count(),
        2
    );
    assert!(max_scroll >= 0.0);

    let mut found_panel_root = false;
    let mut found_search_input = false;
    let mut found_add_btn = false;
    let mut found_delete_btn = false;
    let mut row_count = 0;

    tree.traverse_depth_first(root_id, &mut |_, node| {
        if node.tag == HIERARCHY_TAG_PANEL_ROOT.raw() {
            found_panel_root = true;
        } else if node.tag == HIERARCHY_TAG_SEARCH_INPUT.raw() {
            found_search_input = true;
        } else if node.tag == HIERARCHY_TAG_ADD_BUTTON.raw() {
            found_add_btn = true;
        } else if node.tag == HIERARCHY_TAG_DELETE_BUTTON.raw() {
            found_delete_btn = true;
        } else if node.tag == make_row_tag(0) || node.tag == make_row_tag(1) {
            row_count += 1;
        }
    });

    assert!(found_panel_root);
    assert!(found_search_input);
    assert!(found_add_btn);
    assert!(found_delete_btn);
    assert_eq!(row_count, 2);
}

#[test]
fn test_hierarchy_frustum_culling_limits_rendered_node_count() {
    let mut world = ae_ecs::World::new();
    for i in 0..1000 {
        let _ = world.spawn((ae_plugin_api::Name(format!("Entity_{i}")),));
    }

    let mut tree = UiTree::new();
    let root_id = tree.create_root().expect("Root node must be created");
    tree.set_root_bounds(Rect::new(0.0, 0.0, 300.0, 200.0));

    let mut state = HierarchyPanelState::default();
    let mut bus = ActionBus::new();

    crate::ui::panel_layout::PanelId::Hierarchy
        .surface()
        .expect("Hierarchy surface")
        .show(&mut UiScope::new(&mut tree, root_id), |s| {
            super::panel::build_hierarchy_panel(s, &world, 1, None, false, &mut state, &mut bus);
        });
    let max_scroll = tree.max_scroll(HIERARCHY_TAG_VIEWPORT.raw());
    assert_eq!(
        tree.retained_tree(HIERARCHY_TAG_VIEWPORT.raw())
            .expect("retained tree")
            .visible_count(),
        1000
    );
    assert!(max_scroll > 1000.0);

    let mut rendered_rows_count = 0;
    tree.traverse_depth_first(root_id, &mut |_, node| {
        if node.name.as_deref() == Some("HierarchyEntityRow") {
            rendered_rows_count += 1;
        }
    });
    assert!((5..=16).contains(&rendered_rows_count));
}

#[test]
fn test_hierarchy_header_and_row_hover_styling() {
    let mut world = ae_ecs::World::new();
    let _ent = world.spawn((ae_plugin_api::Name("TestEntity".to_string()),));

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation must succeed");
    tree.set_root_bounds(Rect::new(0.0, 0.0, 300.0, 400.0));

    let mut state = HierarchyPanelState::default();
    let mut bus = ActionBus::new();

    crate::ui::panel_layout::PanelId::Hierarchy
        .surface()
        .expect("Hierarchy surface")
        .show(&mut UiScope::new(&mut tree, root), |s| {
            super::panel::build_hierarchy_panel(s, &world, 1, None, false, &mut state, &mut bus);
        });

    let (_, add_node) = tree
        .iter()
        .find(|(_, n)| n.tag == HIERARCHY_TAG_ADD_BUTTON.raw())
        .expect("Add button must exist");
    assert_eq!(
        add_node.style.hover_background,
        Some(Color::rgba(0.30, 0.35, 0.45, 0.98))
    );

    let row_tag = make_row_tag(0);
    let (_, row_node) = tree
        .iter()
        .find(|(_, n)| n.tag == row_tag)
        .expect("Entity row must exist");
    assert_eq!(
        row_node.style.hover_background,
        Some(Color::rgba(0.14, 0.18, 0.26, 0.65))
    );

    let add_center = Point::new(
        add_node.computed_rect.x + add_node.computed_rect.width * 0.5,
        add_node.computed_rect.y + add_node.computed_rect.height * 0.5,
    );
    assert_eq!(
        tree.hit_test_target(add_center).map(|h| h.tag),
        Some(HIERARCHY_TAG_ADD_BUTTON.raw())
    );

    let row_center = Point::new(
        row_node.computed_rect.x + row_node.computed_rect.width * 0.5,
        row_node.computed_rect.y + row_node.computed_rect.height * 0.5,
    );
    assert_eq!(
        tree.hit_test_target(row_center).map(|h| h.tag),
        Some(row_tag)
    );
}

#[test]
fn test_hierarchy_panel_rebuilds_cleanly_after_world_replacement_same_len() {
    use super::types::HIERARCHY_TAG_VIEWPORT;
    use crate::ui::EditorTelemetrySnapshot;
    use crate::ui::panel_layout::PanelId;
    use crate::ui::panel_registry::EditorPanelContext;
    use crate::ui::types::{EditorFrameData, ExportDialogState};
    use ae_assets::AssetBrowserState;
    use ae_renderer::asset::AssetStorage;
    use ae_renderer::graphics_settings::GraphicsSettings;
    use irisui::dock::DeferredNotifier;
    use irisui::workbench::{ActionBus, DialogHost};

    fn render_panel_frame(
        tree: &mut UiTree,
        world: &ae_ecs::World,
        editor_state: &ae_editor::editor_state::EditorState,
        state: &mut HierarchyPanelState,
    ) {
        tree.clear();
        let root = tree.create_root().expect("root node");
        tree.set_root_bounds(Rect::new(0.0, 0.0, 320.0, 500.0));

        let camera = ae_camera::Camera {
            position: cgmath::Point3::new(0.0, 2.0, 5.0),
            yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
            pitch: cgmath::Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ae_camera::ProjectionMode::Perspective,
            ortho_scale: 10.0,
            target: cgmath::Point3::new(0.0, 0.0, 0.0),
        };
        let graphics = GraphicsSettings::default();
        let snapping = ae_editor::snapping::SnapSettings::default();
        let config = ae_editor::editor_state::EditorConfig::default();
        let enabled = std::collections::HashSet::new();
        let telemetry = EditorTelemetrySnapshot::default();
        let mut browser = AssetBrowserState::default();
        let mut ui_designer = ae_uidesign::UiDesignerState::default();
        let mut export_modal = ExportDialogState::default();
        let textures = AssetStorage::default();
        let models = AssetStorage::default();

        let mut bus = ActionBus::new();
        let mut dialogs = DialogHost::new();
        let mut notifier = DeferredNotifier::<PanelId>::new();
        let mut scope = UiScope::new(tree, root);

        let mut ctx = EditorPanelContext {
            data: EditorFrameData {
                is_editing: true,
                is_2d_mode: false,
                scripting: crate::ui::EditorScriptingContext::default(),
                physics_2d: crate::ui::EditorPhysics2DContext::default(),
                view_panel_mask: 0,
                can_undo: false,
                can_redo: false,
                has_viewport_texture: false,
                viewport_rect: Rect::new(0.0, 0.0, 800.0, 600.0),
                camera: &camera,
                world,
                loaded_scenes: &[],
                editor_state,
                graphics_settings: &graphics,
                snapping_settings: &snapping,
                editor_config: &config,
                enable_live_updates: false,
                enabled_modules: &enabled,
                telemetry: &telemetry,
                gpu_adapter_name: "MockGPU",
                gpu_backend: "Vulkan",
                asset_browser: &mut browser,
                ui_designer_state: &mut ui_designer,
                export_modal: &mut export_modal,
                textures: &textures,
                models: &models,
            },
            action_bus: &mut bus,
            dialog_host: &mut dialogs,
            notifier: &mut notifier,
            blink_caret: false,
            cursor_pos: Point::new(0.0, 0.0),
            screen_size: Size::new(1280.0, 720.0),
            zoom_factor: 1.0,
            status_spans: None,
        };

        PanelId::Hierarchy
            .surface()
            .expect("Hierarchy surface")
            .show(&mut scope, |s| {
                state.draw_panel(s, &mut ctx);
            });
    }

    // World A: slot 0 = Citadel_Gate (parent), slot 2v2 = Citadel_Emblem (child after churn), slot 1 = Citadel_Bridge (root)
    let mut world_a = ae_ecs::World::new();
    let gate = world_a.spawn((ae_plugin_api::Name("Citadel_Gate".into()),));
    let bridge_a = world_a.spawn((ae_plugin_api::Name("Citadel_Bridge".into()),));
    let temp = world_a.spawn((ae_plugin_api::Name("TempSlot".into()),));
    let _ = world_a.despawn(temp);
    let emblem = world_a.spawn((
        ae_plugin_api::Name("Citadel_Emblem".into()),
        ae_plugin_api::Parent(gate),
    ));
    let _ = world_a.insert_one(gate, ae_plugin_api::Children(vec![emblem]));
    assert_eq!(world_a.len(), 3);
    let _ = bridge_a;

    // EditorState keeps history_revision == 0 across both renders (simulating non-undo scene reload).
    let editor_state = ae_editor::editor_state::EditorState::default();
    let mut state = HierarchyPanelState::default();
    let mut tree = UiTree::new();

    render_panel_frame(&mut tree, &world_a, &editor_state, &mut state);
    let rows_a: Vec<(u64, u16, bool)> = tree
        .retained_tree(HIERARCHY_TAG_VIEWPORT.raw())
        .expect("retained tree A")
        .rows()
        .iter()
        .map(|r| (r.key, r.depth, r.has_children))
        .collect();
    assert_eq!(rows_a.len(), 3);

    // World B: freshly loaded World::new() with identical entity count (3) in different slot order (all Gen=1).
    let mut world_b = ae_ecs::World::new();
    let bridge_b = world_b.spawn((ae_plugin_api::Name("Citadel_Bridge".into()),));
    let turret_b = world_b.spawn((ae_plugin_api::Name("Turret_Beta".into()),));
    let blaster_b = world_b.spawn((
        ae_plugin_api::Name("Hero_Blaster".into()),
        ae_plugin_api::Parent(turret_b),
    ));
    let _ = world_b.insert_one(turret_b, ae_plugin_api::Children(vec![blaster_b]));
    assert_eq!(world_b.len(), 3);

    render_panel_frame(&mut tree, &world_b, &editor_state, &mut state);

    let retained_b = tree
        .retained_tree(HIERARCHY_TAG_VIEWPORT.raw())
        .expect("retained tree B");
    // Every cached key must now be live in world_b (no stale Entity(2v2) from world_a).
    for row in retained_b.rows() {
        let ent = ae_ecs::Entity::from_bits(row.key).expect("valid key");
        assert!(
            world_b.contains(ent),
            "Retained tree holds stale dead entity {:?} from previous world",
            ent
        );
    }

    // Citadel_Bridge (bridge_b) MUST be a root leaf (depth=0, has_children=false), NOT inherit Citadel_Gate's old slot-0 children.
    let bridge_row = retained_b
        .rows()
        .iter()
        .find(|r| r.key == bridge_b.to_bits().get())
        .expect("Citadel_Bridge present in retained rows");
    assert_eq!(bridge_row.depth, 0);
    assert!(!bridge_row.has_children);

    let blaster_row = retained_b
        .rows()
        .iter()
        .find(|r| r.key == blaster_b.to_bits().get())
        .expect("Hero_Blaster present in retained rows");
    assert_eq!(blaster_row.depth, 1);
}
