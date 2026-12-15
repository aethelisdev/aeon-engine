// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WebAssembly C-ABI `SpriteRenderer` tests verifying out-of-bounds pointer `-2` guards,
//! non-blocking texture fallback preservation, HDR RGB/Alpha tint clamping, intra-tick
//! write-through shadow continuity, and `1 ↔ N` parallel lane isolation across `Wasmi`
//! and `Wasmtime`.

use ae_core::events::DynamicEventBus;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    AssetHandle, Position, ScriptAttachment, ScriptLanguageKind, ScriptStack, SpriteDrawMode,
};
use ae_scripting::{
    ResolvedSpriteTexture, ScriptBackend, ScriptManager, ScriptTickInputs, SpriteReadCache,
    SpriteScriptCommand, SpriteSnapshot, SpriteTextureResolver, decode_asset_handle_u64,
};
use std::sync::Arc;

const INITIAL_TEX_ID: u64 = (1_u64 << 32) | 100;
const HERO_TEX_ID: u64 = (1_u64 << 32) | 777;

fn hero_handle() -> AssetHandle {
    decode_asset_handle_u64(HERO_TEX_ID).expect("valid non-null hero handle")
}

#[derive(Default)]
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

fn seeded_cache(target_bits: u64, initial_tex_id: u64) -> SpriteReadCache {
    let mut cache = SpriteReadCache::new();
    cache.set_texture_resolver(Arc::new(TestTextureResolver {
        loaded: vec![("textures/hero.png", hero_handle(), HERO_TEX_ID)],
    }));
    cache.insert_snapshot(
        target_bits,
        SpriteSnapshot {
            enabled: true,
            texture_id: initial_tex_id,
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

fn build_oob_sprite_wat() -> Vec<u8> {
    wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (import "aeon" "ae_spawn_empty" (func $spawn_empty (result i64)))
            (import "aeon" "ae_sprite_get_enabled" (func $get_enabled (param i64) (result i32)))
            (import "aeon" "ae_sprite_get_texture_id" (func $get_tex_id (param i64) (result i64)))
            (import "aeon" "ae_sprite_get_size" (func $get_size (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_draw_mode" (func $get_mode (param i64) (result i32)))
            (import "aeon" "ae_sprite_get_sliced_borders" (func $get_borders (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_tint" (func $get_tint (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_sorting_layer" (func $get_layer (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_order_in_layer" (func $get_order (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_uv_rect" (func $get_uv (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_set_texture" (func $set_tex (param i64 i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "textures/missing.png")
            ;; Invalid UTF-8 sequence [0xFF, 0xFE, 0x80].
            (data (i32.const 128) "\ff\fe\80")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_start") (param $ent i64)
                (local $obs1 i64)
                (local $obs2 i64)
                (local $obs3 i64)

                ;; Every OOB/negative pointer must return -2 even on valid entities.
                (local.set $obs1 (call $spawn_empty))
                (call $set_pos
                    (local.get $obs1)
                    (f32.convert_i32_s (call $get_uv (local.get $ent) (i32.const -1)))
                    (f32.convert_i32_s (call $get_tint (local.get $ent) (i32.const 65524)))
                    (f32.convert_i32_s (call $get_size (local.get $ent) (i32.const 65530)))
                )

                ;; Remaining multi-scalar readers + set_texture OOB/negative/invalid-UTF-8 -> -2.
                (local.set $obs2 (call $spawn_empty))
                (call $set_pos
                    (local.get $obs2)
                    (f32.convert_i32_s (call $get_borders (local.get $ent) (i32.const 65528)))
                    (f32.convert_i32_s (call $get_layer (local.get $ent) (i32.const 65534)))
                    (f32.convert_i32_s (call $get_order (local.get $ent) (i32.const -4)))
                )

                (local.set $obs3 (call $spawn_empty))
                (call $set_pos
                    (local.get $obs3)
                    (f32.convert_i32_s (call $set_tex (local.get $ent) (i32.const 65530) (i32.const 12)))
                    (f32.convert_i32_s (call $set_tex (local.get $ent) (i32.const 128) (i32.const 3)))
                    (f32.convert_i32_s (call $set_tex (local.get $ent) (i32.const 64) (i32.const 20)))
                )

                ;; Absent entity with in-bounds output pointer must return 0 (never -2) and -1 for scalars.
                (call $set_pos
                    (local.get $ent)
                    (f32.convert_i32_s (call $get_uv (i64.const 0) (i32.const 256)))
                    (f32.convert_i32_s (call $get_enabled (i64.const 0)))
                    (f32.convert_i32_s (i64.eq (call $get_tex_id (local.get $ent)) (i64.const 4294967396)))
                )
            )
        )
        "#,
    )
    .expect("valid OOB sprite wat")
}

fn build_write_through_sprite_wat() -> Vec<u8> {
    wat::parse_str(
        r#"
        (module
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (import "aeon" "ae_spawn_empty" (func $spawn_empty (result i64)))
            (import "aeon" "ae_sprite_set_enabled" (func $set_enabled (param i64 i32)))
            (import "aeon" "ae_sprite_set_texture" (func $set_tex (param i64 i32 i32) (result i32)))
            (import "aeon" "ae_sprite_set_size" (func $set_size (param i64 f32 f32)))
            (import "aeon" "ae_sprite_set_draw_mode" (func $set_mode (param i64 i32 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_tint" (func $set_tint (param i64 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_flip" (func $set_flip (param i64 i32 i32)))
            (import "aeon" "ae_sprite_set_flip_y" (func $set_flip_y (param i64 i32)))
            (import "aeon" "ae_sprite_set_sorting" (func $set_sorting (param i64 i32 i32)))
            (import "aeon" "ae_sprite_set_uv_rect" (func $set_uv (param i64 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_get_enabled" (func $get_enabled (param i64) (result i32)))
            (import "aeon" "ae_sprite_get_texture_id" (func $get_tex_id (param i64) (result i64)))
            (import "aeon" "ae_sprite_get_size" (func $get_size (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_draw_mode" (func $get_mode (param i64) (result i32)))
            (import "aeon" "ae_sprite_get_sliced_borders" (func $get_borders (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_tint" (func $get_tint (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_flip_x" (func $get_fx (param i64) (result i32)))
            (import "aeon" "ae_sprite_get_flip_y" (func $get_fy (param i64) (result i32)))
            (import "aeon" "ae_sprite_get_sorting_layer" (func $get_layer (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_order_in_layer" (func $get_order (param i64 i32) (result i32)))
            (import "aeon" "ae_sprite_get_uv_rect" (func $get_uv (param i64 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "textures/hero.png")
            (data (i32.const 96) "textures/missing.png")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 2048))
            (func (export "ae_on_start") (param $ent i64)
                (local $res_ok i32)
                (local $res_miss i32)
                ;; Resolve valid texture, then fail non-blocking on missing path without clobbering.
                (local.set $res_ok (call $set_tex (local.get $ent) (i32.const 64) (i32.const 17)))
                (local.set $res_miss (call $set_tex (local.get $ent) (i32.const 96) (i32.const 20)))

                (call $set_enabled (local.get $ent) (i32.const 0))
                ;; Valid size followed by negative size rejection.
                (call $set_size (local.get $ent) (f32.const 4.5) (f32.const 2.25))
                (call $set_size (local.get $ent) (f32.const -1.0) (f32.const 9.0))
                ;; Sliced mode + borders.
                (call $set_mode (local.get $ent) (i32.const 1) (f32.const 0.1) (f32.const 0.2) (f32.const 0.3) (f32.const 0.4))
                ;; Clamped HDR RGB [0..100] & Alpha [0..1], then NaN rejected cleanly.
                (call $set_tint (local.get $ent) (f32.const 150.0) (f32.const -5.0) (f32.const 3.25) (f32.const 2.5))
                (call $set_tint (local.get $ent) (f32.const nan) (f32.const 1.0) (f32.const 1.0) (f32.const 1.0))
                (call $set_flip (local.get $ent) (i32.const 1) (i32.const 0))
                (call $set_flip_y (local.get $ent) (i32.const 1))
                (call $set_sorting (local.get $ent) (i32.const -3) (i32.const 42))
                ;; Valid UV rect followed by degenerate zero-width UV rejection.
                (call $set_uv (local.get $ent) (f32.const 0.25) (f32.const 0.5) (f32.const 0.75) (f32.const 1.0))
                (call $set_uv (local.get $ent) (f32.const 0.5) (f32.const 0.0) (f32.const 0.5) (f32.const 1.0))

                ;; Record set_texture statuses + immediate shadowed texture_id into $ent Position.
                (call $set_pos
                    (local.get $ent)
                    (f32.convert_i32_s (local.get $res_ok))
                    (f32.convert_i32_s (local.get $res_miss))
                    (f32.convert_i32_s (i64.eq (call $get_tex_id (local.get $ent)) (i64.const 4294968073)))
                )
            )
            (func (export "ae_on_update") (param $ent i64) (param $dt f32)
                ;; Verify intra-tick callback-to-callback shadow persistence before flush.
                (local $s1 i64)
                (local $s2 i64)
                (local $s3 i64)
                (local $s4 i64)
                ;; Zero previous-frame border slot so absent Sliced mode leaves 0.0 deterministically.
                (f32.store (i32.const 268) (f32.const 0.0))
                (drop (call $get_size (local.get $ent) (i32.const 256)))
                (drop (call $get_borders (local.get $ent) (i32.const 264)))
                (drop (call $get_tint (local.get $ent) (i32.const 280)))
                (drop (call $get_layer (local.get $ent) (i32.const 296)))
                (drop (call $get_order (local.get $ent) (i32.const 300)))
                (drop (call $get_uv (local.get $ent) (i32.const 304)))

                (local.set $s1 (call $spawn_empty))
                (call $set_pos
                    (local.get $s1)
                    (f32.convert_i32_s (call $get_enabled (local.get $ent)))
                    (f32.load (i32.const 256))
                    (f32.load (i32.const 260))
                )
                (local.set $s2 (call $spawn_empty))
                (call $set_pos
                    (local.get $s2)
                    (f32.load (i32.const 280))
                    (f32.load (i32.const 284))
                    (f32.load (i32.const 292))
                )
                (local.set $s3 (call $spawn_empty))
                (call $set_pos
                    (local.get $s3)
                    (f32.convert_i32_s (i32.load (i32.const 296)))
                    (f32.convert_i32_s (i32.load (i32.const 300)))
                    (f32.convert_i32_s (i32.add (call $get_fx (local.get $ent)) (call $get_fy (local.get $ent))))
                )
                (local.set $s4 (call $spawn_empty))
                (call $set_pos
                    (local.get $s4)
                    (f32.load (i32.const 268))
                    (f32.load (i32.const 304))
                    (f32.convert_i32_s (call $get_mode (local.get $ent)))
                )
            )
        )
        "#,
    )
    .expect("valid write-through sprite wat")
}

fn build_parallel_lane_wat(is_mutator: bool) -> Vec<u8> {
    let body = if is_mutator {
        r#"
        (call $set_enabled (local.get $target) (i32.const 0))
        (drop (call $set_tex (local.get $target) (i32.const 64) (i32.const 17)))
        (call $set_pos (local.get $self)
            (f32.convert_i32_s (call $get_enabled (local.get $target)))
            (f32.convert_i32_s (i64.eq (call $get_tex_id (local.get $target)) (i64.const 4294968073)))
            (f32.const 1.0)
        )
        "#
    } else {
        r#"
        (call $set_pos (local.get $self)
            (f32.convert_i32_s (call $get_enabled (local.get $target)))
            (f32.convert_i32_s (i64.eq (call $get_tex_id (local.get $target)) (i64.const 4294967396)))
            (f32.const 2.0)
        )
        "#
    };

    wat::parse_str(format!(
        r#"
        (module
            (import "aeon" "ae_find_by_tag" (func $find_tag (param i32 i32 i32) (result i32)))
            (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
            (import "aeon" "ae_set_position" (func $set_pos (param i64 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_enabled" (func $set_enabled (param i64 i32)))
            (import "aeon" "ae_sprite_set_texture" (func $set_tex (param i64 i32 i32) (result i32)))
            (import "aeon" "ae_sprite_get_enabled" (func $get_enabled (param i64) (result i32)))
            (import "aeon" "ae_sprite_get_texture_id" (func $get_tex_id (param i64) (result i64)))
            (memory (export "memory") 1)
            (data (i32.const 64) "textures/hero.png")
            (data (i32.const 96) "shared_target")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_update") (param $self i64) (param $dt f32)
                (local $tag_sym i32)
                (local $target i64)
                (local.set $tag_sym (call $intern (i32.const 96) (i32.const 13)))
                (drop (call $find_tag (local.get $tag_sym) (i32.const 256) (i32.const 1)))
                (local.set $target (i64.load (i32.const 256)))
                {body}
            )
        )
        "#,
    ))
    .expect("valid lane isolation wat")
}

fn run_oob_suite(backend: Box<dyn ScriptBackend>) {
    let mut manager = ScriptManager::new();
    manager.register_backend(backend);

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/sprite_oob.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let ent = world.spawn((Position::zero(), stack));
    manager
        .extensions_mut()
        .insert(seeded_cache(ent.to_bits().get(), INITIAL_TEX_ID));

    let wasm = build_oob_sprite_wat();
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/sprite_oob.wasm").then(|| wasm.clone())
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let ent_pos = world.get_copied::<Position>(ent).expect("Position");
    assert_eq!([ent_pos.x, ent_pos.y, ent_pos.z], [0.0, -1.0, 1.0]);

    let mut q = world.query::<(Entity, &Position)>();
    let obs_positions: Vec<[f32; 3]> = q
        .iter()
        .filter(|(e, _)| *e != ent)
        .map(|(_, p)| [p.x, p.y, p.z])
        .collect();
    assert_eq!(obs_positions.len(), 3);
    assert_eq!(obs_positions[0], [-2.0, -2.0, -2.0]);
    assert_eq!(obs_positions[1], [-2.0, -2.0, -2.0]);
    assert_eq!(obs_positions[2], [-2.0, -2.0, 0.0]);
    assert!(
        manager
            .drain_extension_commands::<SpriteScriptCommand>()
            .is_empty()
    );
}

fn run_write_through_suite(backend: Box<dyn ScriptBackend>) {
    let mut manager = ScriptManager::new();
    manager.register_backend(backend);

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/sprite_wt.wasm",
        ScriptLanguageKind::Wasm,
    ));
    let ent = world.spawn((Position::zero(), stack));
    let bits = ent.to_bits().get();
    manager
        .extensions_mut()
        .insert(seeded_cache(bits, INITIAL_TEX_ID));

    let wasm = build_write_through_sprite_wat();
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/sprite_wt.wasm").then(|| wasm.clone())
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let ent_pos = world.get_copied::<Position>(ent).expect("Position");
    assert_eq!([ent_pos.x, ent_pos.y, ent_pos.z], [1.0, 0.0, 1.0]);

    let mut q_spawned = world.query::<(Entity, &Position)>();
    let spawned_positions: Vec<[f32; 3]> = q_spawned
        .iter()
        .filter(|(e, _)| *e != ent)
        .map(|(_, p)| [p.x, p.y, p.z])
        .collect();
    drop(q_spawned);
    assert_eq!(
        spawned_positions,
        vec![
            [0.0, 4.5, 2.25],
            [100.0, 0.0, 1.0],
            [-3.0, 42.0, 2.0],
            [0.2, 0.25, 1.0],
        ]
    );

    let cmds = manager.drain_extension_commands::<SpriteScriptCommand>();
    assert_eq!(
        cmds,
        vec![
            SpriteScriptCommand::SetTexture {
                entity_bits: bits,
                handle: Some(hero_handle()),
                texture_id: HERO_TEX_ID,
            },
            SpriteScriptCommand::SetEnabled {
                entity_bits: bits,
                enabled: false,
            },
            SpriteScriptCommand::SetSize {
                entity_bits: bits,
                size: [4.5, 2.25],
            },
            SpriteScriptCommand::SetDrawMode {
                entity_bits: bits,
                draw_mode: SpriteDrawMode::sliced(0.1, 0.2, 0.3, 0.4),
            },
            SpriteScriptCommand::SetTint {
                entity_bits: bits,
                tint: [100.0, 0.0, 3.25, 1.0],
            },
            SpriteScriptCommand::SetFlip {
                entity_bits: bits,
                flip_x: Some(true),
                flip_y: Some(false),
            },
            SpriteScriptCommand::SetFlip {
                entity_bits: bits,
                flip_x: None,
                flip_y: Some(true),
            },
            SpriteScriptCommand::SetSorting {
                entity_bits: bits,
                sorting_layer: Some(-3),
                order_in_layer: Some(42),
            },
            SpriteScriptCommand::SetUvRect {
                entity_bits: bits,
                uv_rect: [0.25, 0.5, 0.75, 1.0],
            },
        ]
    );

    // Clearing frame shadows drops intra-tick overlay so next tick reads raw ReadCache cleanly.
    manager.clear_frame_shadows();
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );
    let mut q_after = world.query::<(Entity, &Position)>();
    let after_clear_spawned: Vec<[f32; 3]> = q_after
        .iter()
        .filter(|(e, _)| *e != ent)
        .map(|(_, p)| [p.x, p.y, p.z])
        .collect();
    drop(q_after);
    // Initial tick spawned 4 probes with shadowed values; tick 2 appends 4 probes with baseline ReadCache.
    assert_eq!(after_clear_spawned.len(), 8);
    assert_eq!(
        &after_clear_spawned[4..],
        &[
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 2.0, 0.0],
            [0.0, 0.0, 0.0],
        ]
    );
}

fn run_parallel_lane_isolation(
    backend_factory: fn() -> Box<dyn ScriptBackend>,
    worker_count: usize,
) -> (Vec<[u32; 3]>, Vec<[u32; 3]>) {
    let mut manager = ScriptManager::new();
    manager.set_parallel_worker_count(Some(worker_count));
    manager.register_backend(backend_factory());

    let mut world = World::new();
    let target = world.spawn((ae_plugin_api::ScriptTag::new("shared_target"),));
    let mut mutators = Vec::new();
    let mut observers = Vec::new();

    for i in 0..8u64 {
        let mut s_mut = ScriptStack::new();
        s_mut.push(
            ScriptAttachment::new(1 + i, "Scripts/mutator.wasm", ScriptLanguageKind::Wasm)
                .with_parallel(true),
        );
        mutators.push(world.spawn((Position::zero(), s_mut)));

        let mut s_obs = ScriptStack::new();
        s_obs.push(
            ScriptAttachment::new(100 + i, "Scripts/observer.wasm", ScriptLanguageKind::Wasm)
                .with_parallel(true),
        );
        observers.push(world.spawn((Position::zero(), s_obs)));
    }

    manager
        .extensions_mut()
        .insert(seeded_cache(target.to_bits().get(), INITIAL_TEX_ID));

    let mutator_wat = build_parallel_lane_wat(true);
    let observer_wat = build_parallel_lane_wat(false);
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        match p {
            "Scripts/mutator.wasm" => Some(mutator_wat.clone()),
            "Scripts/observer.wasm" => Some(observer_wat.clone()),
            _ => None,
        }
    };
    manager.step_variable_frame(
        &mut make_inputs(&mut world, &mut bus),
        &mut loader,
        1.0 / 60.0,
    );

    let mut_pos: Vec<[u32; 3]> = mutators
        .into_iter()
        .map(|e| {
            let p = world.get_copied::<Position>(e).expect("Position");
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
        })
        .collect();
    let obs_pos: Vec<[u32; 3]> = observers
        .into_iter()
        .map(|e| {
            let p = world.get_copied::<Position>(e).expect("Position");
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
        })
        .collect();

    (mut_pos, obs_pos)
}

#[cfg(feature = "backend-wasmi")]
#[test]
fn test_wasmi_sprite_oob_write_through_and_lane_isolation() {
    run_oob_suite(Box::new(crate::WasmiBackend::new()));
    run_write_through_suite(Box::new(crate::WasmiBackend::new()));

    let (m1, o1) = run_parallel_lane_isolation(|| Box::new(crate::WasmiBackend::new()), 1);
    let (m4, o4) = run_parallel_lane_isolation(|| Box::new(crate::WasmiBackend::new()), 4);
    assert_eq!(m1, m4);
    assert_eq!(o1, o4);
    // Mutator sees its own shadowed mutation (0, 777), observer stays isolated on ReadCache (1, 100).
    assert!(
        m4.iter()
            .all(|&bits| bits == [0.0_f32.to_bits(), 1.0_f32.to_bits(), 1.0_f32.to_bits()])
    );
    assert!(
        o4.iter()
            .all(|&bits| bits == [1.0_f32.to_bits(), 1.0_f32.to_bits(), 2.0_f32.to_bits()])
    );
}

#[cfg(feature = "backend-wasmtime")]
#[test]
fn test_wasmtime_sprite_oob_write_through_and_lane_isolation() {
    run_oob_suite(Box::new(crate::WasmtimeBackend::new()));
    run_write_through_suite(Box::new(crate::WasmtimeBackend::new()));

    let (m1, o1) = run_parallel_lane_isolation(|| Box::new(crate::WasmtimeBackend::new()), 1);
    let (m4, o4) = run_parallel_lane_isolation(|| Box::new(crate::WasmtimeBackend::new()), 4);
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
