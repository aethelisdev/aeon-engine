// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::*;

#[test]
fn test_all_builtin_components_spawn_detect_and_remove() {
    assert_eq!(
        BUILTIN_COMPONENTS.len(),
        55,
        "Built-in catalog must contain exactly 55 attachable ECS components"
    );

    for entry in BUILTIN_COMPONENTS {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn(());

        assert!(
            !(entry.has_component)(&world, entity),
            "Fresh entity must not have component '{}'",
            entry.component_name
        );

        (entry.spawn_default)(&mut world, entity);

        assert!(
            (entry.has_component)(&world, entity),
            "Component '{}' must be detected on entity after spawn_default",
            entry.component_name
        );

        assert!(
            world.has::<ae_plugin_api::TransformDirty>(entity),
            "Component '{}' must flag TransformDirty upon attachment",
            entry.component_name
        );

        let removed = (entry.remove_component)(&mut world, entity);
        assert!(
            removed,
            "Component '{}' must be successfully removed via remove_component",
            entry.component_name
        );

        assert!(
            !(entry.has_component)(&world, entity),
            "Component '{}' must no longer be present on entity after removal",
            entry.component_name
        );
    }
}

#[test]
fn test_rigidbody_and_collider_paired_spawning() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn(());

    spawn_rigidbody(&mut world, entity);
    assert!(world.has::<ae_plugin_api::RigidBody>(entity));
    assert!(world.has::<ae_plugin_api::Collider>(entity));

    let entity2 = world.spawn(());
    spawn_collider(&mut world, entity2);
    assert!(world.has::<ae_plugin_api::Collider>(entity2));
    assert!(world.has::<ae_plugin_api::RigidBody>(entity2));
}

#[test]
fn test_spawn_character_controller_and_collider_fit_bounding_box() {
    let mut world = ae_ecs::World::new();
    let ent = world.spawn((ae_plugin_api::BoundingBox {
        min: [-0.8, 0.0, -0.35],
        max: [0.8, 1.8, 0.35],
    },));

    spawn_character_controller(&mut world, ent);
    let ctrl = world
        .get_copied::<ae_plugin_api::CharacterController>(ent)
        .expect("CharacterController spawned");
    assert!((ctrl.center_y - 0.9).abs() < 1e-6);
    assert!((ctrl.height - 1.8).abs() < 1e-6);
    assert!((ctrl.radius - 0.35).abs() < 1e-6);

    spawn_collider(&mut world, ent);
    let col = world
        .get_copied::<ae_plugin_api::Collider>(ent)
        .expect("Collider spawned");
    match col.shape {
        ae_plugin_api::ColliderShape::Capsule {
            half_height,
            radius,
            center_y,
        } => {
            assert!((center_y - 0.9).abs() < 1e-6);
            assert!((radius - 0.35).abs() < 1e-6);
            assert!((half_height - 0.55).abs() < 1e-6);
        }
        _ => panic!("Expected Capsule fitted to CharacterController"),
    }
}

#[test]
fn test_find_builtin_component_lookup_and_negative_cases() {
    assert_eq!(
        find_builtin_component("RigidBody").map(|e| e.category),
        Some(BuiltinComponentCategory::Physics)
    );
    assert_eq!(
        find_builtin_component("PersistAcrossScenes").map(|e| e.dimension),
        Some(ComponentDimensionScope::Both)
    );
    assert!(find_builtin_component("").is_none());
    assert!(find_builtin_component("DoesNotExist").is_none());
}

#[test]
fn test_component_dimension_visibility_2d_vs_3d() {
    for spec in BUILTIN_COMPONENTS {
        match spec.dimension {
            ComponentDimensionScope::Only2D => {
                assert!(spec.is_visible_in_mode(true));
                assert!(!spec.is_visible_in_mode(false));
            }
            ComponentDimensionScope::Only3D => {
                assert!(!spec.is_visible_in_mode(true));
                assert!(spec.is_visible_in_mode(false));
            }
            ComponentDimensionScope::Both => {
                assert!(spec.is_visible_in_mode(true));
                assert!(spec.is_visible_in_mode(false));
            }
        }
    }
    assert!(!is_component_visible_in_2d("RigidBody"));
    assert!(!is_component_visible_in_2d("Collider"));
    assert!(!is_component_visible_in_2d("CharacterController"));
    assert!(!is_component_visible_in_2d("Light"));
    assert!(!is_component_visible_in_2d("ModelId"));
    assert!(!is_component_visible_in_2d("Shape"));
    assert!(!is_component_visible_in_2d("AnimationPlayer"));

    assert!(is_component_visible_in_2d("Collider2D"));
    assert!(is_component_visible_in_2d("RigidBody2D"));
    assert!(is_component_visible_in_2d("CharacterController2D"));
    assert!(is_component_visible_in_2d("CameraRig"));
    assert!(is_component_visible_in_2d("AudioSource"));
    assert!(is_component_visible_in_2d("PersistAcrossScenes"));
    assert!(is_component_visible_in_2d("CustomScriptComponent"));
}

#[test]
fn test_scene_registry_includes_persist_and_excludes_runtime_membership() {
    let reg = crate::scene_component_registry();
    let handler = reg
        .get_by_name("PersistAcrossScenes")
        .expect("PersistAcrossScenes must be registered in scene_component_registry");
    assert!(
        reg.get_by_name("SceneMembership").is_none(),
        "SceneMembership must remain runtime-only and never serialize into .aeworld"
    );

    let mut world = ae_ecs::World::new();
    let src = world.spawn((ae_plugin_api::PersistAcrossScenes {
        policy: ae_plugin_api::PersistPolicy::UniqueBySourceGuid,
        source_guid: Some(ae_plugin_api::EntityGuid::from_raw(0xABCD_1234)),
    },));
    let bytes = handler.capture(&world, src).expect("capture");
    let dst = world.spawn(());
    handler
        .apply_versioned(&mut world, dst, handler.schema_version(), &bytes)
        .expect("apply");
    let restored = world
        .get_copied::<ae_plugin_api::PersistAcrossScenes>(dst)
        .expect("restored");
    assert_eq!(
        restored.policy,
        ae_plugin_api::PersistPolicy::UniqueBySourceGuid
    );
    assert_eq!(restored.source_guid, None);
}
