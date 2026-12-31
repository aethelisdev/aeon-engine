// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic headless tests for [`SceneRuntimeManager`], [`SessionStore`], and the canonical
//! end-of-frame transition executor (`Intermediate Gate 1/2`, hook ordering, re-entrancy barrier,
//! `TransitionScene` travel-param preservation, `last-Single-wins`, quotas, and error recovery).

use super::executor::{SceneFlushHooks, flush_scene_transitions_headless};
use super::manager::{InitialActiveWorldDesc, SceneRuntimeManager};
use super::session_store::{MAX_SESSION_KEYS, MAX_SESSION_VALUE_BYTES, SessionStore, SessionValue};
use super::types::{SceneCommand, SceneErrorCode, SceneLifecycleEvent, SceneOpState};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Parent, PersistAcrossScenes, PersistPolicy, Position, SceneEnvironmentSettings,
    SceneHandle, SceneLoadMode, SceneMembership,
};
use ae_renderer::asset::AssetManager;
use ae_scene::StagedGpuUploadQueue;
use ae_world::{
    AssetKind, ComponentRecord, EntityRecord, PakBuilder, PakCodec, PakMemoryVfsProvider,
    PartitionCell, ProjectSceneManifest, SceneAssetBinding, SceneManifestEntry, SceneTarget,
    SpatialCellCoord, VfsProvider, WorldDocument,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) struct RecordingHooks {
    pub(super) events: Vec<String>,
    pub(super) observed_hp_on_loaded: Option<i64>,
    pub(super) observed_name_on_start: Option<String>,
    pub(super) observed_spawn_on_loaded: Option<String>,
    pub(super) observed_bonus_on_loaded: Option<String>,
    pub(super) last_dim_2d: Option<bool>,
    pub(super) last_env: Option<SceneEnvironmentSettings>,
    pub(super) pruned_batches: Vec<usize>,
    pub(super) inject_on_destroy_hp: Option<i64>,
    pub(super) inject_reentrant_load: Option<SceneTarget>,
    pub(super) inject_transition_bonus: Option<String>,
}

impl RecordingHooks {
    pub(super) fn new() -> Self {
        Self {
            events: Vec::new(),
            observed_hp_on_loaded: None,
            observed_name_on_start: None,
            observed_spawn_on_loaded: None,
            observed_bonus_on_loaded: None,
            last_dim_2d: None,
            last_env: None,
            pruned_batches: Vec::new(),
            inject_on_destroy_hp: None,
            inject_reentrant_load: None,
            inject_transition_bonus: None,
        }
    }
}

impl SceneFlushHooks for RecordingHooks {
    fn on_event(
        &mut self,
        manager: &mut SceneRuntimeManager,
        _world: &mut World,
        event: SceneLifecycleEvent,
    ) {
        match event {
            SceneLifecycleEvent::Unloading { name, .. } => {
                self.events.push(format!("unloading:{name}"));
            }
            SceneLifecycleEvent::Destroy { entities } => {
                self.events.push(format!("destroy:{}", entities.len()));
                if let Some(hp) = self.inject_on_destroy_hp.take() {
                    manager.enqueue_command(SceneCommand::SessionSet {
                        key: "last_hp".to_string(),
                        value: SessionValue::Int(hp),
                    });
                }
            }
            SceneLifecycleEvent::Unloaded { name, .. } => {
                self.events.push(format!("unloaded:{name}"));
            }
            SceneLifecycleEvent::Awake { entities } => {
                self.events.push(format!("awake:{}", entities.len()));
            }
            SceneLifecycleEvent::Loaded { name, .. } => {
                self.events.push(format!("loaded:{name}"));
                let snap = manager.read_snapshot();
                self.observed_hp_on_loaded = snap.session_entries.get("last_hp").and_then(|v| {
                    if let SessionValue::Int(n) = v {
                        Some(*n)
                    } else {
                        None
                    }
                });
                self.observed_spawn_on_loaded =
                    snap.active_travel_params.get("spawn_point").and_then(|v| {
                        if let SessionValue::String(s) = v {
                            Some(s.clone())
                        } else {
                            None
                        }
                    });
                self.observed_bonus_on_loaded =
                    snap.active_travel_params.get("bonus").and_then(|v| {
                        if let SessionValue::String(s) = v {
                            Some(s.clone())
                        } else {
                            None
                        }
                    });
                if name == "Transition"
                    && let Some(bonus) = self.inject_transition_bonus.take()
                {
                    manager.enqueue_command(SceneCommand::SetTravelParam {
                        key: "bonus".to_string(),
                        value: SessionValue::String(bonus),
                    });
                }
                if let Some(target) = self.inject_reentrant_load.take()
                    && let Some(op_id) = manager.allocate_op_id()
                {
                    manager.enqueue_command(SceneCommand::Load {
                        op_id,
                        target,
                        mode: SceneLoadMode::Additive,
                        async_preload: false,
                        allow_activation: true,
                        use_transition_scene: false,
                    });
                }
            }
            SceneLifecycleEvent::ActiveSceneChanged { prev, next } => {
                self.events
                    .push(format!("active_changed:{}:{}", prev.0, next.0));
            }
            SceneLifecycleEvent::Start { entities } => {
                self.events.push(format!("start:{}", entities.len()));
                self.observed_name_on_start = Some(manager.read_snapshot().active_name.clone());
            }
            SceneLifecycleEvent::LoadFailed {
                target, error_code, ..
            } => {
                self.events.push(format!("failed:{target}:{error_code:?}"));
            }
        }
    }

