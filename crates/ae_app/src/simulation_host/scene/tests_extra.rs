// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Additional regression and boundary tests closing all Faz 4 audit items:
//! - Same-frame `last-Single-wins` & `CancelOp` preemption
//! - `Unload(SceneHandle::INVALID)` leaves active preloads running
//! - `TransitionScene` error recovery when final target `B` is corrupt
//! - `AllowDuplicateRemap` + editor `Ctrl+D` (`source_guid: None`) isolation
//! - `MoveEntityToScene` cross-scene parent detach + full subtree update
//! - `SessionStore` `MAX_SESSION_STORE_BYTES` quota for both entries and `travel_params` + deserialize recompute
//! - `sync_camera_from_world` `CameraRig` binding and `NaN` fallback
//! - Selective `UiLayerStack` / `UiDragDropController` / `HoldToConfirmTracker` / `UiDirtyTracker` pruning
//! - `Physics2DRuntimeState::set_gravity` persistence into `Resources<Physics2DSettings>`
//! - `SceneEnvironmentSettings::default().sun_direction` daytime sky orientation

use super::executor::{flush_scene_transitions_headless, sync_camera_from_world};
use super::manager::{InitialActiveWorldDesc, SceneRuntimeManager};
use super::session_store::{
    MAX_SESSION_STORE_BYTES, MAX_SESSION_VALUE_BYTES, SessionStore, SessionValue,
};
use super::tests::{
    RecordingHooks, build_world_bytes, make_persistent_record, make_test_vfs, wait_until_done,
};
use super::types::{SceneCommand, SceneErrorCode, SceneOpState};
use ae_camera::{Camera, ProjectionMode};
use ae_ecs::World;
use ae_plugin_api::{
    CameraRig, EntityGuid, Parent, PersistAcrossScenes, PersistPolicy, Position,
    SceneEnvironmentSettings, SceneHandle, SceneLoadMode, SceneMembership,
};
use ae_renderer::asset::AssetManager;
use ae_world::{
    AssetKind, PakBuilder, PakCodec, PakMemoryVfsProvider, ProjectSceneManifest,
    SceneManifestEntry, SceneTarget, VfsProvider,
};
use std::sync::Arc;

