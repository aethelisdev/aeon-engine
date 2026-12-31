// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cross-backend (`Wasmi` + `Wasmtime`) parity tests for scene lifecycle C-ABI bindings, lossless
//! `i64` handle/op ID roundtrips, canonical extension hooks, and OOB / invalid UTF-8 rejections.

use ae_ecs::World;
use ae_plugin_api::{MAX_SAFE_I64_SCENE_ID, PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};
use ae_scripting::host_bridge::ScriptPropertyLookup;
use ae_scripting::{
    EntityAwakeEvent, ExtensionCommandQueue, ExtensionReadRegistry, HostScheduler,
    PlayerLookupCache, SceneErrorCode, SceneOpSnapshot, SceneOpState, SceneReadCache,
    SceneScriptCommand, SceneScriptEvent, SceneSummary, SceneTargetRef, ScriptBackend,
    ScriptDirectOutput, ScriptHostContext, ScriptLifecyclePhase, ScriptReadView, SessionStore,
    SessionValue, SymbolInterner,
};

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

fn parity_guest_wasm() -> Vec<u8> {
    let wat = r#"
        (module
          (import "aeon" "ae_scene_load" (func $load (param i32 i32) (result i64)))
          (import "aeon" "ae_scene_load_additive" (func $load_add (param i32 i32) (result i64)))
          (import "aeon" "ae_scene_load_async_index" (func $load_async_idx (param i32 i32 i32) (result i64)))
          (import "aeon" "ae_scene_load_via_transition" (func $load_tr (param i32 i32) (result i64)))
          (import "aeon" "ae_scene_reload" (func $reload (result i64)))
          (import "aeon" "ae_scene_unload" (func $unload (param i64) (result i64)))
          (import "aeon" "ae_scene_set_active" (func $set_active (param i64) (result i32)))
          (import "aeon" "ae_scene_allow_activation" (func $allow (param i64 i32) (result i32)))
          (import "aeon" "ae_scene_cancel" (func $cancel (param i64) (result i32)))
          (import "aeon" "ae_scene_op_state" (func $op_state (param i64) (result i32)))
          (import "aeon" "ae_scene_op_is_ready" (func $op_ready (param i64) (result i32)))
          (import "aeon" "ae_scene_current_handle" (func $cur_handle (result i64)))
          (import "aeon" "ae_scene_loaded_count" (func $loaded_count (result i32)))
          (import "aeon" "ae_scene_is_loaded" (func $is_loaded (param i32 i32) (result i32)))
          (import "aeon" "ae_scene_dont_destroy_on_load" (func $persist (param i64) (result i32)))
          (import "aeon" "ae_scene_set_persistent" (func $set_persist (param i64 i32 i32) (result i32)))
          (import "aeon" "ae_scene_move_entity" (func $move_ent (param i64 i64) (result i32)))
          (import "aeon" "ae_session_set_int" (func $set_int (param i32 i32 i64) (result i32)))
          (import "aeon" "ae_session_get_int" (func $get_int (param i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_has" (func $has (param i32 i32) (result i32)))
          (import "aeon" "ae_session_remove" (func $remove (param i32 i32) (result i32)))
          (import "aeon" "ae_session_clear" (func $clear))
          (import "aeon" "ae_scene_set_travel_string" (func $set_travel (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_scene_get_travel_string" (func $get_travel (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_log_at" (func $log (param i32 i32 i32 i32 i32 i32)))

          (memory (export "memory") 1)
          (data (i32.const 64) "Episode2")
          (data (i32.const 80) "Content/Worlds/hud.aeworld")
          (data (i32.const 112) "Episode3")
          (data (i32.const 128) "../escape.aeworld")
          (data (i32.const 160) "last_hp")
          (data (i32.const 176) "score")
          (data (i32.const 192) "spawn")
          (data (i32.const 208) "door")
          (data (i32.const 224) "boss")
          (data (i32.const 240) "episode1")
          (data (i32.const 256) "\ff\fe")

          (func (export "ae_on_start") (param $ent i64)
            (local $op3 i64)
            ;; Verify read cache values.
            (if (i64.ne (call $cur_handle) (i64.const 2)) (then (unreachable)))
            (if (i32.ne (call $loaded_count) (i32.const 1)) (then (unreachable)))
            (if (i32.ne (call $is_loaded (i32.const 240) (i32.const 8)) (i32.const 1)) (then (unreachable)))
            (if (i32.ne (call $op_state (i64.const 1)) (i32.const 2)) (then (unreachable)))
            (if (i32.ne (call $op_ready (i64.const 1)) (i32.const 1)) (then (unreachable)))
            (if (i32.ne (call $has (i32.const 160) (i32.const 7)) (i32.const 1)) (then (unreachable)))
            (if (i32.ne (call $get_int (i32.const 160) (i32.const 7) (i32.const 512)) (i32.const 1)) (then (unreachable)))
            (if (i64.ne (i64.load (i32.const 512)) (i64.const 42)) (then (unreachable)))
            (if (i32.ne (call $get_travel (i32.const 192) (i32.const 5) (i32.const 528) (i32.const 32)) (i32.const 5)) (then (unreachable)))

            ;; Allocate lossless monotonic op IDs (2..=7).
            (if (i64.ne (call $load (i32.const 64) (i32.const 8)) (i64.const 2)) (then (unreachable)))
            (if (i64.ne (call $load_add (i32.const 80) (i32.const 26)) (i64.const 3)) (then (unreachable)))
            (local.set $op3 (call $load_async_idx (i32.const 3) (i32.const 0) (i32.const 0)))
            (if (i64.ne (local.get $op3) (i64.const 4)) (then (unreachable)))
            (if (i64.ne (call $load_tr (i32.const 112) (i32.const 8)) (i64.const 5)) (then (unreachable)))
            (if (i64.ne (call $reload) (i64.const 6)) (then (unreachable)))
            (if (i64.ne (call $unload (i64.const 2)) (i64.const 7)) (then (unreachable)))

            ;; Negative checks: traversal, invalid UTF-8, OOB, negative handle.
            (if (i64.ne (call $load (i32.const 128) (i32.const 17)) (i64.const 0)) (then (unreachable)))
            (if (i64.ne (call $load (i32.const 256) (i32.const 2)) (i64.const 0)) (then (unreachable)))
            (if (i64.ne (call $load (i32.const 99999) (i32.const 16)) (i64.const 0)) (then (unreachable)))
            (if (i64.ne (call $unload (i64.const -5)) (i64.const 0)) (then (unreachable)))
            (if (i32.ne (call $is_loaded (i32.const 99999) (i32.const 4)) (i32.const -2)) (then (unreachable)))
            (if (i32.ne (call $get_int (i32.const 160) (i32.const 7) (i32.const 99999)) (i32.const -2)) (then (unreachable)))
            (if (i32.ne (call $set_int (i32.const 256) (i32.const 2) (i64.const 1)) (i32.const 0)) (then (unreachable)))

            ;; Emit identical sync command sequence as Rhai test.
            (drop (call $set_active (i64.const 2)))
            (drop (call $allow (local.get $op3) (i32.const 1)))
            (drop (call $cancel (local.get $op3)))
            (drop (call $persist (local.get $ent)))
            (drop (call $set_persist (local.get $ent) (i32.const 1) (i32.const 0)))
            (drop (call $move_ent (local.get $ent) (i64.const 2)))
            (drop (call $set_int (i32.const 176) (i32.const 5) (i64.const 9001)))
            (drop (call $remove (i32.const 160) (i32.const 7)))
            (call $clear)
            (drop (call $set_travel (i32.const 208) (i32.const 4) (i32.const 224) (i32.const 4)))
          )

          (func (export "ae_on_awake") (param $ent i64)
            (call $log (i32.const 0) (i32.const 192) (i32.const 5) (i32.const 0) (i32.const 0) (i32.const 0))
          )
          (func (export "ae_on_destroy") (param $ent i64)
            (call $log (i32.const 0) (i32.const 160) (i32.const 7) (i32.const 0) (i32.const 0) (i32.const 0))
          )
          (func (export "ae_on_scene_unloading") (param $ent i64) (param $h i64) (param $ptr i32) (param $len i32)
            (if (i64.ne (local.get $h) (i64.const 9223372036854775807)) (then (unreachable)))
            (call $log (i32.const 0) (local.get $ptr) (local.get $len) (i32.const 0) (i32.const 0) (i32.const 0))
          )
          (func (export "ae_on_scene_unloaded") (param $ent i64) (param $h i64) (param $ptr i32) (param $len i32)
            (if (i64.ne (local.get $h) (i64.const 9223372036854775807)) (then (unreachable)))
            (call $log (i32.const 0) (local.get $ptr) (local.get $len) (i32.const 0) (i32.const 0) (i32.const 0))
          )
          (func (export "ae_on_scene_loaded") (param $ent i64) (param $h i64) (param $ptr i32) (param $len i32) (param $mode i32)
            (if (i32.ne (local.get $mode) (i32.const 1)) (then (unreachable)))
            (call $log (i32.const 0) (local.get $ptr) (local.get $len) (i32.const 0) (i32.const 0) (i32.const 0))
          )
          (func (export "ae_on_active_scene_changed") (param $ent i64) (param $prev i64) (param $next i64)
            (if (i64.ne (local.get $prev) (i64.const 9223372036854775807)) (then (unreachable)))
            (if (i64.ne (local.get $next) (i64.const 3)) (then (unreachable)))
            (call $log (i32.const 0) (i32.const 176) (i32.const 5) (i32.const 0) (i32.const 0) (i32.const 0))
          )
          (func (export "ae_on_scene_load_failed") (param $ent i64) (param $op_id i64) (param $ptr i32) (param $len i32) (param $code i32)
            (if (i64.ne (local.get $op_id) (i64.const 9223372036854775807)) (then (unreachable)))
            (if (i32.ne (local.get $code) (i32.const 2)) (then (unreachable)))
            (call $log (i32.const 0) (local.get $ptr) (local.get $len) (i32.const 0) (i32.const 0) (i32.const 0))
          )
        )
    "#;
    wat::parse_str(wat).expect("valid wat")
}

fn exercise_backend(backend: &mut dyn ScriptBackend) -> (Vec<SceneScriptCommand>, Vec<String>) {
    let wasm = parity_guest_wasm();
    backend
        .load_module("scene_parity.wasm", &wasm)
        .expect("load wasm");
    let mut world = World::new();
    let entity = world.spawn(());
    let ent_bits = entity.to_bits().get();
    let mut inst = backend
        .instantiate("scene_parity.wasm", ent_bits, 1)
        .expect("instantiate");
    assert!(inst.wants_awake_hook());

    let extensions = seeded_extensions();
    let props = EmptyProps;
    let mut symbols = SymbolInterner::new();
    let mut scheduler = HostScheduler::new();
    let mut commands = Vec::new();
    let mut ext_commands = ExtensionCommandQueue::new();
    let mut debug_shapes = Vec::new();
    let mut logs = Vec::new();
    let mut pending_calls = Vec::new();

    {
        let mut ctx = ScriptHostContext::direct(
            ScriptReadView {
                world: &world,
                physics: None,
                input: None,
                properties: &props,
                global_symbols: None,
                extensions: Some(&extensions),
                player_cache: PlayerLookupCache::Uncached,
                delta_time: 1.0 / 60.0,
                fixed_delta_time: 1.0 / 60.0,
                total_time: 1.0,
                frame_count: 1,
                self_entity_bits: ent_bits,
                self_attachment_id: 1,
                self_lane_idx: 0,
            },
            ScriptDirectOutput {
                symbols: &mut symbols,
                scheduler: &mut scheduler,
                commands: &mut commands,
                ext_commands: &mut ext_commands,
                debug_shapes: &mut debug_shapes,
                logs: &mut logs,
                pending_calls: &mut pending_calls,
            },
        );
        inst.invoke_lifecycle(ScriptLifecyclePhase::Start, &mut ctx)
            .expect("ae_on_start");
        inst.invoke_extension_hook(
            &SceneScriptEvent::Unloading {
                handle: SceneHandle(MAX_SAFE_I64_SCENE_ID),
                name: "SceneA".to_owned(),
            },
            &mut ctx,
        )
        .expect("unloading");
        inst.invoke_lifecycle(ScriptLifecyclePhase::Destroy, &mut ctx)
            .expect("destroy");
        inst.invoke_extension_hook(
            &SceneScriptEvent::Unloaded {
                handle: SceneHandle(MAX_SAFE_I64_SCENE_ID),
                name: "SceneA".to_owned(),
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
                name: "SceneB".to_owned(),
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
                target: "BadScene".to_owned(),
                error_code: SceneErrorCode::DecodeFailed,
            },
            &mut ctx,
        )
        .expect("failed");
    }

    let cmds = ext_commands.drain::<SceneScriptCommand>();
    let log_msgs = logs.into_iter().map(|l| l.message).collect();
    (cmds, log_msgs)
}

#[cfg(feature = "backend-wasmi")]
#[test]
fn wasmi_scene_bindings_hooks_and_negative_guards_work() {
    let mut wasmi = crate::WasmiBackend::default();
    let (cmds, logs) = exercise_backend(&mut wasmi);
    assert_eq!(cmds.len(), 16);
    assert_eq!(
        cmds[0],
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
        cmds[9],
        SceneScriptCommand::SetPersistAcrossScenes {
            entity_bits: match cmds[9] {
                SceneScriptCommand::SetPersistAcrossScenes { entity_bits, .. } => entity_bits,
                _ => 0,
            },
            persist: true,
            policy: PersistPolicy::UniqueBySourceGuid,
        }
    );
    assert_eq!(
        logs,
        vec![
            "SceneA", "last_hp", "SceneA", "spawn", "SceneB", "score", "BadScene"
        ]
    );
}

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
#[test]
fn wasmi_and_wasmtime_produce_bit_exact_scene_commands_and_hooks() {
    let mut wasmi = crate::WasmiBackend::default();
    let mut wasmtime = crate::WasmtimeBackend::default();
    let (wasmi_cmds, wasmi_logs) = exercise_backend(&mut wasmi);
    let (wasmtime_cmds, wasmtime_logs) = exercise_backend(&mut wasmtime);
    assert_eq!(wasmi_cmds, wasmtime_cmds);
    assert_eq!(wasmi_logs, wasmtime_logs);
}

fn extended_guest_wasm() -> Vec<u8> {
    let wat = r#"
        (module
          (import "aeon" "ae_scene_load" (func $load (param i32 i32) (result i64)))
          (import "aeon" "ae_scene_load_index" (func $load_idx (param i32) (result i64)))
          (import "aeon" "ae_scene_load_additive_index" (func $load_add_idx (param i32) (result i64)))
          (import "aeon" "ae_scene_load_async" (func $load_async (param i32 i32 i32 i32) (result i64)))
          (import "aeon" "ae_scene_load_via_transition_index" (func $load_tr_idx (param i32) (result i64)))
          (import "aeon" "ae_scene_unload" (func $unload (param i64) (result i64)))
          (import "aeon" "ae_scene_set_active" (func $set_active (param i64) (result i32)))
          (import "aeon" "ae_scene_op_progress" (func $op_progress (param i64) (result f32)))
          (import "aeon" "ae_scene_current_name" (func $cur_name (param i32 i32) (result i32)))
          (import "aeon" "ae_scene_current_path" (func $cur_path (param i32 i32) (result i32)))
          (import "aeon" "ae_session_set_bool" (func $s_set_b (param i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_set_float" (func $s_set_f (param i32 i32 f64) (result i32)))
          (import "aeon" "ae_session_set_vec3" (func $s_set_v (param i32 i32 f32 f32 f32) (result i32)))
          (import "aeon" "ae_session_set_string" (func $s_set_s (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_set_bytes" (func $s_set_raw (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_scene_set_travel_bool" (func $t_set_b (param i32 i32 i32) (result i32)))
          (import "aeon" "ae_scene_set_travel_int" (func $t_set_i (param i32 i32 i64) (result i32)))
          (import "aeon" "ae_scene_set_travel_float" (func $t_set_f (param i32 i32 f64) (result i32)))
          (import "aeon" "ae_scene_set_travel_vec3" (func $t_set_v (param i32 i32 f32 f32 f32) (result i32)))
          (import "aeon" "ae_scene_set_travel_bytes" (func $t_set_raw (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_get_bool" (func $s_get_b (param i32 i32) (result i32)))
          (import "aeon" "ae_session_get_float" (func $s_get_f (param i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_get_vec3" (func $s_get_v (param i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_get_string" (func $s_get_s (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_get_bytes" (func $s_get_raw (param i32 i32 i32 i32) (result i32)))

          (memory (export "memory") 1)
          (data (i32.const 32) "Episode2")
          (data (i32.const 48) "k_b")
          (data (i32.const 56) "k_f")
          (data (i32.const 64) "k_v")
          (data (i32.const 72) "k_s")
          (data (i32.const 80) "k_r")
          (data (i32.const 96) "hello")
          (data (i32.const 112) "\01\02\03")
          (data (i32.const 128) "k_i")

          (func (export "ae_on_start") (param $ent i64)
            (local $p f32)
            ;; Current name / path: normal, overflow (-2), and buffer larger than 512 bytes.
            (if (i32.ne (call $cur_name (i32.const 512) (i32.const 32)) (i32.const 8)) (then (unreachable)))
            (if (i32.ne (call $cur_name (i32.const 512) (i32.const 4)) (i32.const -2)) (then (unreachable)))
            (if (i32.ne (call $cur_name (i32.const 1024) (i32.const 1024)) (i32.const 8)) (then (unreachable)))
            (if (i32.ne (call $cur_path (i32.const 512) (i32.const 64)) (i32.const 26)) (then (unreachable)))
            (if (i32.ne (call $cur_path (i32.const 512) (i32.const 4)) (i32.const -2)) (then (unreachable)))

            ;; Op progress valid and invalid IDs.
            (local.set $p (call $op_progress (i64.const 1)))
            (if (f32.lt (local.get $p) (f32.const 0.89)) (then (unreachable)))
            (if (f32.gt (local.get $p) (f32.const 0.91)) (then (unreachable)))
            (if (f32.ne (call $op_progress (i64.const -1)) (f32.const 0.0)) (then (unreachable)))
            (if (f32.ne (call $op_progress (i64.const 999)) (f32.const 0.0)) (then (unreachable)))

            ;; PERSISTENT handle (1) must be rejected on unload and set_active.
            (if (i64.ne (call $unload (i64.const 1)) (i64.const 0)) (then (unreachable)))
            (if (i32.ne (call $set_active (i64.const 1)) (i32.const 0)) (then (unreachable)))

            ;; Index overloads and string async overload.
            (if (i64.ne (call $load_idx (i32.const 2)) (i64.const 2)) (then (unreachable)))
            (if (i64.ne (call $load_add_idx (i32.const 3)) (i64.const 3)) (then (unreachable)))
            (if (i64.ne (call $load_tr_idx (i32.const 4)) (i64.const 4)) (then (unreachable)))
            (if (i64.ne (call $load_async (i32.const 32) (i32.const 8) (i32.const 1) (i32.const 0)) (i64.const 5)) (then (unreachable)))

            ;; Read all KV types from seeded SessionStore.
            (if (i32.ne (call $s_get_b (i32.const 48) (i32.const 3)) (i32.const 1)) (then (unreachable)))
            (if (i32.ne (call $s_get_f (i32.const 56) (i32.const 3) (i32.const 256)) (i32.const 1)) (then (unreachable)))
            (if (i32.ne (call $s_get_v (i32.const 64) (i32.const 3) (i32.const 272)) (i32.const 1)) (then (unreachable)))
            (if (i32.ne (call $s_get_s (i32.const 72) (i32.const 3) (i32.const 288) (i32.const 32)) (i32.const 5)) (then (unreachable)))
            (if (i32.ne (call $s_get_raw (i32.const 80) (i32.const 3) (i32.const 320) (i32.const 16)) (i32.const 3)) (then (unreachable)))

            ;; Write all KV types for both session and travel.
            (drop (call $s_set_b (i32.const 48) (i32.const 3) (i32.const 1)))
            (drop (call $s_set_f (i32.const 56) (i32.const 3) (f64.const 2.5)))
            (drop (call $s_set_v (i32.const 64) (i32.const 3) (f32.const 1.0) (f32.const 2.0) (f32.const 3.0)))
            (drop (call $s_set_s (i32.const 72) (i32.const 3) (i32.const 96) (i32.const 5)))
            (drop (call $s_set_raw (i32.const 80) (i32.const 3) (i32.const 112) (i32.const 3)))
            (drop (call $t_set_b (i32.const 48) (i32.const 3) (i32.const 0)))
            (drop (call $t_set_i (i32.const 128) (i32.const 3) (i64.const 7)))
            (drop (call $t_set_f (i32.const 56) (i32.const 3) (f64.const 3.5)))
            (drop (call $t_set_v (i32.const 64) (i32.const 3) (f32.const 4.0) (f32.const 5.0) (f32.const 6.0)))
            (drop (call $t_set_raw (i32.const 80) (i32.const 3) (i32.const 112) (i32.const 3)))
          )
        )
    "#;
    wat::parse_str(wat).expect("valid extended wat")
}

fn seeded_extended_extensions() -> ExtensionReadRegistry {
    let mut cache = SceneReadCache::new();
    cache.set_active_scene(SceneHandle(2), "Episode1", "Content/Worlds/ep1.aeworld");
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
        .set("k_b".to_owned(), SessionValue::Bool(true))
        .expect("b");
    store
        .set("k_f".to_owned(), SessionValue::Float(2.5))
        .expect("f");
    store
        .set("k_v".to_owned(), SessionValue::Vec3([1.0, 2.0, 3.0]))
        .expect("v");
    store
        .set("k_s".to_owned(), SessionValue::String("hello".to_owned()))
        .expect("s");
    store
        .set("k_r".to_owned(), SessionValue::Bytes(vec![1, 2, 3]))
        .expect("r");
    cache.replace_session_from_store(&store);
    let mut reg = ExtensionReadRegistry::new();
    reg.insert(cache);
    reg
}

fn run_single_wasm_start(
    backend: &mut dyn ScriptBackend,
    wasm: &[u8],
    extensions: ExtensionReadRegistry,
) -> Vec<SceneScriptCommand> {
    backend.load_module("ext.wasm", wasm).expect("load wasm");
    let mut world = World::new();
    let entity = world.spawn(());
    let ent_bits = entity.to_bits().get();
    let mut inst = backend
        .instantiate("ext.wasm", ent_bits, 1)
        .expect("instantiate");
    let props = EmptyProps;
    let mut symbols = SymbolInterner::new();
    let mut scheduler = HostScheduler::new();
    let mut commands = Vec::new();
    let mut ext_commands = ExtensionCommandQueue::new();
    let mut debug_shapes = Vec::new();
    let mut logs = Vec::new();
    let mut pending_calls = Vec::new();
    let mut ctx = ScriptHostContext::direct(
        ScriptReadView {
            world: &world,
            physics: None,
            input: None,
            properties: &props,
            global_symbols: None,
            extensions: Some(&extensions),
            player_cache: PlayerLookupCache::Uncached,
            delta_time: 1.0 / 60.0,
            fixed_delta_time: 1.0 / 60.0,
            total_time: 1.0,
            frame_count: 1,
            self_entity_bits: ent_bits,
            self_attachment_id: 1,
            self_lane_idx: 0,
        },
        ScriptDirectOutput {
            symbols: &mut symbols,
            scheduler: &mut scheduler,
            commands: &mut commands,
            ext_commands: &mut ext_commands,
            debug_shapes: &mut debug_shapes,
            logs: &mut logs,
            pending_calls: &mut pending_calls,
        },
    );
    inst.invoke_lifecycle(ScriptLifecyclePhase::Start, &mut ctx)
        .expect("ae_on_start");
    ext_commands.drain::<SceneScriptCommand>()
}

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
#[test]
fn wasmi_and_wasmtime_cover_all_kv_overloads_progress_and_persistent_reject() {
    let wasm = extended_guest_wasm();
    let mut wasmi = crate::WasmiBackend::default();
    let mut wasmtime = crate::WasmtimeBackend::default();
    let wasmi_cmds = run_single_wasm_start(&mut wasmi, &wasm, seeded_extended_extensions());
    let wasmtime_cmds = run_single_wasm_start(&mut wasmtime, &wasm, seeded_extended_extensions());
    assert_eq!(wasmi_cmds.len(), 14);
    assert_eq!(wasmi_cmds, wasmtime_cmds);
}

#[cfg(all(feature = "backend-wasmi", feature = "backend-wasmtime"))]
#[test]
fn wasmi_and_wasmtime_enforce_tight_max_string_bytes_limit() {
    let wat = r#"
        (module
          (import "aeon" "ae_scene_load" (func $load (param i32 i32) (result i64)))
          (import "aeon" "ae_session_set_string" (func $s_set_s (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_set_bytes" (func $s_set_r (param i32 i32 i32 i32) (result i32)))
          (import "aeon" "ae_session_remove" (func $s_rm (param i32 i32) (result i32)))
          (memory (export "memory") 1)
          (data (i32.const 16) "123456789")
          (data (i32.const 32) "ok")
          (func (export "ae_on_start") (param $ent i64)
            (if (i64.ne (call $load (i32.const 16) (i32.const 9)) (i64.const 0)) (then (unreachable)))
            (if (i32.ne (call $s_set_s (i32.const 32) (i32.const 2) (i32.const 16) (i32.const 9)) (i32.const 0)) (then (unreachable)))
            (if (i32.ne (call $s_set_r (i32.const 32) (i32.const 2) (i32.const 16) (i32.const 9)) (i32.const 0)) (then (unreachable)))
            (if (i32.ne (call $s_rm (i32.const 16) (i32.const 9)) (i32.const 0)) (then (unreachable)))
            (if (i32.ne (call $s_set_s (i32.const 32) (i32.const 2) (i32.const 32) (i32.const 2)) (i32.const 1)) (then (unreachable)))
          )
        )
    "#;
    let wasm = wat::parse_str(wat).expect("valid limits wat");
    let limits = crate::WasmSandboxLimits {
        max_string_bytes: 8,
        ..crate::WasmSandboxLimits::default()
    };
    let mut wasmi = crate::WasmiBackend::with_limits(limits);
    let mut wasmtime = crate::WasmtimeBackend::with_limits_and_tuning(
        limits,
        crate::WasmtimeVirtualMemoryTuning::default(),
    );
    let wasmi_cmds = run_single_wasm_start(&mut wasmi, &wasm, seeded_extensions());
    let wasmtime_cmds = run_single_wasm_start(&mut wasmtime, &wasm, seeded_extensions());
    assert_eq!(wasmi_cmds.len(), 1);
    assert_eq!(wasmi_cmds, wasmtime_cmds);
}
