// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic stress, measurable budget, and leak-parity tests for multi-scene runtime
//! transitions (`500`-entity 2D Single, `1,000`-entity 3D Async with upload/PSO budgets,
//! `50` consecutive `A <-> B` round-trips, and `SessionStore` no-op early exit).

use super::executor::{SceneFlushHooks, flush_scene_transitions_headless};
use super::manager::{InitialActiveWorldDesc, SceneRuntimeManager};
use super::session_store::{SessionStore, SessionValue};
use super::tests::{RecordingHooks, build_world_bytes, make_persistent_record};
use super::types::{SceneCommand, SceneLifecycleEvent, SceneOpState};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, PersistAcrossScenes, PersistPolicy, Position, SceneEnvironmentSettings,
    SceneHandle, SceneLoadMode, SceneMembership, SpriteRenderer,
};
use ae_renderer::asset::AssetManager;
use ae_scene::StagedGpuUploadQueue;
use ae_world::{
    AssetKind, ComponentRecord, EntityRecord, PakBuilder, PakCodec, PakMemoryVfsProvider,
    ProjectSceneManifest, SceneAssetBinding, SceneManifestEntry, SceneTarget, VfsProvider,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn wait_until_idle<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while manager.has_pending_work() {
        let _ = flush_scene_transitions_headless(manager, world, assets, hooks);
        assert!(Instant::now() < deadline, "scene transition timed out");
        std::thread::yield_now();
    }
}

fn make_textured_2d_records(
    base_guid: u128,
    count: usize,
    shared_textures: usize,
) -> Vec<EntityRecord> {
    let mut records = Vec::with_capacity(count + 1);
    records.push(make_persistent_record(
        9000,
        PersistPolicy::UniqueBySourceGuid,
    ));
    for i in 0..count {
        let mut rec = EntityRecord::new(EntityGuid::from_raw(base_guid + i as u128), None);
        rec.components.push(
            ComponentRecord::from_value(
                "Position",
                1,
                &Position {
                    x: i as f32,
                    y: 0.0,
                    z: 0.0,
                },
            )
            .expect("pos"),
        );
        rec.components.push(
            ComponentRecord::from_value("SpriteRenderer", 2, &SpriteRenderer::default())
                .expect("sprite"),
        );
        rec.components.push(
            ComponentRecord::from_value(
                ae_world::SCENE_ASSET_BINDING_TYPE,
                ae_world::SCENE_ASSET_BINDING_SCHEMA_VERSION,
                &SceneAssetBinding {
                    sprite_path: Some(format!(
                        "Content/Textures/shared_{:02}.png",
                        i % shared_textures.max(1)
                    )),
                    ..Default::default()
                },
            )
            .expect("binding"),
        );
        records.push(rec);
    }
    records
}

fn make_3d_records(base_guid: u128, count: usize) -> Vec<EntityRecord> {
    let mut records = Vec::with_capacity(count);
    for i in 0..count {
        let mut rec = EntityRecord::new(EntityGuid::from_raw(base_guid + i as u128), None);
        rec.components.push(
            ComponentRecord::from_value(
                "Position",
                1,
                &Position {
                    x: (i % 40) as f32,
                    y: 0.0,
                    z: (i / 40) as f32,
                },
            )
            .expect("pos"),
        );
        records.push(rec);
    }
    records
}

fn make_stress_vfs(
    ep_a_bytes: Vec<u8>,
    ep_b_bytes: Vec<u8>,
    ep_3d_bytes: Vec<u8>,
) -> (Arc<dyn VfsProvider>, ProjectSceneManifest) {
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Worlds/StressA.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        ep_a_bytes,
    );
    builder.add_asset(
        "Worlds/StressB.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        ep_b_bytes,
    );
    builder.add_asset(
        "Worlds/Stress3D.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        ep_3d_bytes,
    );
    let pak_bytes = builder.build_to_vec().expect("build stress pak");
    let vfs: Arc<dyn VfsProvider> =
        Arc::new(PakMemoryVfsProvider::from_bytes(pak_bytes).expect("mount pak"));
    let manifest = ProjectSceneManifest {
        entry_scene: "Worlds/StressA.aeworld".to_string(),
        transition_scene: None,
        scenes: vec![
            SceneManifestEntry {
                name: "StressA".to_string(),
                path: "Worlds/StressA.aeworld".to_string(),
                build_index: 0,
                preload_group: None,
                is_2d_hint: Some(true),
            },
            SceneManifestEntry {
                name: "StressB".to_string(),
                path: "Worlds/StressB.aeworld".to_string(),
                build_index: 1,
                preload_group: None,
                is_2d_hint: Some(true),
            },
            SceneManifestEntry {
                name: "Stress3D".to_string(),
                path: "Worlds/Stress3D.aeworld".to_string(),
                build_index: 2,
                preload_group: None,
                is_2d_hint: Some(false),
            },
        ],
    };
    (vfs, manifest)
}

