// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::teardown::test_link_parent_child;
use super::*;
use ae_ecs::World;
use ae_plugin_api::{
    AssetGuid, Children, EntityGuid, Joint2D, LineReflectionProbeMode, LineRenderer, Name, Parent,
    PersistAcrossScenes, PersistPolicy, SceneHandle, SceneMembership, ScriptAttachment,
    ScriptLanguageKind, ScriptPropertyValue, ScriptStack, UiCanvas, UiCanvasRenderMode,
    UiPrefabInstanceLink, UiPropertyOverride, UiRadioOption, UiToggleGroup, UiWorldAnchor,
};
use ae_renderer::asset::AssetManager;
use ae_world::{ComponentRecord, EntityRecord};

fn make_record(
    guid: EntityGuid,
    parent_guid: Option<EntityGuid>,
    comps: Vec<ComponentRecord>,
) -> EntityRecord {
    let mut rec = EntityRecord::new(guid, parent_guid);
    rec.components = comps;
    rec
}

fn encode<T: serde::Serialize>(name: &str, value: &T) -> ComponentRecord {
    ComponentRecord::from_value(name, 1, value).expect("encode component record")
}

#[test]
fn test_additive_duplicate_load_remaps_all_internal_entity_guid_references() {
    let g_cam = EntityGuid::from_raw(100);
    let g_root = EntityGuid::from_raw(200);
    let g_child = EntityGuid::from_raw(300);
    let g_ext = EntityGuid::from_raw(9999);

    let mut stack = ScriptStack::default();
    let mut att = ScriptAttachment::new(1, "ai.rhai", ScriptLanguageKind::Rhai);
    att.overrides.insert(
        "target".to_string(),
        ScriptPropertyValue::EntityGuid(g_child),
    );
    att.overrides
        .insert("ext".to_string(), ScriptPropertyValue::EntityGuid(g_ext));
    stack.entries.push(att);

    let mut link = UiPrefabInstanceLink::new(AssetGuid::from_raw(77));
    link.overrides.push(UiPropertyOverride {
        target_node_guid: g_child,
        component_name: "UiText".to_string(),
        field_path: "text".to_string(),
        json_value: "\"hi\"".to_string(),
    });
    link.slot_bindings.push(("body".to_string(), g_child));

    let records = vec![
        make_record(g_cam, None, vec![encode("Name", &Name("Cam".to_string()))]),
        make_record(
            g_root,
            None,
            vec![
                encode("Name", &Name("Root".to_string())),
                encode(
                    "Joint2D",
                    &Joint2D {
                        connected_entity: Some(g_child),
                        ..Default::default()
                    },
                ),
                encode(
                    "LineRenderer",
                    &LineRenderer {
                        material_source: Some(g_child),
                        reflection_probe_mode: LineReflectionProbeMode::Single(g_cam),
                        ..Default::default()
                    },
                ),
                encode("ScriptStack", &stack),
                encode(
                    "UiCanvas",
                    &UiCanvas {
                        render_mode: UiCanvasRenderMode::ScreenSpaceCamera {
                            camera_entity: Some(g_cam),
                            plane_distance: 5.0,
                        },
                        ..Default::default()
                    },
                ),
                encode(
                    "UiWorldAnchor",
                    &UiWorldAnchor {
                        target_entity: Some(g_child),
                        ..Default::default()
                    },
                ),
                encode(
                    "UiToggleGroup",
                    &UiToggleGroup {
                        active_option: Some(g_child),
                        ..Default::default()
                    },
                ),
                encode("UiPrefabInstanceLink", &link),
            ],
        ),
        make_record(
            g_child,
            Some(g_root),
            vec![
                encode("Name", &Name("Child".to_string())),
                encode(
                    "UiRadioOption",
                    &UiRadioOption {
                        group_guid: Some(g_root),
                        ..Default::default()
                    },
                ),
            ],
        ),
    ];

    let mut world = World::new();
    let mut am = AssetManager::new();
    let s1 = SceneHandle(2);
    let s2 = SceneHandle(3);

    let r1 = spawn_scene_records_scoped_with_binder(
        s1,
        records.clone(),
        &mut am,
        &mut world,
        |_, _, _, _| {},
    );
    assert_eq!(r1.remapped_guids, 0);
    assert_eq!(r1.spawned_entities.len(), 3);

    let r2 =
        spawn_scene_records_scoped_with_binder(s2, records, &mut am, &mut world, |_, _, _, _| {});
    assert_eq!(r2.remapped_guids, 3);
    assert_eq!(r2.spawned_entities.len(), 3);

    let cam2 = r2.spawned_entities[0];
    let root2 = r2.spawned_entities[1];
    let child2 = r2.spawned_entities[2];
    let cam2_g = world.get_copied::<EntityGuid>(cam2).expect("cam2 guid");
    let root2_g = world.get_copied::<EntityGuid>(root2).expect("root2 guid");
    let child2_g = world.get_copied::<EntityGuid>(child2).expect("child2 guid");

    assert_ne!(cam2_g, g_cam);
    assert_ne!(root2_g, g_root);
    assert_ne!(child2_g, g_child);
    assert_eq!(
        world.get_copied::<Parent>(child2).expect("child2 parent").0,
        root2
    );
    assert_eq!(
        world
            .get_copied::<SceneMembership>(root2)
            .expect("s2")
            .scene,
        s2
    );

    assert_eq!(
        world
            .get_cloned::<Joint2D>(root2)
            .expect("joint")
            .connected_entity,
        Some(child2_g)
    );
    let line2 = world.get_cloned::<LineRenderer>(root2).expect("line");
    assert_eq!(line2.material_source, Some(child2_g));
    assert_eq!(
        line2.reflection_probe_mode,
        LineReflectionProbeMode::Single(cam2_g)
    );
    let stack2 = world.get_cloned::<ScriptStack>(root2).expect("stack");
    assert_eq!(
        stack2.entries[0].overrides.get("target"),
        Some(&ScriptPropertyValue::EntityGuid(child2_g))
    );
    assert_eq!(
        stack2.entries[0].overrides.get("ext"),
        Some(&ScriptPropertyValue::EntityGuid(g_ext))
    );
    let canvas2 = world.get_cloned::<UiCanvas>(root2).expect("canvas");
    assert_eq!(
        canvas2.render_mode,
        UiCanvasRenderMode::ScreenSpaceCamera {
            camera_entity: Some(cam2_g),
            plane_distance: 5.0,
        }
    );
    assert_eq!(
        world
            .get_copied::<UiWorldAnchor>(root2)
            .expect("anchor")
            .target_entity,
        Some(child2_g)
    );
    assert_eq!(
        world
            .get_cloned::<UiToggleGroup>(root2)
            .expect("toggle")
            .active_option,
        Some(child2_g)
    );
    assert_eq!(
        world
            .get_cloned::<UiRadioOption>(child2)
            .expect("radio")
            .group_guid,
        Some(root2_g)
    );
    let link2 = world
        .get_cloned::<UiPrefabInstanceLink>(root2)
        .expect("link");
    assert_eq!(link2.overrides[0].target_node_guid, child2_g);
    assert_eq!(link2.slot_bindings[0].1, child2_g);
}

