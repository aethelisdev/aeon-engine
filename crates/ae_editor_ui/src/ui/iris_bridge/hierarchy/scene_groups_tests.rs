// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for Play-mode multi-scene Hierarchy grouping, Turkish UTF-8 search (including
//! dotless `I`/`ı`), collapsible headers, DFS parent/child indentation, and context menus.

use super::scene_groups::{
    GroupedHierarchyParams, build_grouped_hierarchy_rows, populate_groups_single_pass,
    scene_group_header_tag, should_group_by_scene,
};
use super::types::{HierarchyFilter, SceneGroupsScratch, make_row_tag};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{PersistAcrossScenes, SceneHandle, SceneMembership};
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::collections::BTreeSet;

fn sample_scenes() -> Vec<ae_scripting::SceneSummary> {
    vec![
        ae_scripting::SceneSummary {
            handle: SceneHandle(2),
            name: "Episode1".to_owned(),
            path: "Worlds/ep1.aeworld".to_owned(),
            is_2d: false,
            is_active: true,
            entity_count: 1,
        },
        ae_scripting::SceneSummary {
            handle: SceneHandle(3),
            name: "HudScene".to_owned(),
            path: "Worlds/hud.aeworld".to_owned(),
            is_2d: true,
            is_active: false,
            entity_count: 1,
        },
    ]
}

fn left_click() -> InteractionEvent {
    InteractionEvent::Click {
        button: MouseButton::Left,
    }
}

#[test]
fn test_grouped_hierarchy_empty_loaded_scenes_never_hides_entities() {
    let mut world = ae_ecs::World::new();
    let _gm = world.spawn((
        ae_plugin_api::Name("GameManager".to_owned()),
        PersistAcrossScenes::default(),
    ));
    let _hero = world.spawn((ae_plugin_api::Name("Hero".to_owned()),));
    assert!(!should_group_by_scene(false, &world, &[]));
    assert!(should_group_by_scene(false, &world, &sample_scenes()));
    assert!(!should_group_by_scene(true, &world, &sample_scenes()));

    let mut scratch = SceneGroupsScratch::default();
    assert_eq!(
        populate_groups_single_pass(&world, &[], HierarchyFilter::All, "", &mut scratch),
        0
    );
}

