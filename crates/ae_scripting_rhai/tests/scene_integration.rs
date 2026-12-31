// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests for Rhai scene lifecycle APIs, lossless `i64` IDs, session/travel-param
//! roundtrips, canonical hook parity, and malformed input guards.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{MAX_SAFE_I64_SCENE_ID, PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};
use ae_scripting::host_bridge::ScriptPropertyLookup;
use ae_scripting::{
    EntityAwakeEvent, ExtensionCommandQueue, ExtensionReadRegistry, HostScheduler, SceneErrorCode,
    SceneOpSnapshot, SceneOpState, SceneReadCache, SceneScriptCommand, SceneScriptEvent,
    SceneSummary, SceneTargetRef, ScriptBackend, ScriptDirectOutput, ScriptHostContext,
    ScriptLifecyclePhase, ScriptReadView, SessionStore, SessionValue, SymbolInterner,
};
use ae_scripting_rhai::{RhaiBackend, generate_rhai_workspace_stubs};

struct EmptyProps;
impl ScriptPropertyLookup for EmptyProps {
    fn get_script_property(
        &self,
        _entity_bits: u64,
        _prop_name: &str,
    ) -> Option<ae_plugin_api::ScriptPropertyValue> {
        None
    }
}

fn seeded_extensions() -> ExtensionReadRegistry {
    let mut cache = SceneReadCache::new();
    cache.set_active_scene(SceneHandle(2), "Episode1", "Content/Worlds/ep1.aeworld");
    cache.replace_loaded_scenes(vec![SceneSummary {
        handle: SceneHandle(2),
        name: "Episode1".to_owned(),
        path: "Content/Worlds/ep1.aeworld".to_owned(),
        is_2d: true,
        is_active: true,
        entity_count: 10,
    }]);
    cache.upsert_op(SceneOpSnapshot {
        op_id: SceneOpId(1),
        state: SceneOpState::ReadyToActivate,
        progress: 0.9,
        allow_activation: false,
        error_code: None,
        target_path: "Content/Worlds/ep2.aeworld".to_owned(),
        scene_handle: SceneHandle::INVALID,
    });
    let mut store = SessionStore::new();
    store
        .set("last_hp".to_owned(), SessionValue::Int(42))
        .expect("hp");
    store
        .set_travel_param("spawn".to_owned(), SessionValue::String("north".to_owned()))
        .expect("spawn");
    store.commit_travel_params();
    cache.replace_session_from_store(&store);
    let mut reg = ExtensionReadRegistry::new();
    reg.insert(cache);
    reg
}

struct TestHostBuffers {
    props: EmptyProps,
    extensions: ExtensionReadRegistry,
    symbols: SymbolInterner,
    scheduler: HostScheduler,
    commands: Vec<ae_scripting::ScriptCommand>,
    ext_commands: ExtensionCommandQueue,
    debug_shapes: Vec<ae_scripting::ScriptDebugShape>,
    logs: Vec<ae_scripting::ScriptLogEntry>,
    pending_calls: Vec<ae_scripting::ScriptCustomCall>,
}

impl TestHostBuffers {
    fn new(extensions: ExtensionReadRegistry) -> Self {
        Self {
            props: EmptyProps,
            extensions,
            symbols: SymbolInterner::new(),
            scheduler: HostScheduler::new(),
            commands: Vec::new(),
            ext_commands: ExtensionCommandQueue::new(),
            debug_shapes: Vec::new(),
            logs: Vec::new(),
            pending_calls: Vec::new(),
        }
    }

    fn context<'a>(&'a mut self, world: &'a World, self_bits: u64) -> ScriptHostContext<'a> {
        ScriptHostContext::direct(
            ScriptReadView {
                world,
                physics: None,
                input: None,
                properties: &self.props,
                global_symbols: None,
                extensions: Some(&self.extensions),
                player_cache: ae_scripting::PlayerLookupCache::Uncached,
                delta_time: 1.0 / 60.0,
                fixed_delta_time: 1.0 / 60.0,
                total_time: 1.0,
                frame_count: 1,
                self_entity_bits: self_bits,
                self_attachment_id: 1,
                self_lane_idx: 0,
            },
            ScriptDirectOutput {
                symbols: &mut self.symbols,
                scheduler: &mut self.scheduler,
                commands: &mut self.commands,
                ext_commands: &mut self.ext_commands,
                debug_shapes: &mut self.debug_shapes,
                logs: &mut self.logs,
                pending_calls: &mut self.pending_calls,
            },
        )
    }
}