#[test]
fn test_unique_persist_policy_skips_duplicate_singleton_subtree_and_allow_dup_remaps() {
    let g_mgr = EntityGuid::from_raw(501);
    let g_hud = EntityGuid::from_raw(502);
    let g_fx = EntityGuid::from_raw(601);

    let menu_records = vec![
        make_record(
            g_mgr,
            None,
            vec![encode(
                "PersistAcrossScenes",
                &PersistAcrossScenes::unique(),
            )],
        ),
        make_record(g_hud, Some(g_mgr), vec![]),
        make_record(
            g_fx,
            None,
            vec![encode(
                "PersistAcrossScenes",
                &PersistAcrossScenes::allow_duplicate(),
            )],
        ),
    ];

    let mut world = World::new();
    let mut am = AssetManager::new();
    let r1 = spawn_scene_records_scoped_with_binder(
        SceneHandle(2),
        menu_records.clone(),
        &mut am,
        &mut world,
        |_, _, _, _| {},
    );
    assert_eq!(r1.spawned_entities.len(), 3);
    assert_eq!(r1.skipped_persistent_duplicates, 0);
    assert_eq!(
        world
            .get_copied::<SceneMembership>(r1.spawned_entities[0])
            .expect("mgr membership")
            .scene,
        SceneHandle::PERSISTENT
    );
    assert_eq!(
        world
            .get_copied::<SceneMembership>(r1.spawned_entities[1])
            .expect("hud descendant membership")
            .scene,
        SceneHandle::PERSISTENT
    );

    // Reloading MainMenu must skip g_mgr + its g_hud child, while AllowDuplicateRemap spawns a remapped copy.
    let r2 = spawn_scene_records_scoped_with_binder(
        SceneHandle(3),
        menu_records,
        &mut am,
        &mut world,
        |_, _, _, _| {},
    );
    assert_eq!(r2.skipped_persistent_duplicates, 2);
    assert_eq!(r2.spawned_entities.len(), 1);
    assert_eq!(r2.remapped_guids, 1);

    let unique_count = world
        .query::<&PersistAcrossScenes>()
        .iter()
        .filter(|p| p.policy == PersistPolicy::UniqueBySourceGuid)
        .count();
    assert_eq!(unique_count, 1);
}

