// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end [`super::SpriteScriptBridge`] parity verification driving live `RhaiBackend`
//! and WebAssembly (`WasmiBackend` / optional `WasmtimeBackend`) scripts over real ECS
//! `SpriteRenderer` components, `AssetManager` lookup, and background VFS queuing.

use super::bridge::SpriteScriptBridge;
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    ScriptAttachment, ScriptLanguageKind, ScriptStack, SpriteDrawMode, SpriteRenderer,
};
use ae_renderer::asset::AssetManager;
use ae_scripting::{
    ScriptBackend, ScriptManager, ScriptTickInputs, SpriteReadCache, decode_asset_handle_u64,
    encode_asset_handle_u64,
};
use ae_scripting_rhai::RhaiBackend;
use ae_scripting_wasm::WasmiBackend;
#[cfg(feature = "script-wasmtime")]
use ae_scripting_wasm::WasmtimeBackend;
use ae_world::{AlignedBuffer, VfsProvider, WorldIoError};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct MissingCountingVfs {
    reads: Arc<AtomicUsize>,
}

impl VfsProvider for MissingCountingVfs {
    fn exists(&self, _virtual_path: &str) -> bool {
        false
    }

    fn read_bytes(&self, virtual_path: &str) -> Result<Vec<u8>, WorldIoError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Err(WorldIoError::EntryNotFound(virtual_path.to_string()))
    }

    fn read_aligned_bytes(&self, virtual_path: &str) -> Result<AlignedBuffer, WorldIoError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Err(WorldIoError::EntryNotFound(virtual_path.to_string()))
    }

    fn list_entries(&self) -> Vec<String> {
        Vec::new()
    }
}