    fn sync_dimension(&mut self, is_2d: bool, _cell_size: f32) {
        self.last_dim_2d = Some(is_2d);
    }

    fn apply_environment(&mut self, env: &SceneEnvironmentSettings) {
        self.last_env = Some(env.clone());
    }

    fn prune_subsystems(&mut self, _world: &World, despawned: &[Entity]) {
        self.pruned_batches.push(despawned.len());
    }

    fn apply_gravity(&mut self, _env: &SceneEnvironmentSettings) {}

    fn bind_camera(&mut self, _world: &World) -> bool {
        true
    }

    fn step_upload_queue(
        &mut self,
        queue: &mut StagedGpuUploadQueue,
        _assets: &mut AssetManager,
    ) -> bool {
        queue.step_with(|_| Ok(()), |_| Ok(()), |_| Ok(())).complete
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

pub(super) fn build_world_bytes(
    world_guid: u128,
    is_2d: bool,
    records: Vec<EntityRecord>,
) -> Vec<u8> {
    let mut doc = WorldDocument::new(EntityGuid::from_raw(world_guid), is_2d, 128.0);
    doc.persistent_entities = records;
    doc.encode_full().expect("encode world")
}

pub(super) fn make_persistent_record(guid: u128, policy: PersistPolicy) -> EntityRecord {
    let mut rec = EntityRecord::new(EntityGuid::from_raw(guid), None);
    rec.components.push(
        ComponentRecord::from_value("PersistAcrossScenes", 1, &PersistAcrossScenes::new(policy))
            .expect("encode persist"),
    );
    rec
}

pub(super) fn make_test_vfs() -> (Arc<dyn VfsProvider>, ProjectSceneManifest) {
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "Worlds/MainMenu.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        build_world_bytes(
            10,
            true,
            vec![
                make_persistent_record(900, PersistPolicy::UniqueBySourceGuid),
                EntityRecord::new(EntityGuid::from_raw(101), None),
            ],
        ),
    );
    builder.add_asset(
        "Worlds/Episode1.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        build_world_bytes(
            20,
            true,
            vec![
                EntityRecord::new(EntityGuid::from_raw(201), None),
                EntityRecord::new(EntityGuid::from_raw(202), None),
            ],
        ),
    );
    builder.add_asset(
        "Worlds/Episode3.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        build_world_bytes(
            30,
            false,
            vec![EntityRecord::new(EntityGuid::from_raw(301), None)],
        ),
    );
    builder.add_asset(
        "Worlds/Transition.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        build_world_bytes(
            40,
            true,
            vec![EntityRecord::new(EntityGuid::from_raw(401), None)],
        ),
    );
    builder.add_asset(
        "Worlds/Corrupt.aeworld",
        AssetKind::Unknown,
        PakCodec::Raw,
        b"INVALID_AEWORLD".to_vec(),
    );

    // Partitioned open world for multi-scene streaming isolation check.
    let mut open_doc = WorldDocument::new(EntityGuid::from_raw(50), false, 128.0);
    let cell_coord = SpatialCellCoord::new(0, 0, 0);
    let mut cell = PartitionCell::new(cell_coord);
    cell.entities
        .push(EntityRecord::new(EntityGuid::from_raw(501), None));
    open_doc.cells.insert(cell_coord, cell);
    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("ae_app_scene_test_{}_{}", std::process::id(), seq));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir temp");
    open_doc
        .save_partitioned_dir(&dir, None)
        .expect("save partitioned");
    builder.add_asset(
        "Worlds/Open/world.aeworld",
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        std::fs::read(dir.join(ae_world::WORLD_MANIFEST_FILENAME)).expect("read manifest"),
    );
    builder.add_asset(
        &format!("Worlds/Open/{}", cell_coord.relative_chunk_path()),
        AssetKind::Unknown,
        PakCodec::Lz4Block,
        std::fs::read(dir.join(cell_coord.relative_chunk_path())).expect("read chunk"),
    );
    let _ = std::fs::remove_dir_all(&dir);

    let manifest = ProjectSceneManifest {
        entry_scene: "Worlds/MainMenu.aeworld".to_string(),
        transition_scene: Some("Worlds/Transition.aeworld".to_string()),
        scenes: vec![
            SceneManifestEntry {
                name: "MainMenu".to_string(),
                path: "Worlds/MainMenu.aeworld".to_string(),
                build_index: 0,
                preload_group: None,
                is_2d_hint: Some(true),
            },
            SceneManifestEntry {
                name: "Episode1".to_string(),
                path: "Worlds/Episode1.aeworld".to_string(),
                build_index: 1,
                preload_group: None,
                is_2d_hint: Some(true),
            },
            SceneManifestEntry {
                name: "Episode3".to_string(),
                path: "Worlds/Episode3.aeworld".to_string(),
                build_index: 2,
                preload_group: None,
                is_2d_hint: Some(false),
            },
            SceneManifestEntry {
                name: "Open".to_string(),
                path: "Worlds/Open/world.aeworld".to_string(),
                build_index: 3,
                preload_group: None,
                is_2d_hint: Some(false),
            },
            SceneManifestEntry {
                name: "Corrupt".to_string(),
                path: "Worlds/Corrupt.aeworld".to_string(),
                build_index: 4,
                preload_group: None,
                is_2d_hint: None,
            },
        ],
    };
    let vfs: Arc<dyn VfsProvider> = Arc::new(
        PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs"),
    );
    (vfs, manifest)
}