fn init_stress_manager(
    vfs: Arc<dyn VfsProvider>,
    manifest: ProjectSceneManifest,
    world: &mut World,
    with_persistent_gm: bool,
) -> SceneRuntimeManager {
    let mut manager = SceneRuntimeManager::new();
    let _handle = manager
        .init_from_active_world(InitialActiveWorldDesc {
            vfs: Some(vfs),
            manifest: Some(manifest),
            world_path: "Worlds/StressA.aeworld",
            world_guid: EntityGuid::from_raw(1),
            is_2d: true,
            cell_size: 128.0,
            is_partitioned: false,
            entity_count: usize::from(with_persistent_gm),
            environment: SceneEnvironmentSettings::default(),
        })
        .expect("init active world");
    if with_persistent_gm {
        world.spawn((
            EntityGuid::from_raw(9000),
            PersistAcrossScenes {
                policy: PersistPolicy::UniqueBySourceGuid,
                source_guid: Some(EntityGuid::from_raw(9000)),
            },
            SceneMembership::new(SceneHandle::PERSISTENT),
        ));
    }
    manager
}

#[test]
fn test_2d_single_transition_500_entities_50_shared_textures_budget() {
    let ep_a = build_world_bytes(1, true, make_textured_2d_records(10_000, 500, 50));
    let ep_b = build_world_bytes(2, true, make_textured_2d_records(20_000, 500, 50));
    let ep_3d = build_world_bytes(3, false, Vec::new());
    let (vfs, manifest) = make_stress_vfs(ep_a, ep_b, ep_3d);

    let mut world = World::new();
    let mut manager = init_stress_manager(vfs, manifest, &mut world, true);
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();

    // Seed initial 500 scene entities so teardown matches the budget scenario.
    let op_seed = manager.allocate_op_id().expect("op_seed");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_seed,
        target: SceneTarget::ByName("StressA".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    wait_until_idle(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(world.len(), 501);

    let op = manager.allocate_op_id().expect("op");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op,
        target: SceneTarget::ByName("StressB".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    let t0 = Instant::now();
    wait_until_idle(&mut manager, &mut world, &mut assets, &mut hooks);
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    log::info!("[bench] 2D Single 500 entities (50 shared textures): {elapsed_ms:.3} ms");

    assert_eq!(
        manager.op_record(op).map(|r| r.state),
        Some(SceneOpState::Completed)
    );
    assert_eq!(world.len(), 501);
    let gm_count = world
        .iter()
        .filter(|er| er.has::<PersistAcrossScenes>())
        .count();
    assert_eq!(gm_count, 1, "UniqueBySourceGuid must preserve singleton");
    assert_eq!(assets.active_preload_count(), 0);
    #[cfg(not(debug_assertions))]
    assert!(
        elapsed_ms <= 8.0,
        "2D 500-entity transition exceeded 8.0 ms release budget: {elapsed_ms:.3} ms"
    );
}

#[test]
fn test_3d_async_transition_1000_entities_frame_budget_and_pipeline_slice() {
    let ep_a = build_world_bytes(1, true, make_textured_2d_records(10_000, 10, 2));
    let ep_b = build_world_bytes(2, true, Vec::new());
    let ep_3d = build_world_bytes(3, false, make_3d_records(30_000, 1_000));
    let (vfs, manifest) = make_stress_vfs(ep_a, ep_b, ep_3d);

    let mut world = World::new();
    let mut manager = init_stress_manager(vfs, manifest, &mut world, false);
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();

    // Verify 1 pipeline/frame budget invariant on StagedGpuUploadQueue directly.
    let mut payload = ae_assets::DecodedScenePayload {
        world_guid: EntityGuid::from_raw(3),
        is_2d: false,
        cell_size: 128.0,
        is_partitioned: false,
        available_cells: std::collections::HashSet::new(),
        environment: SceneEnvironmentSettings::default(),
        entities: Vec::new(),
        reused_models: Vec::new(),
        reused_textures: Vec::new(),
        reused_shaders: Vec::new(),
        decoded_models: Vec::new(),
        decoded_textures: Vec::new(),
        decoded_shaders: (0..3)
            .map(|i| ae_assets::DecodedVfsShader {
                virtual_path: format!("Content/Shaders/s_{i}.wgsl"),
                clean_key: std::path::PathBuf::from(format!("Content/Shaders/s_{i}.wgsl")),
                source: String::new(),
            })
            .collect(),
        failed_assets: Vec::new(),
    };
    let mut q = StagedGpuUploadQueue::from_payload(&mut payload, 4.0, 1);
    assert_eq!(q.remaining_count(), 3);
    let r1 = q.step_with(|_| Ok(()), |_| Ok(()), |_| Ok(()));
    assert_eq!(
        r1.uploaded_shaders, 1,
        "must execute at most 1 pipeline per frame"
    );
    assert_eq!(q.remaining_count(), 2);
    let r2 = q.step_with(|_| Ok(()), |_| Ok(()), |_| Ok(()));
    assert_eq!(r2.uploaded_shaders, 1);
    assert_eq!(q.remaining_count(), 1);
    let r3 = q.step_with(|_| Ok(()), |_| Ok(()), |_| Ok(()));
    assert_eq!(r3.uploaded_shaders, 1);
    assert!(q.is_complete());

    let op = manager.allocate_op_id().expect("op");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op,
        target: SceneTarget::ByName("Stress3D".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: true,
        allow_activation: false,
        use_transition_scene: false,
    });
    let mut max_poll_ms = 0.0_f64;
    for _ in 0..500 {
        let t0 = Instant::now();
        let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
        max_poll_ms = max_poll_ms.max(t0.elapsed().as_secs_f64() * 1000.0);
        if manager.op_record(op).map(|r| r.state) == Some(SceneOpState::ReadyToActivate) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    log::info!("[bench] 3D Async 1000 entities max loading-screen poll: {max_poll_ms:.3} ms");
    assert_eq!(
        manager.op_record(op).map(|r| r.state),
        Some(SceneOpState::ReadyToActivate)
    );
    #[cfg(not(debug_assertions))]
    assert!(
        max_poll_ms <= 5.0,
        "3D async loading poll exceeded 5.0 ms/frame release budget: {max_poll_ms:.3} ms"
    );

    manager.enqueue_command(SceneCommand::SetAllowActivation {
        op_id: op,
        allow: true,
    });
    wait_until_idle(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(world.len(), 1_000);
    assert_eq!(assets.active_preload_count(), 0);
}

#[derive(Default)]
struct LeakTrackingHooks {
    alive_script_count: usize,
}

impl SceneFlushHooks for LeakTrackingHooks {
    fn on_event(
        &mut self,
        _manager: &mut SceneRuntimeManager,
        _world: &mut World,
        event: SceneLifecycleEvent,
    ) {
        match event {
            SceneLifecycleEvent::Destroy { entities } => {
                self.alive_script_count = self.alive_script_count.saturating_sub(entities.len());
            }
            SceneLifecycleEvent::Awake { entities } => {
                self.alive_script_count += entities.len();
            }
            _ => {}
        }
    }

    fn prune_subsystems(&mut self, _world: &World, _despawned: &[Entity]) {}
    fn sync_dimension(&mut self, _is_2d: bool, _cell_size: f32) {}
    fn apply_environment(&mut self, _env: &SceneEnvironmentSettings) {}
    fn apply_gravity(&mut self, _env: &SceneEnvironmentSettings) {}
    fn bind_camera(&mut self, _world: &World) -> bool {
        true
    }
    fn step_upload_queue(
        &mut self,
        _queue: &mut StagedGpuUploadQueue,
        _assets: &mut AssetManager,
    ) -> bool {
        true
    }
    fn bind_entity_asset(
        &mut self,
        _world: &mut World,
        _assets: &mut AssetManager,
        _entity: Entity,
        _binding: &SceneAssetBinding,
    ) {
    }
}

#[test]
fn test_50_consecutive_single_transitions_zero_leaks() {
    let ep_a = build_world_bytes(1, true, make_textured_2d_records(10_000, 20, 5));
    let ep_b = build_world_bytes(2, true, make_textured_2d_records(20_000, 20, 5));
    let ep_3d = build_world_bytes(3, false, Vec::new());
    let (vfs, manifest) = make_stress_vfs(ep_a, ep_b, ep_3d);

    let mut world = World::new();
    let mut manager = init_stress_manager(vfs, manifest, &mut world, true);
    let mut assets = AssetManager::new();
    let mut hooks = LeakTrackingHooks::default();

    let warm = manager.allocate_op_id().expect("warm");
    manager.enqueue_command(SceneCommand::Load {
        op_id: warm,
        target: SceneTarget::ByName("StressA".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    wait_until_idle(&mut manager, &mut world, &mut assets, &mut hooks);
    let baseline_entities = world.len();
    let baseline_scripts = hooks.alive_script_count;

    for cycle in 0..50 {
        for target_name in ["StressB", "StressA"] {
            let op = manager.allocate_op_id().expect("op");
            manager.enqueue_command(SceneCommand::Load {
                op_id: op,
                target: SceneTarget::ByName(target_name.to_string()),
                mode: SceneLoadMode::Single,
                async_preload: false,
                allow_activation: true,
                use_transition_scene: false,
            });
            wait_until_idle(&mut manager, &mut world, &mut assets, &mut hooks);
            assert_eq!(
                manager.op_record(op).map(|r| r.state),
                Some(SceneOpState::Completed),
                "cycle {cycle} -> {target_name} failed"
            );
        }
    }

    assert_eq!(
        world.len(),
        baseline_entities,
        "entity leak across 50 A<->B cycles"
    );
    assert_eq!(
        world
            .iter()
            .filter(|er| er.has::<PersistAcrossScenes>())
            .count(),
        1,
        "singleton GameManager count must stay exactly 1"
    );
    assert_eq!(
        hooks.alive_script_count, baseline_scripts,
        "script instance leak across 50 A<->B cycles"
    );
    assert_eq!(assets.active_preload_count(), 0);
    assert!(
        manager.read_snapshot().ops.len() <= ae_scripting::MAX_TRACKED_SCENE_OPS,
        "tracked scene ops must remain bounded"
    );
}

#[test]
fn test_session_store_latency_and_noop_early_exit() {
    let mut store = SessionStore::new();
    let t_write = Instant::now();
    for i in 0..512_i64 {
        store
            .set(format!("k_{i}"), SessionValue::Int(i))
            .expect("set within quota");
    }
    let write_ms = t_write.elapsed().as_secs_f64() * 1000.0;
    let t_read = Instant::now();
    for i in 0..512_i64 {
        assert_eq!(store.get(&format!("k_{i}")), Some(&SessionValue::Int(i)));
    }
    let read_ms = t_read.elapsed().as_secs_f64() * 1000.0;
    log::info!("[bench] SessionStore 512 writes={write_ms:.3} ms, 512 reads={read_ms:.3} ms");
    assert!(store.remove("k_255").is_some());
    assert_eq!(store.get("k_255"), None);

    let mut world = World::new();
    let mut manager = SceneRuntimeManager::new();
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();
    assert!(!manager.has_pending_work());
    let t_noop = Instant::now();
    let report =
        flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    let noop_us = t_noop.elapsed().as_secs_f64() * 1_000_000.0;
    log::info!("[bench] flush_scene_transitions no-op early exit: {noop_us:.2} us");
    assert_eq!(report.scenes_activated, 0);
    assert_eq!(report.scenes_unloaded, 0);
    assert_eq!(report.entities_spawned, 0);
    assert_eq!(report.entities_despawned, 0);
    assert!(hooks.events.is_empty());
    // Real ScriptManager prune check: empty world with no pending scripts returns 0 cleanly.
    let mut script_mgr = ae_scripting::ScriptManager::new();
    assert_eq!(script_mgr.prune_despawned_entities(&world), 0);
}