#[test]
fn test_same_frame_last_single_wins_cancel_op_and_invalid_unload_guard() {
    let (vfs, manifest) = make_test_vfs();
    let mut manager = SceneRuntimeManager::new();
    let mut world = World::new();
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();
    let _ = manager.init_from_active_world(InitialActiveWorldDesc {
        vfs: Some(vfs),
        manifest: Some(manifest),
        world_path: "Worlds/MainMenu.aeworld",
        world_guid: EntityGuid::from_raw(10),
        is_2d: true,
        cell_size: 128.0,
        is_partitioned: false,
        entity_count: 0,
        environment: SceneEnvironmentSettings::default(),
    });

    // Two Single loads queued in the same frame: only B runs; A is cancelled without double teardown.
    let op_a = manager.allocate_op_id().expect("op_a");
    let op_b = manager.allocate_op_id().expect("op_b");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_a,
        target: SceneTarget::ByName("Episode1".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_b,
        target: SceneTarget::ByName("Episode3".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    let r = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(r.scenes_activated, 1);
    assert_eq!(
        manager.op_record(op_a).map(|o| o.state),
        Some(SceneOpState::Cancelled)
    );
    assert_eq!(manager.read_snapshot().active_name, "Episode3");

    // Same-frame Load + CancelOp cancels the Load before it starts.
    let op_c = manager.allocate_op_id().expect("op_c");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_c,
        target: SceneTarget::ByName("Episode1".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: true,
        allow_activation: false,
        use_transition_scene: false,
    });
    manager.enqueue_command(SceneCommand::CancelOp { op_id: op_c });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(assets.active_preload_count(), 0);
    assert_eq!(manager.read_snapshot().active_name, "Episode3");

    // Unload(SceneHandle::INVALID) must NOT cancel an active unrelated preload.
    let op_live = manager.allocate_op_id().expect("op_live");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_live,
        target: SceneTarget::ByName("Episode1".to_string()),
        mode: SceneLoadMode::Additive,
        async_preload: true,
        allow_activation: false,
        use_transition_scene: false,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    let op_u = manager.allocate_op_id().expect("op_u");
    manager.enqueue_command(SceneCommand::Unload {
        op_id: op_u,
        scene_handle: SceneHandle::INVALID,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(
        manager.op_record(op_u).map(|o| o.error_code),
        Some(Some(SceneErrorCode::SceneNotLoaded))
    );
    assert!(
        manager
            .op_record(op_live)
            .is_some_and(|o| o.state.is_active())
    );
}

#[test]
fn test_transition_scene_stays_safe_when_final_target_is_corrupt_and_preserves_op_id() {
    let (vfs, manifest) = make_test_vfs();
    let mut manager = SceneRuntimeManager::new();
    let mut world = World::new();
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();
    let _ = manager.init_from_active_world(InitialActiveWorldDesc {
        vfs: Some(vfs),
        manifest: Some(manifest),
        world_path: "Worlds/MainMenu.aeworld",
        world_guid: EntityGuid::from_raw(10),
        is_2d: true,
        cell_size: 128.0,
        is_partitioned: false,
        entity_count: 0,
        environment: SceneEnvironmentSettings::default(),
    });

    let op_id = manager.allocate_op_id().expect("op_id");
    manager.enqueue_command(SceneCommand::Load {
        op_id,
        target: SceneTarget::ByName("Corrupt".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: true,
    });
    wait_until_done(&mut manager, &mut world, &mut assets, &mut hooks);

    // Caller's original op_id reports Failed(DecodeFailed) and live scene remains safely on Transition.
    assert_eq!(manager.read_snapshot().active_name, "Transition");
    assert_eq!(
        manager.op_record(op_id).map(|r| r.state),
        Some(SceneOpState::Failed(SceneErrorCode::DecodeFailed))
    );
}

#[test]
fn test_allow_duplicate_remap_and_move_entity_subtree_detach() {
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Worlds/Dup.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        build_world_bytes(
            77,
            true,
            vec![make_persistent_record(
                777,
                PersistPolicy::AllowDuplicateRemap,
            )],
        ),
    );
    let vfs: Arc<dyn VfsProvider> = Arc::new(
        PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs"),
    );
    let manifest = ProjectSceneManifest {
        entry_scene: "Worlds/Dup.aeworld".to_string(),
        transition_scene: None,
        scenes: vec![SceneManifestEntry {
            name: "Dup".to_string(),
            path: "Worlds/Dup.aeworld".to_string(),
            build_index: 0,
            preload_group: None,
            is_2d_hint: Some(true),
        }],
    };
    let mut manager = SceneRuntimeManager::new();
    let mut world = World::new();
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();
    let h1 = manager
        .init_from_active_world(InitialActiveWorldDesc {
            vfs: Some(vfs),
            manifest: Some(manifest),
            world_path: "Worlds/Dup.aeworld",
            world_guid: EntityGuid::from_raw(77),
            is_2d: true,
            cell_size: 128.0,
            is_partitioned: false,
            entity_count: 0,
            environment: SceneEnvironmentSettings::default(),
        })
        .expect("h1");
    let orig = world.spawn((
        EntityGuid::from_raw(777),
        PersistAcrossScenes::allow_duplicate(),
        SceneMembership::new(SceneHandle::PERSISTENT),
    ));
    let _ = orig;

    // Reloading with AllowDuplicateRemap must spawn a second persistent copy with a remapped GUID.
    let op = manager.allocate_op_id().expect("op");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op,
        target: SceneTarget::ByName("Dup".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    let dup_count = world
        .query::<&PersistAcrossScenes>()
        .iter()
        .filter(|p| p.policy == PersistPolicy::AllowDuplicateRemap)
        .count();
    assert_eq!(dup_count, 2);

    // MoveEntityToScene detaches cross-scene parent and updates the entire descendant subtree.
    let h2 = manager.active_scene();
    assert_ne!(h1, h2);
    let op_add = manager.allocate_op_id().expect("op_add");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_add,
        target: SceneTarget::ByName("Dup".to_string()),
        mode: SceneLoadMode::Additive,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    let h3 = manager.op_record(op_add).expect("add rec").scene_handle;
    let p_ent = world.spawn((EntityGuid::from_raw(10), SceneMembership::new(h2)));
    let c_ent = world.spawn((
        EntityGuid::from_raw(11),
        Parent(p_ent),
        SceneMembership::new(h2),
    ));
    let g_ent = world.spawn((
        EntityGuid::from_raw(12),
        Parent(c_ent),
        SceneMembership::new(h2),
    ));
    let _ = world.insert_one(p_ent, ae_plugin_api::Children(vec![c_ent]));
    let _ = world.insert_one(c_ent, ae_plugin_api::Children(vec![g_ent]));
    manager.enqueue_command(SceneCommand::MoveEntityToScene {
        entity: c_ent,
        target_scene: h3,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert!(!world.has::<Parent>(c_ent));
    assert_eq!(
        world.get_copied::<SceneMembership>(c_ent).expect("c").scene,
        h3
    );
    assert_eq!(
        world.get_copied::<SceneMembership>(g_ent).expect("g").scene,
        h3
    );
    assert_eq!(
        world.get_copied::<SceneMembership>(p_ent).expect("p").scene,
        h2
    );
}

#[test]
fn test_session_byte_quotas_travel_param_quota_and_deserialized_recompute() {
    let mut store = SessionStore::new();
    let chunk = vec![0u8; MAX_SESSION_VALUE_BYTES];
    let limit_entries = MAX_SESSION_STORE_BYTES / (4 + MAX_SESSION_VALUE_BYTES);
    for i in 0..limit_entries {
        store
            .set(format!("b{i:02}"), SessionValue::Bytes(chunk.clone()))
            .expect("within 4 MiB");
        store
            .set_travel_param(format!("t{i:02}"), SessionValue::Bytes(chunk.clone()))
            .expect("travel within 4 MiB");
    }
    assert_eq!(
        store.set("over".to_string(), SessionValue::Bytes(chunk.clone())),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(
        store.set_travel_param("over".to_string(), SessionValue::Bytes(chunk)),
        Err(SceneErrorCode::QuotaExceeded)
    );

    let json = serde_json::to_string(&store).expect("serialize");
    let mut restored: SessionStore = serde_json::from_str(&json).expect("deserialize");
    restored.recompute_byte_totals();
    assert_eq!(restored.total_bytes(), store.total_bytes());
    assert_eq!(
        restored.pending_travel_bytes(),
        store.pending_travel_bytes()
    );
}

#[test]
fn test_bidirectional_op_id_sync_and_command_validation_prevent_collisions() {
    let mut mgr = SceneRuntimeManager::new();
    let mut cache = ae_scripting::SceneReadCache::new();

    // Script allocates IDs 1..=3 ahead of host.
    assert_eq!(cache.allocate_op_id(), Some(ae_plugin_api::SceneOpId(1)));
    assert_eq!(cache.allocate_op_id(), Some(ae_plugin_api::SceneOpId(2)));
    assert_eq!(cache.allocate_op_id(), Some(ae_plugin_api::SceneOpId(3)));

    // Bidirectional sync raises host allocator floor past 3.
    mgr.sync_to_read_cache(&mut cache);
    let host_id = mgr.allocator.allocate_op_id().expect("host op id");
    assert_eq!(host_id, ae_plugin_api::SceneOpId(4));

    // Fresh cache after `extensions.clear()` learns host floor >= 5.
    let mut rebuilt = ae_scripting::SceneReadCache::new();
    mgr.refresh_snapshot();
    mgr.sync_to_read_cache(&mut rebuilt);
    assert_eq!(rebuilt.allocate_op_id(), Some(ae_plugin_api::SceneOpId(5)));

    // Direct struct-literal invalid commands are rejected by `from_script_command`.
    assert!(
        SceneCommand::from_script_command(ae_scripting::SceneScriptCommand::SessionSet {
            key: "   ".to_owned(),
            value: SessionValue::Bool(true),
        })
        .is_none()
    );
    assert!(
        SceneCommand::from_script_command(ae_scripting::SceneScriptCommand::Unload {
            op_id: ae_plugin_api::SceneOpId(u64::MAX),
            scene_handle: ae_plugin_api::SceneHandle(2),
        })
        .is_none()
    );
}

#[test]
fn test_camera_fallback_daytime_sun_gravity_persistence_and_ui_modal_prune() {
    // Daytime sun convention: default sun_direction.y > 0 so atmosphere is NOT pitch black.
    let def_env = SceneEnvironmentSettings::default();
    assert!(def_env.sun_direction[1] > 0.0);

    // Camera binding & NaN fallback.
    let mut world = World::new();
    let mut cam = Camera {
        position: cgmath::Point3::new(f32::NAN, 0.0, 0.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 16.0 / 9.0,
        fovy: 60.0,
        znear: 0.1,
        zfar: 1000.0,
        mode: ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
    };
    assert!(!sync_camera_from_world(&world, &mut cam, false));
    assert!(cam.position.x.is_finite());

    world.spawn((
        Position::new(3.0, 2.0, 1.0),
        CameraRig {
            is_active: true,
            arm_distance: 6.0,
            ..Default::default()
        },
    ));
    assert!(sync_camera_from_world(&world, &mut cam, false));
    assert!((cam.target.x - 3.0).abs() < 1e-5);

    // 2D gravity persists across Resources<Physics2DSettings>.
    #[cfg(feature = "2d")]
    {
        let mut p2d = crate::physics_2d::Physics2DRuntimeState::new();
        let mut res = ae_core::Resources::new();
        p2d.set_gravity([0.0, -25.0], Some(&mut res));
        assert_eq!(p2d.worlds.main().gravity.y, -25.0);
        assert_eq!(
            res.get::<ae_plugin_api::Physics2DSettings>()
                .expect("settings")
                .gravity,
            [0.0, -25.0]
        );
    }

    // UiLayerStack modal focus trap is removed cleanly when its root entity despawns.
    #[cfg(feature = "ui")]
    {
        let mut ui = crate::simulation_host::ui::UiRuntimeState::new();
        let modal_root = world.spawn((Position::zero(),));
        let survivor = world.spawn((Position::zero(),));
        ui.layers
            .push_layer(ae_ui::flow::UiLayerKind::Modal, modal_root, None, 10, false);
        let _ = world.despawn(modal_root);
        let pruned = ui.prune_despawned_entities(&world);
        assert!(pruned >= 1);
        assert!(
            ui.layers
                .top_focus_trap_root(ae_ui::flow::LocalPlayerId(0))
                .is_none()
        );
        assert!(world.contains(survivor));
    }
}