#[test]
fn test_grouped_hierarchy_sections_filters_turkish_search_and_collapse() {
    let mut world = ae_ecs::World::new();
    let _gm = world.spawn((
        ae_plugin_api::Name("ŞehirYöneticisi".to_owned()),
        PersistAcrossScenes::default(),
        SceneMembership {
            scene: SceneHandle::PERSISTENT,
        },
    ));
    let hero = world.spawn((
        ae_plugin_api::Name("İstanbulKahraman".to_owned()),
        SceneMembership {
            scene: SceneHandle(2),
        },
    ));
    let _weapon = world.spawn((
        ae_plugin_api::Name("IşıkKılıcı".to_owned()),
        ae_plugin_api::Parent(hero),
        SceneMembership {
            scene: SceneHandle(2),
        },
    ));
    let _hud = world.spawn((
        ae_plugin_api::Name("HudOverlay".to_owned()),
        ae_plugin_api::UiCanvas::default(),
        SceneMembership {
            scene: SceneHandle(3),
        },
    ));
    let _orphan = world.spawn((
        ae_plugin_api::Name("Orphan".to_owned()),
        SceneMembership {
            scene: SceneHandle(99),
        },
    ));
    let _hidden_pause = world.spawn((
        ae_plugin_api::Name("Pause".to_owned()),
        ae_ui::PauseMenuUiTag,
        SceneMembership {
            scene: SceneHandle(2),
        },
    ));

    let scenes = sample_scenes();
    let mut collapsed = BTreeSet::new();
    let mut scratch = SceneGroupsScratch::default();
    let mut bus = ActionBus::new();

    let total =
        populate_groups_single_pass(&world, &scenes, HierarchyFilter::All, "", &mut scratch);
    assert_eq!(
        total, 5,
        "PauseMenuUiTag must be excluded from footer count"
    );

    // Full tree renders active + secondary + unlisted + persistent + 5 rows.
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    {
        let mut scope = UiScope::new(&mut tree, root);
        let _ = build_grouped_hierarchy_rows(
            &mut scope,
            &world,
            GroupedHierarchyParams {
                loaded_scenes: &scenes,
                search_query: "",
                filter: HierarchyFilter::All,
                selected_entity: None,
                collapsed: &mut collapsed,
                scratch: &mut scratch,
            },
            &mut bus,
        );
    }
    let mut active_hdr = 0usize;
    let mut secondary_hdr = 0usize;
    let mut unlisted_hdr = 0usize;
    let mut persistent_hdr = 0usize;
    let mut row_paddings = Vec::new();
    tree.traverse_depth_first(root, &mut |_id, node| match node.name.as_deref() {
        Some("HierarchySceneGroupActive") => active_hdr += 1,
        Some("HierarchySceneGroup") => secondary_hdr += 1,
        Some("HierarchySceneGroupUnlisted") => unlisted_hdr += 1,
        Some("HierarchySceneGroupPersistent") => persistent_hdr += 1,
        Some("HierarchyEntityRow") => row_paddings.push(node.style.padding.left),
        _ => {}
    });
    assert_eq!(
        (active_hdr, secondary_hdr, unlisted_hdr, persistent_hdr),
        (1, 1, 1, 1)
    );
    assert_eq!(row_paddings.len(), 5);
    // Child row ("IşıkKılıcı") must indent strictly deeper than parent ("İstanbulKahraman").
    assert!(
        row_paddings[1] > row_paddings[0],
        "expected DFS child padding > parent padding: {row_paddings:?}"
    );

    // Turkish Unicode case-insensitive search including dotted İ/i and dotless I/ı.
    assert_eq!(
        populate_groups_single_pass(&world, &scenes, HierarchyFilter::All, "şehir", &mut scratch),
        1
    );
    assert_eq!(
        populate_groups_single_pass(
            &world,
            &scenes,
            HierarchyFilter::All,
            "istanbul",
            &mut scratch
        ),
        1
    );
    assert_eq!(
        populate_groups_single_pass(&world, &scenes, HierarchyFilter::All, "ışık", &mut scratch),
        1
    );
    assert_eq!(
        populate_groups_single_pass(&world, &scenes, HierarchyFilter::All, "KILIC", &mut scratch),
        1
    );
    assert_eq!(
        populate_groups_single_pass(&world, &scenes, HierarchyFilter::Ui, "", &mut scratch),
        1
    );

    // Clicking header toggles collapse state.
    let events = [(scene_group_header_tag(2), left_click())];
    let mut tree2 = UiTree::new();
    let root2 = tree2.create_root().expect("root2");
    {
        let mut scope = UiScope::with_tagged_interactions(&mut tree2, root2, &events, None);
        let _ = build_grouped_hierarchy_rows(
            &mut scope,
            &world,
            GroupedHierarchyParams {
                loaded_scenes: &scenes,
                search_query: "",
                filter: HierarchyFilter::All,
                selected_entity: None,
                collapsed: &mut collapsed,
                scratch: &mut scratch,
            },
            &mut bus,
        );
    }
    assert!(
        collapsed.contains(&2),
        "clicking scene header must collapse group"
    );

    // Re-render while collapsed -> Episode1's 2 rows are hidden.
    let mut tree3 = UiTree::new();
    let root3 = tree3.create_root().expect("root3");
    {
        let mut scope = UiScope::new(&mut tree3, root3);
        let _ = build_grouped_hierarchy_rows(
            &mut scope,
            &world,
            GroupedHierarchyParams {
                loaded_scenes: &scenes,
                search_query: "",
                filter: HierarchyFilter::All,
                selected_entity: None,
                collapsed: &mut collapsed,
                scratch: &mut scratch,
            },
            &mut bus,
        );
    }
    let mut collapsed_rows = 0usize;
    tree3.traverse_depth_first(root3, &mut |_id, node| {
        if node.name.as_deref() == Some("HierarchyEntityRow") {
            collapsed_rows += 1;
        }
    });
    assert_eq!(collapsed_rows, 3);

    // Right-clicking first visible row selects it and activates context menu popup.
    let mut tree4 = UiTree::new();
    tree4.event_state.frame_secondary_clicked_tag = Some(make_row_tag(0));
    tree4.event_state.frame_clicked_pos = Some(Point::new(120.0, 64.0));
    let root4 = tree4.create_root().expect("root4");
    {
        let mut scope = UiScope::new(&mut tree4, root4);
        let _ = build_grouped_hierarchy_rows(
            &mut scope,
            &world,
            GroupedHierarchyParams {
                loaded_scenes: &scenes,
                search_query: "",
                filter: HierarchyFilter::All,
                selected_entity: None,
                collapsed: &mut collapsed,
                scratch: &mut scratch,
            },
            &mut bus,
        );
    }
    assert!(
        tree4.event_state.active_context_menu.is_some(),
        "right-click on grouped row must open context menu"
    );
    assert!(
        tree4
            .event_state
            .active_context_menu
            .is_some_and(|menu| menu.owner_tag == make_row_tag(0))
    );
    assert!(
        bus.drain()
            .any(|a| matches!(a, EngineUiAction::SelectEntity(Some(_))))
    );
}