#[test]
fn test_despawn_preserves_persistent_child_clears_cross_scene_joint_and_handles_cycles() {
    let mut world = World::new();
    let mut am = AssetManager::new();
    let s2 = SceneHandle(2);
    let s3 = SceneHandle(3);

    let g_target = EntityGuid::from_raw(700);
    let non_persist_parent = world.spawn((SceneMembership::new(s2), g_target));
    let persist_child = world.spawn((
        EntityGuid::from_raw(701),
        PersistAcrossScenes::unique(),
        SceneMembership::new(SceneHandle::PERSISTENT),
    ));
    test_link_parent_child(&mut world, persist_child, non_persist_parent);

    let survivor_s3 = world.spawn((
        EntityGuid::from_raw(800),
        SceneMembership::new(s3),
        Joint2D {
            connected_entity: Some(g_target),
            ..Default::default()
        },
    ));

    let despawned = despawn_scene_entities(&mut world, &mut am, SceneDespawnTarget::Scene(s2));
    assert_eq!(despawned, vec![non_persist_parent]);
    assert!(!world.contains(non_persist_parent));
    assert!(world.contains(persist_child));
    assert!(!world.has::<Parent>(persist_child));
    assert_eq!(
        world
            .get_cloned::<Joint2D>(survivor_s3)
            .expect("survivor joint")
            .connected_entity,
        None
    );

    // Cycle safety + invalid scene handle rejection + cross-scene parent detach on move.
    let a = world.spawn((EntityGuid::from_raw(900), SceneMembership::new(s2)));
    let b = world.spawn((EntityGuid::from_raw(901), SceneMembership::new(s2)));
    test_link_parent_child(&mut world, b, a);
    test_link_parent_child(&mut world, a, b);
    assert_eq!(
        move_entity_subtree_to_scene(&mut world, a, SceneHandle::INVALID),
        0
    );
    assert_eq!(move_entity_subtree_to_scene(&mut world, a, s3), 2);
    assert_eq!(world.get_copied::<SceneMembership>(a).expect("a").scene, s3);
    assert_eq!(world.get_copied::<SceneMembership>(b).expect("b").scene, s3);

    // Detaching a child into another scene severs cross-scene Parent link.
    let root_s3 = world.spawn((EntityGuid::from_raw(910), SceneMembership::new(s3)));
    let child_s3 = world.spawn((EntityGuid::from_raw(911), SceneMembership::new(s3)));
    test_link_parent_child(&mut world, child_s3, root_s3);
    assert_eq!(move_entity_subtree_to_scene(&mut world, child_s3, s2), 1);
    assert!(!world.has::<Parent>(child_s3));
    assert!(
        !world
            .get_cloned::<Children>(root_s3)
            .expect("root children")
            .0
            .contains(&child_s3)
    );

    // set_persist_across_scenes_subtree sets source_guid and promotes/demotes subtree cleanly.
    assert_eq!(
        set_persist_across_scenes_subtree(
            &mut world,
            root_s3,
            true,
            PersistPolicy::UniqueBySourceGuid,
            s3
        ),
        1
    );
    assert_eq!(
        world
            .get_copied::<PersistAcrossScenes>(root_s3)
            .expect("marker")
            .source_guid,
        Some(EntityGuid::from_raw(910))
    );
    assert_eq!(
        world
            .get_copied::<SceneMembership>(root_s3)
            .expect("m")
            .scene,
        SceneHandle::PERSISTENT
    );
    assert_eq!(
        set_persist_across_scenes_subtree(
            &mut world,
            root_s3,
            false,
            PersistPolicy::UniqueBySourceGuid,
            s2
        ),
        1
    );
    assert!(!world.has::<PersistAcrossScenes>(root_s3));
    assert_eq!(
        world
            .get_copied::<SceneMembership>(root_s3)
            .expect("m")
            .scene,
        s2
    );
}

