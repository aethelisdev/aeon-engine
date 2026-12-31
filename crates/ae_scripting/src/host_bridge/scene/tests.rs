// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit, negative, boundary, concurrency, and determinism tests for the scene scripting extension
//! boundary.

use super::cache::{MAX_TRACKED_SCENE_OPS, SceneReadCache};
use super::commands::SceneScriptCommand;
use super::session::SessionStore;
use super::types::{
    MAX_SCENE_PATH_LEN, MAX_SESSION_KEY_LEN, MAX_SESSION_KEYS, MAX_SESSION_STORE_BYTES,
    MAX_SESSION_VALUE_BYTES, SceneErrorCode, SceneLoadRequest, SceneOpSnapshot, SceneOpState,
    SceneSummary, SceneTargetRef, SessionValue, SessionValueRef, sanitize_scene_alias,
    sanitize_scene_load_request, sanitize_scene_path, sanitize_scene_target, sanitize_session_key,
    sanitize_session_value,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
use crate::symbols::SymbolInterner;
use ae_plugin_api::{MAX_SAFE_I64_SCENE_ID, PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

#[test]
fn sanitizers_and_command_validation_reject_malformed_inputs() {
    assert_eq!(sanitize_scene_path("../escape.aeworld"), None);
    assert_eq!(sanitize_scene_path("/abs/world.aeworld"), None);
    assert_eq!(sanitize_scene_path("Content/level.txt"), None);
    assert_eq!(sanitize_scene_path("Content/\0level.aeworld"), None);
    assert_eq!(
        sanitize_scene_path(&format!("{}.aeworld", "a".repeat(MAX_SCENE_PATH_LEN))),
        None
    );
    assert_eq!(
        sanitize_scene_path("Content\\Levels\\ep1.aeworld").as_deref(),
        Some("Content/Levels/ep1.aeworld")
    );

    assert_eq!(sanitize_scene_alias(""), None);
    assert_eq!(sanitize_scene_alias("   "), None);
    assert_eq!(sanitize_scene_alias("ep\n1"), None);
    assert_eq!(
        sanitize_scene_alias(&"x".repeat(MAX_SCENE_PATH_LEN + 1)),
        None
    );
    assert_eq!(sanitize_scene_alias("  Ep1  ").as_deref(), Some("Ep1"));

    assert_eq!(
        sanitize_scene_target(SceneTargetRef::ByPath("../bad.aeworld".to_owned())),
        None
    );
    assert_eq!(
        sanitize_scene_target(SceneTargetRef::ByBuildIndex(3)),
        Some(SceneTargetRef::ByBuildIndex(3))
    );

    assert_eq!(sanitize_session_key(""), None);
    assert_eq!(sanitize_session_key("   "), None);
    assert_eq!(sanitize_session_key("k\t1"), None);
    assert_eq!(
        sanitize_session_key(&"k".repeat(MAX_SESSION_KEY_LEN + 1)),
        None
    );
    assert_eq!(
        sanitize_session_key("  last_hp  ").as_deref(),
        Some("last_hp")
    );

    assert_eq!(sanitize_session_value(SessionValue::Float(f64::NAN)), None);
    assert_eq!(
        sanitize_session_value(SessionValue::Float(f64::INFINITY)),
        None
    );
    assert_eq!(
        sanitize_session_value(SessionValue::Vec3([0.0, f32::NAN, 1.0])),
        None
    );
    assert_eq!(
        sanitize_session_value(SessionValue::Bytes(vec![1; MAX_SESSION_VALUE_BYTES + 1])),
        None
    );
    assert_eq!(
        sanitize_session_value(SessionValue::String(
            "a".repeat(MAX_SESSION_VALUE_BYTES + 1)
        )),
        None
    );
    assert_eq!(
        sanitize_session_value(SessionValue::Bytes(vec![7; MAX_SESSION_VALUE_BYTES])),
        Some(SessionValue::Bytes(vec![7; MAX_SESSION_VALUE_BYTES]))
    );

    // Direct struct-literal bypasses must be rejected by `validate_and_normalize`.
    assert_eq!(
        SceneScriptCommand::Load {
            op_id: SceneOpId(u64::MAX),
            target: SceneTargetRef::ByName("Ep1".to_owned()),
            mode: SceneLoadMode::Single,
            async_preload: false,
            allow_activation: true,
            use_transition_scene: false,
        }
        .validate_and_normalize(),
        Err(SceneErrorCode::InvalidPath)
    );
    assert_eq!(
        SceneScriptCommand::Unload {
            op_id: SceneOpId(1),
            scene_handle: SceneHandle(u64::MAX),
        }
        .validate_and_normalize(),
        Err(SceneErrorCode::SceneNotLoaded)
    );
    assert_eq!(
        SceneScriptCommand::SessionSet {
            key: "   ".to_owned(),
            value: SessionValue::Bool(true),
        }
        .validate_and_normalize(),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(
        SceneScriptCommand::SetTravelParam {
            key: "x".to_owned(),
            value: SessionValue::Float(f64::NAN),
        }
        .validate_and_normalize(),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(
        SceneScriptCommand::SessionSet {
            key: "  score  ".to_owned(),
            value: SessionValue::Int(7),
        }
        .validate_and_normalize(),
        Ok(SceneScriptCommand::SessionSet {
            key: "score".to_owned(),
            value: SessionValue::Int(7),
        })
    );

    assert_eq!(
        sanitize_scene_load_request(SceneLoadRequest {
            op_id: SceneOpId::INVALID,
            target: SceneTargetRef::ByName("Ep1".to_owned()),
            mode: SceneLoadMode::Single,
            async_preload: false,
            allow_activation: true,
            use_transition_scene: false,
        }),
        None
    );
    assert_eq!(
        SceneScriptCommand::reload(SceneOpId::INVALID, false, true),
        None
    );
    assert_eq!(
        SceneScriptCommand::unload(SceneOpId(1), SceneHandle::INVALID),
        None
    );
    assert_eq!(
        SceneScriptCommand::set_active_scene(SceneHandle::INVALID),
        None
    );
    assert_eq!(
        SceneScriptCommand::set_allow_activation(SceneOpId::INVALID, true),
        None
    );
    assert_eq!(SceneScriptCommand::cancel_op(SceneOpId::INVALID), None);
    assert_eq!(
        SceneScriptCommand::move_entity(10, SceneHandle::INVALID),
        None
    );
    assert_eq!(
        SceneScriptCommand::set_persist(0, true, PersistPolicy::UniqueBySourceGuid),
        None
    );
}

#[test]
fn command_queue_preserves_fifo_order_and_session_mutation_classification() {
    let symbols = SymbolInterner::new();
    let mut queue = ExtensionCommandQueue::new();

    let load = SceneScriptCommand::from_load_request(SceneLoadRequest {
        op_id: SceneOpId(1),
        target: SceneTargetRef::ByName("Episode2".to_owned()),
        mode: SceneLoadMode::Additive,
        async_preload: true,
        allow_activation: false,
        use_transition_scene: false,
    })
    .expect("valid load request");
    let set_hp = SceneScriptCommand::session_set("hp", SessionValue::Int(42)).expect("valid set");
    let set_spawn =
        SceneScriptCommand::set_travel_param("spawn", SessionValue::String("gate".to_owned()))
            .expect("valid param");

    assert!(!load.is_session_mutation());
    assert!(set_hp.is_session_mutation());
    assert!(set_spawn.is_session_mutation());
    assert!(SceneScriptCommand::SessionClear.is_session_mutation());
    assert!(
        SceneScriptCommand::session_remove("hp")
            .expect("valid remove")
            .is_session_mutation()
    );

    for cmd in [load.clone(), set_hp.clone(), set_spawn.clone()] {
        let boxed: Box<dyn ExtensionCommand> = Box::new(cmd);
        boxed.push_resolved(&symbols, &mut queue);
    }

    assert_eq!(
        queue.drain::<SceneScriptCommand>(),
        vec![load, set_hp, set_spawn]
    );
    assert!(queue.drain::<SceneScriptCommand>().is_empty());
}

#[test]
fn scene_read_cache_handles_concurrency_bounds_path_normalization_and_clear() {
    // Multi-threaded monotonic uniqueness across shared counter.
    let shared = Arc::new(AtomicU64::new(1));
    let cache = SceneReadCache::with_shared_op_id_counter(Arc::clone(&shared));
    let mut all_ids = BTreeSet::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let c = &cache;
                scope.spawn(move || {
                    (0..64)
                        .filter_map(|_| c.allocate_op_id())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            for id in h.join().expect("worker join") {
                assert!(id.is_valid());
                assert!(all_ids.insert(id.0));
            }
        }
    });
    assert_eq!(all_ids.len(), 256);

    let mut cache = SceneReadCache::with_shared_op_id_counter(shared);
    let next_after_clear = cache.allocate_op_id().expect("continues sequence");
    assert_eq!(next_after_clear, SceneOpId(257));
    cache.clear_snapshot();
    assert_eq!(cache.allocate_op_id(), Some(SceneOpId(258)));

    // Ceiling check at `i64::MAX`.
    cache.raise_op_id_floor(MAX_SAFE_I64_SCENE_ID);
    let last = cache.allocate_op_id();
    assert_eq!(last, Some(SceneOpId(MAX_SAFE_I64_SCENE_ID)));
    assert_eq!(last.and_then(SceneOpId::to_i64_lossless), Some(i64::MAX));
    assert_eq!(cache.allocate_op_id(), None);

    // Bounded inactive operation history retains all active ops.
    let mut bounded = SceneReadCache::new();
    bounded.upsert_op(SceneOpSnapshot {
        op_id: SceneOpId(1),
        state: SceneOpState::Preloading,
        progress: 0.4,
        allow_activation: true,
        error_code: None,
        target_path: "active.aeworld".to_owned(),
        scene_handle: SceneHandle::INVALID,
    });
    for i in 2..=(MAX_TRACKED_SCENE_OPS as u64 + 12) {
        bounded.upsert_op(SceneOpSnapshot {
            op_id: SceneOpId(i),
            state: SceneOpState::Completed,
            progress: 1.0,
            allow_activation: true,
            error_code: None,
            target_path: format!("done_{i}.aeworld"),
            scene_handle: SceneHandle(i),
        });
    }
    assert_eq!(bounded.tracked_op_count(), MAX_TRACKED_SCENE_OPS + 1);
    assert_eq!(
        bounded.op_state(SceneOpId(1)),
        Some(SceneOpState::Preloading)
    );
    assert_eq!(bounded.op_state(SceneOpId(2)), None);
    assert_eq!(
        bounded.op_state(SceneOpId(MAX_TRACKED_SCENE_OPS as u64 + 12)),
        Some(SceneOpState::Completed)
    );

    // Path normalization (`./`, `//`, `\`, internal `.`) and case-sensitive VFS matching.
    bounded.set_active_scene(SceneHandle(2), "Ep1", "Content/Worlds/ep1.aeworld");
    bounded.replace_loaded_scenes(vec![
        SceneSummary {
            handle: SceneHandle(3),
            name: "HudOverlay".to_owned(),
            path: "Content/Worlds/hud.aeworld".to_owned(),
            is_2d: true,
            is_active: false,
            entity_count: 5,
        },
        SceneSummary {
            handle: SceneHandle(2),
            name: "Ep1".to_owned(),
            path: "Content/Worlds/ep1.aeworld".to_owned(),
            is_2d: false,
            is_active: true,
            entity_count: 42,
        },
    ]);
    assert_eq!(bounded.loaded_count(), 2);
    assert_eq!(bounded.loaded_scenes()[0].handle, SceneHandle(2));
    assert!(bounded.is_scene_loaded("ep1"));
    assert!(bounded.is_scene_loaded("./Content\\Worlds//./hud.aeworld"));
    assert!(!bounded.is_scene_loaded("content/worlds/hud.aeworld"));
    assert!(!bounded.is_scene_loaded("missing"));
    assert_eq!(bounded.find_scene_by_handle(SceneHandle::INVALID), None);

    bounded.upsert_op(SceneOpSnapshot {
        op_id: SceneOpId(500),
        state: SceneOpState::ReadyToActivate,
        progress: 1.5,
        allow_activation: false,
        error_code: None,
        target_path: "Content/Worlds/ep2.aeworld".to_owned(),
        scene_handle: SceneHandle::INVALID,
    });
    assert!(bounded.op_is_ready(SceneOpId(500)));
    assert_eq!(bounded.op_progress(SceneOpId(500)), 1.0);
    assert_eq!(bounded.op_progress(SceneOpId(999)), 0.0);

    let mut store = SessionStore::new();
    store
        .set("score".to_owned(), SessionValue::Int(1000))
        .expect("score");
    store
        .set_travel_param("entry".to_owned(), SessionValue::String("north".to_owned()))
        .expect("travel");
    store.commit_travel_params();
    bounded.replace_session_from_store(&store);

    let mut reg = ExtensionReadRegistry::new();
    reg.insert(bounded);
    let view = reg.get::<SceneReadCache>().expect("cache registered");
    assert_eq!(view.session_value("score"), Some(&SessionValue::Int(1000)));
    assert_eq!(
        view.travel_param_ref("entry"),
        Some(SessionValueRef::String("north"))
    );
}

#[test]
fn session_store_enforces_whitespace_replace_remove_and_serde_validation() {
    let mut store = SessionStore::new();
    assert_eq!(
        store.set("   ".to_owned(), SessionValue::Bool(true)),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(
        store.set("nan".to_owned(), SessionValue::Float(f64::NAN)),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(
        store.set_travel_param(
            "inf".to_owned(),
            SessionValue::Vec3([f32::INFINITY, 0.0, 0.0])
        ),
        Err(SceneErrorCode::QuotaExceeded)
    );

    // Byte recovery on remove & clear preserves pending + active travel params.
    store
        .set("  temp  ".to_owned(), SessionValue::Bytes(vec![1; 100]))
        .expect("trimmed insert");
    assert_eq!(store.total_bytes(), 104);
    assert!(store.remove("temp").is_some());
    assert_eq!(store.total_bytes(), 0);

    store
        .set_travel_param("spawn".to_owned(), SessionValue::String("gate".to_owned()))
        .expect("pending param");
    store.clear();
    assert!(store.pending_travel_params().contains_key("spawn"));

    // Malformed injected entry with stale `total_bytes == 0` is caught by `validate_and_recompute`.
    let mut bad_store = SessionStore::new();
    bad_store.inject_raw_entry_for_test("  ".to_owned(), SessionValue::Bool(true));
    assert_eq!(
        bad_store.validate_and_recompute(),
        Err(SceneErrorCode::QuotaExceeded)
    );
    let mut nan_store = SessionStore::new();
    nan_store.inject_raw_entry_for_test("bad".to_owned(), SessionValue::Float(f64::NAN));
    assert_eq!(
        nan_store.validate_and_recompute(),
        Err(SceneErrorCode::QuotaExceeded)
    );

    // Key count limit still allows replacing an existing key.
    let mut full = SessionStore::new();
    for i in 0..MAX_SESSION_KEYS {
        full.set(format!("k{i}"), SessionValue::Bool(true))
            .expect("within key quota");
    }
    assert_eq!(
        full.set("extra".to_owned(), SessionValue::Bool(true)),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(full.set("k0".to_owned(), SessionValue::Bool(false)), Ok(()));
    assert_eq!(full.get("k0"), Some(&SessionValue::Bool(false)));

    let chunk = vec![0u8; MAX_SESSION_VALUE_BYTES];
    let slots = MAX_SESSION_STORE_BYTES / (MAX_SESSION_VALUE_BYTES + 3);
    let mut bytes_store = SessionStore::new();
    for i in 0..slots {
        bytes_store
            .set(format!("b{i:02}"), SessionValue::Bytes(chunk.clone()))
            .expect("within store quota");
    }
    assert_eq!(
        bytes_store.set("overflow".to_owned(), SessionValue::Bytes(chunk)),
        Err(SceneErrorCode::QuotaExceeded)
    );
    assert_eq!(bytes_store.validate_and_recompute(), Ok(()));
}