#[test]
fn rhai_scene_api_allocates_lossless_ids_queues_commands_and_rejects_bad_inputs() {
    let mut world = World::new();
    let entity = world.spawn(());
    let ent_bits = entity.to_bits().get();

    let script = r#"
        fn on_start(self_ent) {
            let cur_name = scene_current_name();
            let cur_path = scene_current_path();
            let cur_handle = scene_current_handle();
            let count = scene_loaded_count();
            if cur_name != "Episode1" || cur_path != "Content/Worlds/ep1.aeworld" || cur_handle != 2 || count != 1 {
                throw "unexpected active scene metadata";
            }
            if !scene_is_loaded("episode1") || scene_is_loaded("missing") {
                throw "unexpected is_loaded result";
            }
            if !scene_op_is_ready(1) || scene_op_state(1) != 2 {
                throw "unexpected op snapshot";
            }
            if session_get("last_hp", -1) != 42 || !session_has("last_hp") {
                throw "unexpected session_get";
            }
            if scene_get_travel_param("spawn", "") != "north" {
                throw "unexpected travel param";
            }
            if session_get("missing", "fallback") != "fallback" {
                throw "missing fallback failed";
            }

            let op1 = scene_load("Episode2");
            let op2 = scene_load_additive("Content/Worlds/hud.aeworld");
            let op3 = scene_load_async(3, false, false);
            let op4 = scene_load_via_transition("Episode3");
            let op5 = scene_reload();
            let op6 = scene_unload(2);
            if op1 != 2 || op2 != 3 || op3 != 4 || op4 != 5 || op5 != 6 || op6 != 7 {
                throw `unexpected monotonic op ids: ${op1},${op2},${op3},${op4},${op5},${op6}`;
            }

            // Invalid inputs must safely return 0 / false.
            if scene_load("../escape.aeworld") != 0 || scene_unload(0) != 0 || scene_unload(-5) != 0 {
                throw "invalid scene calls did not fail safely";
            }
            if session_set("   ", 1) || session_set("nan", 0.0 / 0.0) || scene_set_active(-1) {
                throw "invalid session/active calls did not fail safely";
            }

            scene_set_active(2);
            scene_allow_activation(op3, true);
            scene_cancel(op3);
            scene_dont_destroy_on_load(self_ent);
            scene_set_persistent(self_ent, true, false);
            scene_move_entity(self_ent, 2);
            session_set("score", 9001);
            session_remove("last_hp");
            session_clear();
            scene_set_travel_param("door", "boss");
        }
    "#;

    let mut backend = RhaiBackend::new();
    backend
        .load_module("scene_test.rhai", script.as_bytes())
        .expect("compile");
    let mut inst = backend
        .instantiate("scene_test.rhai", ent_bits, 1)
        .expect("instantiate");

    let mut host = TestHostBuffers::new(seeded_extensions());
    let _bus = DynamicEventBus::new();
    {
        let mut ctx = host.context(&world, ent_bits);
        inst.invoke_lifecycle(ScriptLifecyclePhase::Start, &mut ctx)
            .expect("on_start executes");
    }

    let drained = host.ext_commands.drain::<SceneScriptCommand>();
    assert_eq!(drained.len(), 16);
    assert_eq!(
        drained[0],
        SceneScriptCommand::Load {
            op_id: SceneOpId(2),
            target: SceneTargetRef::ByName("Episode2".to_owned()),
            mode: SceneLoadMode::Single,
            async_preload: false,
            allow_activation: true,
            use_transition_scene: false,
        }
    );
    assert_eq!(
        drained[1],
        SceneScriptCommand::Load {
            op_id: SceneOpId(3),
            target: SceneTargetRef::ByPath("Content/Worlds/hud.aeworld".to_owned()),
            mode: SceneLoadMode::Additive,
            async_preload: false,
            allow_activation: true,
            use_transition_scene: false,
        }
    );
    assert_eq!(
        drained[2],
        SceneScriptCommand::Load {
            op_id: SceneOpId(4),
            target: SceneTargetRef::ByBuildIndex(3),
            mode: SceneLoadMode::Single,
            async_preload: true,
            allow_activation: false,
            use_transition_scene: false,
        }
    );
    assert_eq!(
        drained[3],
        SceneScriptCommand::Load {
            op_id: SceneOpId(5),
            target: SceneTargetRef::ByName("Episode3".to_owned()),
            mode: SceneLoadMode::Single,
            async_preload: true,
            allow_activation: true,
            use_transition_scene: true,
        }
    );
    assert_eq!(
        drained[9],
        SceneScriptCommand::SetPersistAcrossScenes {
            entity_bits: ent_bits,
            persist: true,
            policy: PersistPolicy::UniqueBySourceGuid,
        }
    );
    assert_eq!(
        drained[10],
        SceneScriptCommand::SetPersistAcrossScenes {
            entity_bits: ent_bits,
            persist: true,
            policy: PersistPolicy::AllowDuplicateRemap,
        }
    );
    assert_eq!(
        drained[15],
        SceneScriptCommand::SetTravelParam {
            key: "door".to_owned(),
            value: SessionValue::String("boss".to_owned()),
        }
    );
    let _ = _bus;
}