#[test]
fn test_intra_batch_duplicate_guid_and_unique_persist_are_isolated() {
    let g_dup = EntityGuid::from_raw(1200);
    let g_child = EntityGuid::from_raw(1201);
    let g_singleton = EntityGuid::from_raw(1300);

    let records = vec![
        make_record(
            g_dup,
            None,
            vec![encode("Name", &Name("First".to_string()))],
        ),
        make_record(
            g_child,
            Some(g_dup),
            vec![encode("Name", &Name("FirstChild".to_string()))],
        ),
        make_record(
            g_dup,
            None,
            vec![encode("Name", &Name("Second".to_string()))],
        ),
        make_record(
            g_singleton,
            None,
            vec![encode(
                "PersistAcrossScenes",
                &PersistAcrossScenes::unique(),
            )],
        ),
        make_record(
            g_singleton,
            None,
            vec![encode(
                "PersistAcrossScenes",
                &PersistAcrossScenes::unique(),
            )],
        ),
    ];

    let mut world = World::new();
    let mut am = AssetManager::new();
    let report = spawn_scene_records_scoped_with_binder(
        SceneHandle(2),
        records,
        &mut am,
        &mut world,
        |_, _, _, _| {},
    );

    assert_eq!(report.spawned_entities.len(), 4);
    assert_eq!(report.remapped_guids, 1);
    assert_eq!(report.skipped_persistent_duplicates, 1);

    let first = report.spawned_entities[0];
    let child = report.spawned_entities[1];
    let second = report.spawned_entities[2];
    assert_eq!(world.get_copied::<EntityGuid>(first).expect("first"), g_dup);
    assert_ne!(
        world.get_copied::<EntityGuid>(second).expect("second"),
        g_dup
    );
    assert_eq!(
        world.get_copied::<Parent>(child).expect("child parent").0,
        first
    );
}

#[test]
fn test_invalid_scene_handle_and_non_persistent_parent_of_persistent_child() {
    let g_parent = EntityGuid::from_raw(2001);
    let g_persist = EntityGuid::from_raw(2002);
    let records = vec![
        make_record(g_parent, None, vec![]),
        make_record(
            g_persist,
            Some(g_parent),
            vec![encode(
                "PersistAcrossScenes",
                &PersistAcrossScenes::unique(),
            )],
        ),
    ];

    let mut world = World::new();
    let mut am = AssetManager::new();

    let invalid_report = spawn_scene_records_scoped_with_binder(
        SceneHandle::INVALID,
        records.clone(),
        &mut am,
        &mut world,
        |_, _, _, _| {},
    );
    assert!(invalid_report.spawned_entities.is_empty());
    assert_eq!(invalid_report.remapped_guids, 0);
    assert_eq!(invalid_report.skipped_persistent_duplicates, 0);

    let report = spawn_scene_records_scoped_with_binder(
        SceneHandle(2),
        records,
        &mut am,
        &mut world,
        |_, _, _, _| {},
    );
    assert_eq!(report.spawned_entities.len(), 2);
    let parent = report.spawned_entities[0];
    let persist = report.spawned_entities[1];
    assert!(!world.has::<Parent>(persist));
    assert_eq!(
        world
            .get_copied::<SceneMembership>(parent)
            .expect("p")
            .scene,
        SceneHandle(2)
    );
    assert_eq!(
        world
            .get_copied::<SceneMembership>(persist)
            .expect("c")
            .scene,
        SceneHandle::PERSISTENT
    );
}

#[test]
fn test_set_persist_false_atomic_fallback_guard_and_clears_nested_marker() {
    let mut world = World::new();
    let s2 = SceneHandle(2);
    let root = world.spawn((
        EntityGuid::from_raw(3001),
        PersistAcrossScenes::unique(),
        SceneMembership::new(SceneHandle::PERSISTENT),
    ));
    let nested = world.spawn((
        EntityGuid::from_raw(3002),
        PersistAcrossScenes::unique(),
        SceneMembership::new(SceneHandle::PERSISTENT),
    ));
    test_link_parent_child(&mut world, nested, root);

    // Invalid fallback scene must leave both markers and memberships untouched.
    assert_eq!(
        set_persist_across_scenes_subtree(
            &mut world,
            root,
            false,
            PersistPolicy::UniqueBySourceGuid,
            SceneHandle::INVALID,
        ),
        0
    );
    assert!(world.has::<PersistAcrossScenes>(root));
    assert!(world.has::<PersistAcrossScenes>(nested));
    assert_eq!(
        world.get_copied::<SceneMembership>(root).expect("r").scene,
        SceneHandle::PERSISTENT
    );

    // Valid fallback scene clears PersistAcrossScenes from the entire subtree.
    assert_eq!(
        set_persist_across_scenes_subtree(
            &mut world,
            root,
            false,
            PersistPolicy::UniqueBySourceGuid,
            s2,
        ),
        2
    );
    assert!(!world.has::<PersistAcrossScenes>(root));
    assert!(!world.has::<PersistAcrossScenes>(nested));
    assert_eq!(
        world.get_copied::<SceneMembership>(root).expect("r").scene,
        s2
    );
    assert_eq!(
        world
            .get_copied::<SceneMembership>(nested)
            .expect("n")
            .scene,
        s2
    );
}