fn build_app_sprite_parity_wat(hero_tex_id: u64) -> Vec<u8> {
    wat::parse_str(format!(
        r#"
        (module
            (import "aeon" "ae_sprite_set_texture" (func $set_tex (param i64 i32 i32) (result i32)))
            (import "aeon" "ae_sprite_set_enabled" (func $set_enabled (param i64 i32)))
            (import "aeon" "ae_sprite_set_size" (func $set_size (param i64 f32 f32)))
            (import "aeon" "ae_sprite_set_draw_mode" (func $set_mode (param i64 i32 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_tint" (func $set_tint (param i64 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_set_flip" (func $set_flip (param i64 i32 i32)))
            (import "aeon" "ae_sprite_set_sorting" (func $set_sorting (param i64 i32 i32)))
            (import "aeon" "ae_sprite_set_uv_rect" (func $set_uv (param i64 f32 f32 f32 f32)))
            (import "aeon" "ae_sprite_get_texture_id" (func $get_tex_id (param i64) (result i64)))
            (import "aeon" "ae_sprite_get_enabled" (func $get_enabled (param i64) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 64) "./textures\\hero.png")
            (data (i32.const 96) "textures/queued_miss.png")
            (func (export "ae_host_scratch_ptr") (result i32) (i32.const 1024))
            (func (export "ae_on_start") (param $e i64)
                (local $ok i32)
                (local $miss i32)
                (local.set $ok (call $set_tex (local.get $e) (i32.const 64) (i32.const 19)))
                (local.set $miss (call $set_tex (local.get $e) (i32.const 96) (i32.const 24)))
                (if (i32.ne (local.get $ok) (i32.const 1)) (then (unreachable)))
                (if (i32.ne (local.get $miss) (i32.const 0)) (then (unreachable)))
                (if (i64.ne (call $get_tex_id (local.get $e)) (i64.const {hero_tex_id})) (then (unreachable)))

                (call $set_enabled (local.get $e) (i32.const 0))
                (if (i32.ne (call $get_enabled (local.get $e)) (i32.const 0)) (then (unreachable)))

                (call $set_size (local.get $e) (f32.const 3.5) (f32.const 2.5))
                (call $set_mode (local.get $e) (i32.const 2) (f32.const 0.0) (f32.const 0.0) (f32.const 0.0) (f32.const 0.0))
                (call $set_tint (local.get $e) (f32.const 140.0) (f32.const -3.0) (f32.const 4.5) (f32.const 3.0))
                (call $set_flip (local.get $e) (i32.const 1) (i32.const 1))
                (call $set_sorting (local.get $e) (i32.const -5) (i32.const 12))
                (call $set_uv (local.get $e) (f32.const 0.25) (f32.const 0.25) (f32.const 0.75) (f32.const 0.75))
            )
        )
        "#,
    ))
    .expect("valid app sprite parity wat")
}

fn run_bridge_scenario(
    backend: Box<dyn ScriptBackend>,
    lang: ScriptLanguageKind,
    path: &'static str,
    bytes: Vec<u8>,
    assets: &AssetManager,
    fallback_h: ae_plugin_api::AssetHandle,
) -> (SpriteRenderer, usize) {
    let mut world = World::new();
    let ent = world.spawn((
        SpriteRenderer {
            texture: Some(fallback_h),
            ..SpriteRenderer::default()
        },
        ScriptStack {
            entries: vec![ScriptAttachment::new(1, path, lang)],
        },
    ));
    let bits = ent.to_bits().get();

    let mut mgr = ScriptManager::new();
    mgr.register_backend(backend);
    let mut bridge = SpriteScriptBridge::new();
    let mut event_bus = DynamicEventBus::new();

    bridge.begin_script_scope(&world, assets, mgr.extensions_mut());
    let mut loader =
        |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> { (p == path).then(|| bytes.clone()) };
    let mut inputs = ScriptTickInputs {
        world: &mut world,
        physics: None,
        input: None,
        event_bus: &mut event_bus,
        platform: None,
    };
    mgr.step_variable_frame(&mut inputs, &mut loader, 1.0 / 60.0);

    let missing_reads = Arc::new(AtomicUsize::new(0));
    let vfs: Arc<dyn VfsProvider> = Arc::new(MissingCountingVfs {
        reads: Arc::clone(&missing_reads),
    });
    bridge.end_script_scope(&mut world, Some(&vfs), &mut mgr, true);

    for _ in 0..1000 {
        if missing_reads.load(Ordering::Acquire) >= 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    let final_sprite = world
        .get_cloned::<SpriteRenderer>(ent)
        .expect("SpriteRenderer exists");
    let cached = mgr
        .extensions()
        .get::<SpriteReadCache>()
        .and_then(|c| c.snapshot(bits))
        .expect("refreshed ReadCache snapshot");
    assert_eq!(cached.enabled, final_sprite.enabled);
    assert_eq!(cached.size, final_sprite.size);
    assert_eq!(cached.tint, final_sprite.tint);
    assert_eq!(cached.uv_rect, final_sprite.uv_rect);

    (final_sprite, missing_reads.load(Ordering::Acquire))
}

#[test]
fn sprite_script_bridge_end_to_end_rhai_and_wasm_ecs_parity() {
    let mut assets = AssetManager::new();
    let fallback_h = decode_asset_handle_u64((1_u64 << 32) | 1).expect("fallback handle");
    let hero_h = decode_asset_handle_u64((1_u64 << 32) | 2).expect("hero handle");
    assets
        .texture_path_map
        .insert(PathBuf::from("textures/hero.png"), hero_h);
    let hero_id = encode_asset_handle_u64(Some(hero_h));

    let rhai_src = format!(
        r#"
fn on_start(e) {{
    let ok = sprite_set_texture(e, "./textures\\hero.png");
    let miss = sprite_set_texture(e, "textures/queued_miss.png");
    if !ok || miss || sprite_get_texture_id(e) != {hero_id} {{
        log_error("TEX_PARITY_FAIL");
    }}
    sprite_set_enabled(e, false);
    if sprite_get_enabled(e) != false {{
        log_error("ENABLED_PARITY_FAIL");
    }}
    sprite_set_size(e, 3.5, 2.5);
    sprite_set_draw_mode(e, "tiled");
    sprite_set_tint(e, 140.0, -3.0, 4.5, 3.0);
    sprite_set_flip(e, true, true);
    sprite_set_sorting(e, -5, 12);
    sprite_set_uv_rect(e, 0.25, 0.25, 0.75, 0.75);
}}
"#
    );

    let (rhai_sprite, rhai_reads) = run_bridge_scenario(
        Box::new(RhaiBackend::new()),
        ScriptLanguageKind::Rhai,
        "scripts/parity.rhai",
        rhai_src.into_bytes(),
        &assets,
        fallback_h,
    );
    let wasm_bin = build_app_sprite_parity_wat(hero_id);
    #[cfg(feature = "script-wasmtime")]
    let wasmi_bin = wasm_bin.clone();
    #[cfg(not(feature = "script-wasmtime"))]
    let wasmi_bin = wasm_bin;
    let (wasmi_sprite, wasmi_reads) = run_bridge_scenario(
        Box::new(WasmiBackend::new()),
        ScriptLanguageKind::Wasm,
        "scripts/parity.wasm",
        wasmi_bin,
        &assets,
        fallback_h,
    );

    assert_eq!(rhai_reads, 1);
    assert_eq!(wasmi_reads, 1);
    assert!(!rhai_sprite.enabled);
    assert_eq!(rhai_sprite.texture, Some(hero_h));
    assert_eq!(rhai_sprite.size, [3.5, 2.5]);
    assert_eq!(rhai_sprite.draw_mode, SpriteDrawMode::Tiled);
    assert_eq!(rhai_sprite.tint, [100.0, 0.0, 4.5, 1.0]);
    assert!(rhai_sprite.flip_x && rhai_sprite.flip_y);
    assert_eq!(rhai_sprite.sorting_layer, -5);
    assert_eq!(rhai_sprite.order_in_layer, 12);
    assert_eq!(rhai_sprite.uv_rect, [0.25, 0.25, 0.75, 0.75]);

    assert_eq!(rhai_sprite.enabled, wasmi_sprite.enabled);
    assert_eq!(rhai_sprite.texture, wasmi_sprite.texture);
    assert_eq!(rhai_sprite.size, wasmi_sprite.size);
    assert_eq!(rhai_sprite.draw_mode, wasmi_sprite.draw_mode);
    assert_eq!(rhai_sprite.tint, wasmi_sprite.tint);
    assert_eq!(rhai_sprite.flip_x, wasmi_sprite.flip_x);
    assert_eq!(rhai_sprite.flip_y, wasmi_sprite.flip_y);
    assert_eq!(rhai_sprite.sorting_layer, wasmi_sprite.sorting_layer);
    assert_eq!(rhai_sprite.order_in_layer, wasmi_sprite.order_in_layer);
    assert_eq!(rhai_sprite.uv_rect, wasmi_sprite.uv_rect);

    #[cfg(feature = "script-wasmtime")]
    {
        let (wasmtime_sprite, wasmtime_reads) = run_bridge_scenario(
            Box::new(WasmtimeBackend::new()),
            ScriptLanguageKind::Wasm,
            "scripts/parity.wasm",
            wasm_bin,
            &assets,
            fallback_h,
        );
        assert_eq!(wasmtime_reads, 1);
        assert_eq!(wasmi_sprite.enabled, wasmtime_sprite.enabled);
        assert_eq!(wasmi_sprite.texture, wasmtime_sprite.texture);
        assert_eq!(wasmi_sprite.size, wasmtime_sprite.size);
        assert_eq!(wasmi_sprite.draw_mode, wasmtime_sprite.draw_mode);
        assert_eq!(wasmi_sprite.tint, wasmtime_sprite.tint);
        assert_eq!(wasmi_sprite.flip_x, wasmtime_sprite.flip_x);
        assert_eq!(wasmi_sprite.flip_y, wasmtime_sprite.flip_y);
        assert_eq!(wasmi_sprite.sorting_layer, wasmtime_sprite.sorting_layer);
        assert_eq!(wasmi_sprite.order_in_layer, wasmtime_sprite.order_in_layer);
        assert_eq!(wasmi_sprite.uv_rect, wasmtime_sprite.uv_rect);
    }
}
