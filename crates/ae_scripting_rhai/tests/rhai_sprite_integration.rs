// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai `SpriteRenderer` 10-field read/write symmetry, HDR RGB/Alpha tint clamping,
//! non-blocking texture fallback preservation, `1 ↔ N` parallel lane isolation, workspace
//! stub completeness, and automated Rhai ↔ WASM output parity tests.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    AssetHandle, Position, ScriptAttachment, ScriptLanguageKind, ScriptStack, ScriptTag,
    SpriteDrawMode,
};
use ae_scripting::{
    ResolvedSpriteTexture, ScriptBackend, ScriptLogLevel, ScriptManager, ScriptTickInputs,
    SpriteReadCache, SpriteScriptCommand, SpriteSnapshot, SpriteTextureResolver,
    decode_asset_handle_u64,
};
use ae_scripting_rhai::{RhaiBackend, generate_rhai_workspace_stubs};
use ae_scripting_wasm::WasmiBackend;
use std::fs;
use std::path::Path;
use std::sync::Arc;

const INITIAL_TEX_ID: u64 = (1_u64 << 32) | 100;
const HERO_TEX_ID: u64 = (1_u64 << 32) | 777;

fn hero_handle() -> AssetHandle {
    decode_asset_handle_u64(HERO_TEX_ID).expect("valid non-null hero handle")
}