#[test]
fn rhai_scene_hooks_preserve_i64_max_and_stubs_expose_all_symbols() {
    let mut world = World::new();
    let entity = world.spawn(());
    let ent_bits = entity.to_bits().get();

    let script = r#"
        fn on_awake(self_ent) {
            log_info("awake");
        }
        fn on_scene_unloading(h, name) {
            log_info(`unloading:${h}:${name}`);
        }
        fn on_destroy(self_ent) {
            log_info("destroy");
        }
        fn on_scene_unloaded(h, name) {
            log_info(`unloaded:${h}:${name}`);
        }
        fn on_scene_loaded(h, name, mode) {
            log_info(`loaded:${h}:${name}:${mode}`);
        }
        fn on_active_scene_changed(prev, next) {
            log_info(`active:${prev}>${next}`);
        }
        fn on_scene_load_failed(op_id, target, err) {
            log_info(`failed:${op_id}:${target}:${err}`);
        }
    "#;

    let mut backend = RhaiBackend::new();
    backend
        .load_module("hooks.rhai", script.as_bytes())
        .expect("compile");
    let mut inst = backend
        .instantiate("hooks.rhai", ent_bits, 1)
        .expect("instantiate");
    assert!(inst.wants_awake_hook());

    let mut host = TestHostBuffers::new(seeded_extensions());
    {
        let mut ctx = host.context(&world, ent_bits);
        inst.invoke_extension_hook(
            &SceneScriptEvent::Unloading {
                handle: SceneHandle(MAX_SAFE_I64_SCENE_ID),
                name: "A".to_owned(),
            },
            &mut ctx,
        )
        .expect("unloading");
        inst.invoke_lifecycle(ScriptLifecyclePhase::Destroy, &mut ctx)
            .expect("destroy");
        inst.invoke_extension_hook(
            &SceneScriptEvent::Unloaded {
                handle: SceneHandle(MAX_SAFE_I64_SCENE_ID),
                name: "A".to_owned(),
            },
            &mut ctx,
        )
        .expect("unloaded");
        inst.invoke_extension_hook(
            &EntityAwakeEvent {
                entity_bits: ent_bits,
            },
            &mut ctx,
        )
        .expect("awake");
        inst.invoke_extension_hook(
            &SceneScriptEvent::Loaded {
                handle: SceneHandle(3),
                name: "B".to_owned(),
                mode: SceneLoadMode::Additive,
            },
            &mut ctx,
        )
        .expect("loaded");
        inst.invoke_extension_hook(
            &SceneScriptEvent::ActiveSceneChanged {
                prev: SceneHandle(MAX_SAFE_I64_SCENE_ID),
                next: SceneHandle(3),
            },
            &mut ctx,
        )
        .expect("active");
        inst.invoke_extension_hook(
            &SceneScriptEvent::LoadFailed {
                op_id: SceneOpId(MAX_SAFE_I64_SCENE_ID),
                target: "Bad".to_owned(),
                error_code: SceneErrorCode::DecodeFailed,
            },
            &mut ctx,
        )
        .expect("failed");
    }

    let messages: Vec<&str> = host.logs.iter().map(|l| l.message.as_str()).collect();
    assert_eq!(
        messages,
        vec![
            format!("unloading:{}:A", i64::MAX),
            "destroy".to_owned(),
            format!("unloaded:{}:A", i64::MAX),
            "awake".to_owned(),
            "loaded:3:B:additive".to_owned(),
            format!("active:{}>3", i64::MAX),
            format!("failed:{}:Bad:decode_failed", i64::MAX),
        ]
    );

    // Confirm generated `aeon_api.rhai` stub advertises all new scene APIs and hook signatures.
    let tmp = std::env::temp_dir().join(format!("aeon_rhai_scene_stub_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let paths = generate_rhai_workspace_stubs(&tmp).expect("generate stubs");
    let stub = std::fs::read_to_string(&paths.api_stub_path).expect("read stub");
    for sym in [
        "fn scene_load(target)",
        "fn scene_load_additive(target)",
        "fn scene_load_async(target, additive, allow_activation)",
        "fn scene_load_via_transition(target)",
        "fn scene_reload()",
        "fn scene_unload(scene_handle)",
        "fn scene_set_active(scene_handle)",
        "fn scene_allow_activation(op_id, allow)",
        "fn scene_cancel(op_id)",
        "fn scene_op_progress(op_id)",
        "fn scene_op_state(op_id)",
        "fn scene_op_is_ready(op_id)",
        "fn scene_current_name()",
        "fn scene_current_path()",
        "fn scene_current_handle()",
        "fn scene_loaded_count()",
        "fn scene_is_loaded(name_or_path)",
        "fn scene_dont_destroy_on_load(entity)",
        "fn scene_set_persistent(entity, persist, unique_by_guid)",
        "fn scene_move_entity(entity, scene_handle)",
        "fn session_set(key, val)",
        "fn session_get(key, default)",
        "fn session_has(key)",
        "fn session_remove(key)",
        "fn session_clear()",
        "fn scene_set_travel_param(key, val)",
        "fn scene_get_travel_param(key, default)",
        "on_scene_unloading",
        "on_destroy",
        "on_scene_unloaded",
        "on_awake",
        "on_scene_loaded",
        "on_active_scene_changed",
        "on_scene_load_failed",
    ] {
        assert!(stub.contains(sym), "missing stub symbol: {sym}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn rhai_scene_covers_aliases_arities_kv_types_persistent_reject_and_bounds() {
    let mut world = World::new();
    let entity = world.spawn(());
    let ent_bits = entity.to_bits().get();

    let script = r#"
        fn ae_on_awake() {
            log_info("ae_awake_0");
        }
        fn ae_on_destroy() {
            log_info("ae_destroy_0");
        }
        fn ae_on_scene_loaded(self_ent, h, name, mode) {
            log_info(`ae_loaded_4:${h}:${name}:${mode}`);
        }
        fn on_start(self_ent) {
            let prog = scene_op_progress(1);
            if prog < 0.89 || prog > 0.91 {
                throw `unexpected progress: ${prog}`;
            }
            if scene_op_progress(-1) != 0.0 || scene_op_progress(999) != 0.0 {
                throw "invalid op progress must return 0.0";
            }
            // Persistent handle (1) must be rejected on unload and set_active.
            if scene_unload(1) != 0 || scene_set_active(1) {
                throw "PERSISTENT handle must be rejected";
            }
            // Negative and huge build indices must fail safely.
            if scene_load(-1) != 0 || scene_load(9223372036854775807) != 0 {
                throw "out-of-range build_index must return 0";
            }
            // Oversized key (> 128 B) must be rejected (value > 65_536 B is already blocked by
            // Rhai's own `max_string_bytes` sandbox quota and tested at the core sanitizer layer).
            let long_key = "k";
            for i in 0..8 { long_key += long_key; } // 256 bytes
            if session_set(long_key, 1) || session_set("bad\nkey", 1) {
                throw "oversized/control key must be rejected";
            }
            // Invalid entity bits (0) must be rejected cleanly.
            let null_ent = entity_invalid();
            if scene_dont_destroy_on_load(null_ent) || scene_set_persistent(null_ent, true, true) || scene_move_entity(null_ent, 2) {
                throw "invalid entity handle must be rejected";
            }
            // Round-trip all supported dynamic value types and disable persist flag.
            scene_set_persistent(self_ent, false, true);
            session_set("b_flag", true);
            session_set("f_val", 2.5);
            session_set("v_pos", vec3(1.0, 2.0, 3.0));
            let raw = blob(0);
            raw.push(1); raw.push(2); raw.push(3);
            session_set("raw_blob", raw);
            scene_set_travel_param("tb", true);
            scene_set_travel_param("tf", 3.5);
            scene_set_travel_param("tv", vec3(4.0, 5.0, 6.0));
            let tr = blob(0);
            tr.push(7); tr.push(8);
            scene_set_travel_param("tr", tr);
        }
    "#;

    let mut backend = RhaiBackend::new();
    backend
        .load_module("scene_edges.rhai", script.as_bytes())
        .expect("compile edge script");
    let mut inst = backend
        .instantiate("scene_edges.rhai", ent_bits, 1)
        .expect("instantiate edge script");
    assert!(inst.wants_awake_hook());

    let mut host = TestHostBuffers::new(seeded_extensions());
    {
        let mut ctx = host.context(&world, ent_bits);
        inst.invoke_extension_hook(
            &EntityAwakeEvent {
                entity_bits: ent_bits,
            },
            &mut ctx,
        )
        .expect("ae_on_awake 0-arg");
        inst.invoke_lifecycle(ScriptLifecyclePhase::Destroy, &mut ctx)
            .expect("ae_on_destroy 0-arg");
        inst.invoke_extension_hook(
            &SceneScriptEvent::Loaded {
                handle: SceneHandle(5),
                name: "Boss".to_owned(),
                mode: SceneLoadMode::Single,
            },
            &mut ctx,
        )
        .expect("ae_on_scene_loaded 4-arg");
        inst.invoke_lifecycle(ScriptLifecyclePhase::Start, &mut ctx)
            .expect("on_start edges");
    }

    let logs: Vec<&str> = host.logs.iter().map(|l| l.message.as_str()).collect();
    assert_eq!(
        logs,
        vec!["ae_awake_0", "ae_destroy_0", "ae_loaded_4:5:Boss:single"]
    );

    let cmds = host.ext_commands.drain::<SceneScriptCommand>();
    assert_eq!(cmds.len(), 9);
    assert_eq!(
        cmds[0],
        SceneScriptCommand::SetPersistAcrossScenes {
            entity_bits: ent_bits,
            persist: false,
            policy: PersistPolicy::UniqueBySourceGuid,
        }
    );
    assert_eq!(
        cmds[1],
        SceneScriptCommand::SessionSet {
            key: "b_flag".to_owned(),
            value: SessionValue::Bool(true),
        }
    );
    assert_eq!(
        cmds[2],
        SceneScriptCommand::SessionSet {
            key: "f_val".to_owned(),
            value: SessionValue::Float(2.5),
        }
    );
    assert_eq!(
        cmds[3],
        SceneScriptCommand::SessionSet {
            key: "v_pos".to_owned(),
            value: SessionValue::Vec3([1.0, 2.0, 3.0]),
        }
    );
    assert_eq!(
        cmds[4],
        SceneScriptCommand::SessionSet {
            key: "raw_blob".to_owned(),
            value: SessionValue::Bytes(vec![1, 2, 3]),
        }
    );
    assert_eq!(
        cmds[5],
        SceneScriptCommand::SetTravelParam {
            key: "tb".to_owned(),
            value: SessionValue::Bool(true),
        }
    );
    assert_eq!(
        cmds[6],
        SceneScriptCommand::SetTravelParam {
            key: "tf".to_owned(),
            value: SessionValue::Float(3.5),
        }
    );
    assert_eq!(
        cmds[7],
        SceneScriptCommand::SetTravelParam {
            key: "tv".to_owned(),
            value: SessionValue::Vec3([4.0, 5.0, 6.0]),
        }
    );
    assert_eq!(
        cmds[8],
        SceneScriptCommand::SetTravelParam {
            key: "tr".to_owned(),
            value: SessionValue::Bytes(vec![7, 8]),
        }
    );
}
