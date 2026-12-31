// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit, negative, boundary, and determinism tests for the scene scripting extension boundary.

use super::cache::SceneReadCache;
use super::commands::SceneScriptCommand;
use super::events::{EntityAwakeEvent, EntityDestroyEvent, SceneScriptEvent};
use super::session::SessionStore;
use super::types::{
    MAX_SCENE_PATH_LEN, MAX_SESSION_KEY_LEN, MAX_SESSION_KEYS, MAX_SESSION_STORE_BYTES,
    MAX_SESSION_VALUE_BYTES, SceneErrorCode, SceneLoadRequest, SceneOpSnapshot, SceneOpState,
    SceneSummary, SceneTargetRef, SessionValue, sanitize_scene_alias, sanitize_scene_load_request,
    sanitize_scene_path, sanitize_scene_target, sanitize_session_key, sanitize_session_value,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
use crate::symbols::SymbolInterner;
use ae_plugin_api::{MAX_SAFE_I64_SCENE_ID, PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};

#[test]
fn sanitizers_reject_traversal_oversized_control_and_non_finite_inputs() {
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
    assert_eq!(sanitize_session_key("last_hp").as_deref(), Some("last_hp"));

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
fn scene_read_cache_enforces_lossless_i64_op_id_ceiling_and_mirrors_state() {
    let mut cache = SceneReadCache::new();
    assert_eq!(cache.allocate_op_id(), Some(SceneOpId(1)));
    assert_eq!(cache.allocate_op_id(), Some(SceneOpId(2)));

    cache.raise_op_id_floor(MAX_SAFE_I64_SCENE_ID);
    let last = cache.allocate_op_id();
    assert_eq!(last, Some(SceneOpId(MAX_SAFE_I64_SCENE_ID)));
    assert_eq!(last.and_then(SceneOpId::to_i64_lossless), Some(i64::MAX));
    assert_eq!(cache.allocate_op_id(), None);

    cache.set_active_scene(SceneHandle(2), "Ep1", "Content/Worlds/ep1.aeworld");
    cache.replace_loaded_scenes(vec![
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
    assert_eq!(cache.loaded_count(), 2);
    assert_eq!(cache.loaded_scenes()[0].handle, SceneHandle(2));
    assert!(cache.is_scene_loaded("ep1"));
    assert!(cache.is_scene_loaded("Content\\Worlds\\hud.aeworld"));
    assert!(!cache.is_scene_loaded("missing"));
    assert_eq!(cache.find_scene_by_handle(SceneHandle::INVALID), None);

    cache.upsert_op(SceneOpSnapshot {
        op_id: SceneOpId(7),
        state: SceneOpState::ReadyToActivate,
        progress: 1.5,
        allow_activation: false,
        error_code: None,
        target_path: "Content/Worlds/ep2.aeworld".to_owned(),
        scene_handle: SceneHandle::INVALID,
    });
    assert!(cache.op_is_ready(SceneOpId(7)));
    assert_eq!(cache.op_progress(SceneOpId(7)), 1.0);
    assert_eq!(cache.op_progress(SceneOpId(999)), 0.0);
    assert_eq!(
        cache.op_state(SceneOpId(7)),
        Some(SceneOpState::ReadyToActivate)
    );

    let mut store = SessionStore::new();
    store
        .set("score".to_owned(), SessionValue::Int(1000))
        .expect("score");
    store
        .set_travel_param("entry".to_owned(), SessionValue::String("north".to_owned()))
        .expect("travel");
    store.commit_travel_params();
    cache.replace_session_from_store(&store);

    let mut reg = ExtensionReadRegistry::new();
    reg.insert(cache);
    let view = reg.get::<SceneReadCache>().expect("cache registered");
    assert_eq!(view.session_value("score"), Some(&SessionValue::Int(1000)));
    assert_eq!(
        view.travel_param_ref("entry"),
        Some(super::types::SessionValueRef::String("north"))
    );

    assert_eq!(
        SceneScriptEvent::LoadFailed {
            op_id: SceneOpId(7),
            target: "missing".to_owned(),
            error_code: SceneErrorCode::NotFound,
        },
        SceneScriptEvent::LoadFailed {
            op_id: SceneOpId(7),
            target: "missing".to_owned(),
            error_code: SceneErrorCode::NotFound,
        }
    );
    assert_eq!(EntityAwakeEvent { entity_bits: 11 }.entity_bits, 11);
    assert_eq!(EntityDestroyEvent { entity_bits: 12 }.entity_bits, 12);
}

#[test]
fn session_store_enforces_key_byte_finite_and_recompute_invariants() {
    let mut store = SessionStore::new();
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

    let chunk = vec![0u8; MAX_SESSION_VALUE_BYTES];
    let slots = MAX_SESSION_STORE_BYTES / (MAX_SESSION_VALUE_BYTES + 3);
    for i in 0..slots {
        store
            .set(format!("b{i:02}"), SessionValue::Bytes(chunk.clone()))
            .expect("within store quota");
    }
    assert_eq!(
        store.set("overflow".to_owned(), SessionValue::Bytes(chunk)),
        Err(SceneErrorCode::QuotaExceeded)
    );

    store.clear();
    for i in 0..MAX_SESSION_KEYS {
        store
            .set(format!("k{i}"), SessionValue::Bool(true))
            .expect("within key quota");
    }
    assert_eq!(
        store.set("extra".to_owned(), SessionValue::Bool(true)),
        Err(SceneErrorCode::QuotaExceeded)
    );

    store.recompute_byte_totals();
    assert!(store.total_bytes() > 0);
    assert_eq!(store.pending_travel_bytes(), 0);
}