struct TestTextureResolver {
    loaded: Vec<(&'static str, AssetHandle, u64)>,
}

impl SpriteTextureResolver for TestTextureResolver {
    fn resolve_or_queue_texture(&self, asset_path: &str) -> Option<ResolvedSpriteTexture> {
        self.loaded.iter().find_map(|&(path, handle, id)| {
            (path == asset_path).then_some(ResolvedSpriteTexture {
                handle,
                texture_id: id,
            })
        })
    }
}

fn seeded_sprite_cache(target_bits: u64) -> SpriteReadCache {
    let mut cache = SpriteReadCache::new();
    cache.set_texture_resolver(Arc::new(TestTextureResolver {
        loaded: vec![("textures/hero.png", hero_handle(), HERO_TEX_ID)],
    }));
    cache.insert_snapshot(
        target_bits,
        SpriteSnapshot {
            enabled: true,
            texture_id: INITIAL_TEX_ID,
            size: [1.0, 1.0],
            draw_mode: SpriteDrawMode::Simple,
            tint: [1.0, 1.0, 1.0, 1.0],
            flip_x: false,
            flip_y: false,
            sorting_layer: 1,
            order_in_layer: 2,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        },
    );
    cache
}

fn make_inputs<'a>(world: &'a mut World, bus: &'a mut DynamicEventBus) -> ScriptTickInputs<'a> {
    ScriptTickInputs {
        world,
        physics: None,
        input: None,
        event_bus: bus,
        platform: None,
    }
}

#[test]
fn test_rhai_sprite_symmetry_clamping_fallback_and_stub_catalog() {
    let temp_dir = std::env::temp_dir().join("aeon_rhai_sprite_stubs_check");
    let _ = fs::remove_dir_all(&temp_dir);
    generate_rhai_workspace_stubs(&temp_dir).expect("generate stubs");
    let api_stub = fs::read_to_string(Path::new(&temp_dir).join("Scripts/.aeon/aeon_api.rhai"))
        .expect("read aeon_api.rhai");
    for fn_name in [
        "fn sprite_set_enabled(",
        "fn sprite_set_texture(",
        "fn sprite_set_size(",
        "fn sprite_set_draw_mode(",
        "fn sprite_set_tint(",
        "fn sprite_set_flip_x(",
        "fn sprite_set_flip_y(",
        "fn sprite_set_flip(",
        "fn sprite_set_sorting_layer(",
        "fn sprite_set_order_in_layer(",
        "fn sprite_set_sorting(",
        "fn sprite_set_uv_rect(",
        "fn sprite_get_enabled(",
        "fn sprite_get_texture_id(",
        "fn sprite_get_size(",
        "fn sprite_get_draw_mode(",
        "fn sprite_get_sliced_borders(",
        "fn sprite_get_tint(",
        "fn sprite_get_flip_x(",
        "fn sprite_get_flip_y(",
        "fn sprite_get_sorting_layer(",
        "fn sprite_get_order_in_layer(",
        "fn sprite_get_uv_rect(",
    ] {
        assert!(
            api_stub.contains(fn_name),
            "Missing {fn_name} in generated aeon_api.rhai"
        );
    }
    let _ = fs::remove_dir_all(&temp_dir);

    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/sprite_symmetry.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent = world.spawn((Position::zero(), stack));
    let bits = ent.to_bits().get();
    manager.extensions_mut().insert(seeded_sprite_cache(bits));

    let src = br#"
let saw_start_tex = false;
let saw_missing_ok = false;

fn on_start(e) {
    let ok_tex = sprite_set_texture(e, "textures/hero.png");
    let miss_tex = sprite_set_texture(e, "textures/not_loaded.png");
    let tid = sprite_get_texture_id(e);
    saw_start_tex = ok_tex && tid == 4294968073;
    saw_missing_ok = !miss_tex && tid == 4294968073;

    let en_ok = sprite_set_enabled(e, false);
    let sz_ok = sprite_set_size(e, 4.5, 2.25);
    let sz_neg = sprite_set_size(e, -1.0, 9.0);
    let mode_ok = sprite_set_draw_mode(e, "sliced", [0.125, 0.25, 0.375, 0.5]);
    let tint_ok = sprite_set_tint(e, 150.0, -5.0, 3.25, 2.5);
    let tint_nan = sprite_set_tint(e, 0.0 / 0.0, 1.0, 1.0, 1.0);
    let fx_ok = sprite_set_flip_x(e, true);
    let fy_ok = sprite_set_flip_y(e, true);
    let layer_ok = sprite_set_sorting_layer(e, -3);
    let order_ok = sprite_set_order_in_layer(e, 42);
    let uv_ok = sprite_set_uv_rect(e, 0.25, 0.5, 0.75, 1.0);
    let uv_deg = sprite_set_uv_rect(e, 0.5, 0.0, 0.5, 1.0);

    if !en_ok || !sz_ok || sz_neg || !mode_ok || !tint_ok || tint_nan || !fx_ok || !fy_ok || !layer_ok || !order_ok || !uv_ok || uv_deg {
        log_error("VALIDATION_MISMATCH");
    }
}

fn on_update(e, _dt) {
    // Re-read all 10 fields inside on_update (same tick, before flush) via Write-Through Shadow.
    let en = sprite_get_enabled(e);
    let tid = sprite_get_texture_id(e);
    let sz = sprite_get_size(e);
    let mode = sprite_get_draw_mode(e);
    let bdr = sprite_get_sliced_borders(e);
    let bdr_str = if bdr == () {
        "none"
    } else {
        "" + bdr[0] + "," + bdr[1] + "," + bdr[2] + "," + bdr[3]
    };
    let t = sprite_get_tint(e);
    let fx = sprite_get_flip_x(e);
    let fy = sprite_get_flip_y(e);
    let lyr = sprite_get_sorting_layer(e);
    let ord = sprite_get_order_in_layer(e);
    let uv = sprite_get_uv_rect(e);
    log_info(
        "TICK:" + saw_start_tex + "|" + saw_missing_ok + "|" + en + "|" + tid + "|" +
        sz.x + "," + sz.y + "|" + mode + "|" + bdr_str + "|" +
        t[0] + "," + t[1] + "," + t[2] + "," + t[3] + "|" + fx + "," + fy + "|" + lyr + "," + ord + "|" +
        uv[0] + "," + uv[1] + "," + uv[2] + "," + uv[3]
    );
}
"#;

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/sprite_symmetry.rhai").then(|| src.to_vec())
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let logs = manager.drain_logs();
    assert!(
        !logs.iter().any(|l| l.level == ScriptLogLevel::Error),
        "Unexpected script error: {logs:?}"
    );
    let tick1 = logs
        .iter()
        .find(|l| l.message.starts_with("TICK:"))
        .expect("tick1 telemetry");
    assert_eq!(
        tick1.message,
        "TICK:true|true|false|4294968073|4.5,2.25|sliced|0.125,0.25,0.375,0.5|100.0,0.0,3.25,1.0|true,true|-3,42|0.25,0.5,0.75,1.0"
    );

    let cmds = manager.drain_extension_commands::<SpriteScriptCommand>();
    assert_eq!(cmds.len(), 10);

    // Clear shadow after flush and run tick 2 against unmodified baseline ReadCache.
    manager.clear_frame_shadows();
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    let tick2_logs = manager.drain_logs();
    assert!(
        !tick2_logs.iter().any(|l| l.level == ScriptLogLevel::Error),
        "Unexpected tick2 script error: {tick2_logs:?}"
    );
    let tick2 = tick2_logs
        .iter()
        .find(|l| l.message.starts_with("TICK:"))
        .expect("tick2 telemetry");
    assert_eq!(
        tick2.message,
        "TICK:true|true|true|4294967396|1.0,1.0|simple|none|1.0,1.0,1.0,1.0|false,false|1,2|0.0,0.0,1.0,1.0"
    );
}

fn run_rhai_parallel_lane_isolation(worker_count: usize) -> (Vec<[u32; 3]>, Vec<[u32; 3]>) {
    let mut manager = ScriptManager::new();
    manager.set_parallel_worker_count(Some(worker_count));
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let target = world.spawn((ScriptTag::new("shared_target"),));

    let mut mutators = Vec::new();
    let mut observers = Vec::new();
    for i in 0..8u64 {
        let mut sm = ScriptStack::new();
        sm.push(
            ScriptAttachment::new(1 + i, "Scripts/mutator.rhai", ScriptLanguageKind::Rhai)
                .with_parallel(true),
        );
        mutators.push(world.spawn((Position::zero(), sm)));

        let mut so = ScriptStack::new();
        so.push(
            ScriptAttachment::new(100 + i, "Scripts/observer.rhai", ScriptLanguageKind::Rhai)
                .with_parallel(true),
        );
        observers.push(world.spawn((Position::zero(), so)));
    }

    manager
        .extensions_mut()
        .insert(seeded_sprite_cache(target.to_bits().get()));

    let mutator_src = br#"
fn on_update(self_e, _dt) {
    let t = find_by_tag("shared_target")[0];
    sprite_set_enabled(t, false);
    sprite_set_texture(t, "textures/hero.png");
    let en = if sprite_get_enabled(t) == true { 1.0 } else { 0.0 };
    let is_hero = if sprite_get_texture_id(t) == 4294968073 { 1.0 } else { 0.0 };
    self_e.set_position(en, is_hero, 1.0);
}
"#;
    let observer_src = br#"
fn on_update(self_e, _dt) {
    let t = find_by_tag("shared_target")[0];
    let en = if sprite_get_enabled(t) == true { 1.0 } else { 0.0 };
    let is_initial = if sprite_get_texture_id(t) == 4294967396 { 1.0 } else { 0.0 };
    self_e.set_position(en, is_initial, 2.0);
}
"#;

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match p {
            "Scripts/mutator.rhai" => Some(mutator_src.to_vec()),
            "Scripts/observer.rhai" => Some(observer_src.to_vec()),
            _ => None,
        }
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let mut_pos = mutators
        .into_iter()
        .map(|e| {
            let p = world.get_copied::<Position>(e).expect("Position");
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
        })
        .collect();
    let obs_pos = observers
        .into_iter()
        .map(|e| {
            let p = world.get_copied::<Position>(e).expect("Position");
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
        })
        .collect();
    (mut_pos, obs_pos)
}

#[test]
fn test_rhai_sprite_parallel_lane_isolation_one_vs_four_threads() {
    let (m1, o1) = run_rhai_parallel_lane_isolation(1);
    let (m4, o4) = run_rhai_parallel_lane_isolation(4);
    assert_eq!(m1, m4);
    assert_eq!(o1, o4);
    assert!(
        m4.iter()
            .all(|&bits| bits == [0.0_f32.to_bits(), 1.0_f32.to_bits(), 1.0_f32.to_bits()])
    );
    assert!(
        o4.iter()
            .all(|&bits| bits == [1.0_f32.to_bits(), 1.0_f32.to_bits(), 2.0_f32.to_bits()])
    );
}

#[test]
fn test_rhai_and_wasm_sprite_api_and_command_output_parity() {
    let rhai_src = br#"
fn on_update(e, _dt) {
    let ok = sprite_set_texture(e, "textures/hero.png");
    let miss = sprite_set_texture(e, "textures/missing.png");
    sprite_set_enabled(e, false);
    sprite_set_size(e, 3.5, 1.5);
    sprite_set_draw_mode(e, "sliced", [0.125, 0.25, 0.125, 0.25]);
    sprite_set_tint(e, 140.0, -2.0, 2.0, 5.0);
    sprite_set_flip(e, true, false);
    sprite_set_sorting(e, -4, 19);
    sprite_set_uv_rect(e, 0.125, 0.25, 0.875, 0.75);

    let sz = sprite_get_size(e);
    let ord = sprite_get_order_in_layer(e);
    let tid_ok = if ok && !miss && sprite_get_texture_id(e) == 4294968073 { 1.0 } else { 0.0 };
    e.set_position(sz.x + sz.y, ord, tid_ok);
}
"#;

    let wasm_bin = wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_texture" (func $set_tex (param i64 i32 i32) (result i32)))
            (import "aeon" "ae_sprite_set_enabled" (func $set_enabled (param i64 i32)))
            (import "aeon" "ae_sprite_set_size" (func $set_size (param i64 f32 f32)))
            (import "aeon" "ae_sprite_set_draw_mode" (func $set_mode (param i64 i32 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_tint" (func $set_tint (param i64 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_flip" (func $set_flip (param i64 i32 i32)))
            (import "aeon" "ae_sprite_set_sorting" (func $set_sorting (param i64 i32 i32)))
            (import "aeon" "ae_sprite_set_uv_rect" (func $set_uv (param i64 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_get_size" (func $get_size (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_order_in_layer" (func $get_order (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_texture_id" (func $get_tex_id (param i64) (result i64)))
            (memory (export "memory") 1)
            (data (i32.const 64) "textures/hero.png")
            (data (i32.const 96) "textures/missing.png")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_update") (param $e i64) (param $dt f32)
                (local $ok i32)
                (local $miss i32)
                (local.set $ok (call $set_tex (local.get $e) (i32.const 64) (i32.const 17)))
                (local.set $miss (call $set_tex (local.get $e) (i32.const 96) (i32.const 20)))
                (call $set_enabled (local.get $e) (i32.const 0))
                (call $set_size (local.get $e) (f32.const 3.5) (f32.const 1.5))
                (call $set_mode (local.get $e) (i32.const 1) (f32.const 0.125) (f32.const 0.25) (f32.const 0.125) (f32.const 0.25))
                (call $set_tint (local.get $e) (f32.const 140.0) (f32.const -2.0) (f32.const 2.0) (f32.const 5.0))
                (call $set_flip (local.get $e) (i32.const 1) (i32.const 0))
                (call $set_sorting (local.get $e) (i32.const -4) (i32.const 19))
                (call $set_uv (local.get $e) (f32.const 0.125) (f32.const 0.25) (f32.const 0.875) (f32.const 0.75))

                (drop (call $get_size (local.get $e) (i32.const 256)))
                (drop (call $get_order (local.get $e) (i32.const 264)))
                (call $set_pos
                    (local.get $e)
                    (f32.add (f32.load (i32.const 256)) (f32.load (i32.const 260)))
                    (f32.convert_i32_s (i32.load (i32.const 264)))
                    (f32.convert_i32_s
                        (i32.and
                            (i32.eq (local.get $ok) (i32.const 1))
                            (i32.and
                                (i32.eq (local.get $miss) (i32.const 0))
                                (i64.eq (call $get_tex_id (local.get $e)) (i64.const 4294968073))
                            )
                        )
                    )
                )
            )
        )
        "#,
    )
    .expect("valid parity wat");

    let run_backend = |backend: Box<dyn ScriptBackend>,
                       lang: ScriptLanguageKind,
                       path: &'static str,
                       bytes: Vec<u8>| {
        let mut manager = ScriptManager::new();
        manager.register_backend(backend);

        let mut world = World::new();
        let mut stack = ScriptStack::new();
        stack.push(ScriptAttachment::new(1, path, lang));
        let ent = world.spawn((Position::zero(), stack));
        let bits = ent.to_bits().get();
        manager.extensions_mut().insert(seeded_sprite_cache(bits));

        let mut bus = DynamicEventBus::new();
        let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            (p == path).then(|| bytes.clone())
        };
        manager.step_variable_frame(
            &mut make_inputs(&mut world, &mut bus),
            &mut loader,
            1.0 / 60.0,
        );

        let pos = world.get_copied::<Position>(ent).expect("Position");
        let cmds = manager.drain_extension_commands::<SpriteScriptCommand>();
        (
            bits,
            [pos.x.to_bits(), pos.y.to_bits(), pos.z.to_bits()],
            cmds,
        )
    };

    let (rhai_bits, rhai_pos, rhai_cmds) = run_backend(
        Box::new(RhaiBackend::new()),
        ScriptLanguageKind::Rhai,
        "Scripts/parity.rhai",
        rhai_src.to_vec(),
    );
    let (wasm_bits, wasm_pos, wasm_cmds) = run_backend(
        Box::new(WasmiBackend::new()),
        ScriptLanguageKind::Wasm,
        "Scripts/parity.wasm",
        wasm_bin,
    );

    assert_eq!(rhai_bits, wasm_bits);
    assert_eq!(
        rhai_pos,
        [5.0_f32.to_bits(), 19.0_f32.to_bits(), 1.0_f32.to_bits()]
    );
    assert_eq!(rhai_pos, wasm_pos);
    assert_eq!(rhai_cmds, wasm_cmds);
}