pub(super) fn wait_until_done(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut RecordingHooks,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while manager.has_pending_work() {
        let _ = flush_scene_transitions_headless(manager, world, assets, hooks);
        assert!(Instant::now() < deadline, "async transition timed out");
        std::thread::yield_now();
    }
}

#[test]
fn test_canonical_hook_order_gates_reentrancy_and_double_buffered_travel_params() {
    let (vfs, manifest) = make_test_vfs();
    let mut manager = SceneRuntimeManager::new();
    let mut world = World::new();
    let mut assets = AssetManager::new();
    let initial_handle = manager
        .init_from_active_world(InitialActiveWorldDesc {
            vfs: Some(vfs),
            manifest: Some(manifest),
            world_path: "Worlds/MainMenu.aeworld",
            world_guid: EntityGuid::from_raw(10),
            is_2d: true,
            cell_size: 128.0,
            is_partitioned: false,
            entity_count: 1,
            environment: SceneEnvironmentSettings::default(),
        })
        .expect("initial handle");
    world.spawn((
        EntityGuid::from_raw(101),
        SceneMembership::new(initial_handle),
    ));

    // Set travel param and trigger Single transition MainMenu -> Episode1 with hooks checking Gates 1 & 2.
    manager.enqueue_command(SceneCommand::SetTravelParam {
        key: "spawn_point".to_string(),
        value: SessionValue::String("north_gate".to_string()),
    });
    let op1 = manager.allocate_op_id().expect("op1");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op1,
        target: SceneTarget::ByName("Episode1".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });

    let mut hooks = RecordingHooks::new();
    hooks.inject_on_destroy_hp = Some(42);
    hooks.inject_reentrant_load = Some(SceneTarget::ByName("Episode3".to_string()));

    let report =
        flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(report.scenes_activated, 1);
    assert!(report.post_transition_dt_clamp);
    assert!(manager.take_post_transition_dt_clamp());
    assert!(!manager.take_post_transition_dt_clamp());

    assert_eq!(
        hooks.events,
        vec![
            "unloading:MainMenu".to_string(),
            "destroy:1".to_string(),
            "unloaded:MainMenu".to_string(),
            "awake:2".to_string(),
            "loaded:Episode1".to_string(),
            format!(
                "active_changed:{}:{}",
                initial_handle.0,
                manager.active_scene().0
            ),
            "start:2".to_string(),
        ]
    );
    assert_eq!(hooks.observed_hp_on_loaded, Some(42));
    assert_eq!(
        hooks.observed_spawn_on_loaded.as_deref(),
        Some("north_gate")
    );
    assert_eq!(hooks.observed_name_on_start.as_deref(), Some("Episode1"));
    assert_eq!(manager.loaded_scenes().len(), 1);

    // Re-entrant Additive load queued during `on_scene_loaded` MUST execute on the NEXT flush.
    let report2 =
        flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(report2.scenes_activated, 1);
    assert_eq!(manager.loaded_scenes().len(), 2);

    // Subsequent Single reload must clear stale `spawn_point` (double-buffered travel params).
    let reload_op = manager.allocate_op_id().expect("reload op");
    manager.enqueue_command(SceneCommand::Reload {
        op_id: reload_op,
        async_preload: false,
        allow_activation: true,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(manager.session.active_travel_param("spawn_point"), None);
}

#[test]
fn test_transition_scene_preserves_and_merges_travel_params_and_survives_corrupt_target() {
    let (vfs, manifest) = make_test_vfs();
    let mut manager = SceneRuntimeManager::new();
    let mut world = World::new();
    let mut assets = AssetManager::new();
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

    manager.enqueue_command(SceneCommand::SetTravelParam {
        key: "spawn_point".to_string(),
        value: SessionValue::String("boss_door".to_string()),
    });
    let op_id = manager.allocate_op_id().expect("op");
    manager.enqueue_command(SceneCommand::Load {
        op_id,
        target: SceneTarget::ByName("Episode3".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: true,
    });

    let mut hooks = RecordingHooks::new();
    hooks.inject_transition_bonus = Some("shield".to_string());
    wait_until_done(&mut manager, &mut world, &mut assets, &mut hooks);

    assert_eq!(manager.read_snapshot().active_name, "Episode3");
    assert_eq!(hooks.last_dim_2d, Some(false));
    assert_eq!(hooks.observed_spawn_on_loaded.as_deref(), Some("boss_door"));
    assert_eq!(hooks.observed_bonus_on_loaded.as_deref(), Some("shield"));

    // Corrupt Single target must leave Episode3 intact and emit LoadFailed.
    let bad_op = manager.allocate_op_id().expect("bad op");
    manager.enqueue_command(SceneCommand::Load {
        op_id: bad_op,
        target: SceneTarget::ByName("Corrupt".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    let bad_report =
        flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(bad_report.ops_failed, 1);
    assert_eq!(manager.read_snapshot().active_name, "Episode3");
    assert_eq!(
        manager.op_record(bad_op).map(|r| r.state),
        Some(SceneOpState::Failed(SceneErrorCode::DecodeFailed))
    );
}

#[test]
fn test_unload_last_scene_rejected_active_promotion_and_streaming_isolation() {
    let (vfs, manifest) = make_test_vfs();
    let mut manager = SceneRuntimeManager::new();
    let mut world = World::new();
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();
    let h_menu = manager
        .init_from_active_world(InitialActiveWorldDesc {
            vfs: Some(vfs),
            manifest: Some(manifest),
            world_path: "Worlds/MainMenu.aeworld",
            world_guid: EntityGuid::from_raw(10),
            is_2d: true,
            cell_size: 128.0,
            is_partitioned: false,
            entity_count: 0,
            environment: SceneEnvironmentSettings::default(),
        })
        .expect("menu");

    // Unloading the only loaded scene must fail with CannotUnloadLastScene.
    let u_fail = manager.allocate_op_id().expect("u_fail");
    manager.enqueue_command(SceneCommand::Unload {
        op_id: u_fail,
        scene_handle: h_menu,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(
        manager.op_record(u_fail).map(|r| r.error_code),
        Some(Some(SceneErrorCode::CannotUnloadLastScene))
    );

    // Load partitioned Open world (Additive), then small non-partitioned Episode1 (Additive):
    // Open world's RuntimeStreamingManager must remain untouched!
    let op_open = manager.allocate_op_id().expect("op_open");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_open,
        target: SceneTarget::ByName("Open".to_string()),
        mode: SceneLoadMode::Additive,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    let h_open = manager.op_record(op_open).expect("open rec").scene_handle;
    assert!(manager.streaming_managers.contains_key(&h_open));

    let op_ep1 = manager.allocate_op_id().expect("op_ep1");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_ep1,
        target: SceneTarget::ByName("Episode1".to_string()),
        mode: SceneLoadMode::Additive,
        async_preload: false,
        allow_activation: true,
        use_transition_scene: false,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    let h_ep1 = manager.op_record(op_ep1).expect("ep1 rec").scene_handle;
    assert!(manager.streaming_managers.contains_key(&h_open));
    assert!(!manager.streaming_managers.contains_key(&h_ep1));

    // Unloading active h_menu must promote deterministically to next loaded handle.
    let u_menu = manager.allocate_op_id().expect("u_menu");
    manager.enqueue_command(SceneCommand::Unload {
        op_id: u_menu,
        scene_handle: h_menu,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(manager.active_scene(), h_open);
    assert!(!manager.loaded_scenes().contains_key(&h_menu));
}

#[test]
fn test_async_last_single_wins_cancel_and_unique_persist_skip() {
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

    // Spawn an existing persistent singleton with guid 900.
    let root = world.spawn((
        EntityGuid::from_raw(900),
        PersistAcrossScenes::unique(),
        SceneMembership::new(SceneHandle::PERSISTENT),
        Position::zero(),
    ));
    let child = world.spawn((
        EntityGuid::from_raw(901),
        Parent(root),
        SceneMembership::new(SceneHandle::PERSISTENT),
    ));
    let _ = child;

    // Launch slow async Single load A with allow_activation = false, then supersede with Single load B.
    let op_a = manager.allocate_op_id().expect("op_a");
    let op_b = manager.allocate_op_id().expect("op_b");
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_a,
        target: SceneTarget::ByName("Episode1".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: true,
        allow_activation: false,
        use_transition_scene: false,
    });
    let _ = flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    manager.enqueue_command(SceneCommand::Load {
        op_id: op_b,
        target: SceneTarget::ByName("MainMenu".to_string()),
        mode: SceneLoadMode::Single,
        async_preload: true,
        allow_activation: true,
        use_transition_scene: false,
    });
    wait_until_done(&mut manager, &mut world, &mut assets, &mut hooks);

    assert_eq!(
        manager.op_record(op_a).map(|r| r.state),
        Some(SceneOpState::Cancelled)
    );
    assert_eq!(
        manager.op_record(op_b).map(|r| r.state),
        Some(SceneOpState::Completed)
    );
    assert_eq!(assets.active_preload_count(), 0);
    // MainMenu reload skipped duplicate UniqueBySourceGuid 900 -> count remains 1.
    let singleton_count = world
        .query::<&PersistAcrossScenes>()
        .iter()
        .filter(|p| p.policy == PersistPolicy::UniqueBySourceGuid)
        .count();
    assert_eq!(singleton_count, 1);
}

#[test]
fn test_session_store_quotas_and_zero_work_early_exit() {
    let mut store = SessionStore::new();
    assert_eq!(
        store.set(String::new(), SessionValue::Bool(true)),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(
        store.set(
            "huge".to_string(),
            SessionValue::Bytes(vec![0u8; MAX_SESSION_VALUE_BYTES + 1])
        ),
        Err(SceneErrorCode::QuotaExceeded)
    );
    for i in 0..MAX_SESSION_KEYS {
        store
            .set(format!("k{i}"), SessionValue::Bool(true))
            .expect("within key quota");
    }
    assert_eq!(
        store.set("overflow".to_string(), SessionValue::Bool(true)),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert!(store.remove("k0").is_some());
    assert!(
        store
            .set("ok".to_string(), SessionValue::Bool(false))
            .is_ok()
    );
    store.clear();
    assert!(store.is_empty());
    assert_eq!(store.total_bytes(), 0);

    // Zero-work early exit returns default report without touching world.
    let mut manager = SceneRuntimeManager::new();
    let mut world = World::new();
    let mut assets = AssetManager::new();
    let mut hooks = RecordingHooks::new();
    let report =
        flush_scene_transitions_headless(&mut manager, &mut world, &mut assets, &mut hooks);
    assert_eq!(report, super::executor::SceneFlushReport::default());
    assert!(hooks.events.is_empty());
}