#[test]
fn test_despawn_marks_joint_broken_and_clears_all_dangling_component_guids() {
    let mut world = World::new();
    let mut am = AssetManager::new();
    let s2 = SceneHandle(2);
    let s3 = SceneHandle(3);

    let g_dead = EntityGuid::from_raw(4001);
    let g_live = EntityGuid::from_raw(4002);
    let _dead = world.spawn((g_dead, SceneMembership::new(s2)));
    let _live = world.spawn((g_live, SceneMembership::new(s3)));

    let mut link = UiPrefabInstanceLink::new(AssetGuid::from_raw(9));
    link.slot_bindings.push(("dead_slot".to_string(), g_dead));
    link.slot_bindings.push(("live_slot".to_string(), g_live));

    let survivor = world.spawn((
        EntityGuid::from_raw(4003),
        SceneMembership::new(s3),
        Joint2D {
            connected_entity: Some(g_dead),
            broken: false,
            ..Default::default()
        },
        LineRenderer {
            material_source: Some(g_dead),
            reflection_probe_mode: LineReflectionProbeMode::Single(g_dead),
            ..Default::default()
        },
        UiCanvas {
            render_mode: UiCanvasRenderMode::ScreenSpaceCamera {
                camera_entity: Some(g_dead),
                plane_distance: 3.0,
            },
            ..Default::default()
        },
        UiWorldAnchor {
            target_entity: Some(g_dead),
            ..Default::default()
        },
        UiToggleGroup {
            active_option: Some(g_dead),
            ..Default::default()
        },
        UiRadioOption {
            group_guid: Some(g_dead),
            ..Default::default()
        },
        link,
    ));

    let despawned = despawn_scene_entities(&mut world, &mut am, SceneDespawnTarget::Scene(s2));
    assert_eq!(despawned.len(), 1);

    let j = world.get_cloned::<Joint2D>(survivor).expect("joint");
    assert_eq!(j.connected_entity, None);
    assert!(j.broken);

    let line = world.get_cloned::<LineRenderer>(survivor).expect("line");
    assert_eq!(line.material_source, None);
    assert_eq!(
        line.reflection_probe_mode,
        LineReflectionProbeMode::BlendProbes
    );

    let canvas = world.get_cloned::<UiCanvas>(survivor).expect("canvas");
    assert_eq!(
        canvas.render_mode,
        UiCanvasRenderMode::ScreenSpaceCamera {
            camera_entity: None,
            plane_distance: 3.0,
        }
    );
    assert_eq!(
        world
            .get_copied::<UiWorldAnchor>(survivor)
            .expect("anchor")
            .target_entity,
        None
    );
    assert_eq!(
        world
            .get_cloned::<UiToggleGroup>(survivor)
            .expect("toggle")
            .active_option,
        None
    );
    assert_eq!(
        world
            .get_cloned::<UiRadioOption>(survivor)
            .expect("radio")
            .group_guid,
        None
    );
    let link_after = world
        .get_cloned::<UiPrefabInstanceLink>(survivor)
        .expect("link");
    assert_eq!(
        link_after.slot_bindings,
        vec![("live_slot".to_string(), g_live)]
    );
}

#[test]
fn test_hierarchy_depth_limit_stops_safely_without_panic() {
    let mut world = World::new();
    let s2 = SceneHandle(2);
    let s3 = SceneHandle(3);

    let root = world.spawn((EntityGuid::from_raw(5000), SceneMembership::new(s2)));
    let mut prev = root;
    for i in 1..=66u128 {
        let node = world.spawn((EntityGuid::from_raw(5000 + i), SceneMembership::new(s2)));
        test_link_parent_child(&mut world, node, prev);
        prev = node;
    }

    let moved = move_entity_subtree_to_scene(&mut world, root, s3);
    assert_eq!(moved, MAX_SCENE_HIERARCHY_DEPTH + 1);
    assert_eq!(
        world
            .get_copied::<SceneMembership>(root)
            .expect("root")
            .scene,
        s3
    );
    // Deepest leaf (depth 66 > MAX_SCENE_HIERARCHY_DEPTH) remains untouched at s2.
    assert_eq!(
        world
            .get_copied::<SceneMembership>(prev)
            .expect("leaf")
            .scene,
        s2
    );
}
