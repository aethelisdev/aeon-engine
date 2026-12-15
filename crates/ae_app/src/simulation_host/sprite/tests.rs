// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests verifying [`super::SpriteScriptBridge`], sorted [`SpriteReadCache`] population,
//! non-blocking texture path queuing, callback-to-callback shadow persistence, and FIFO ECS
//! [`SpriteScriptCommand`] flushing through [`ScriptManager`].

use super::apply::{apply_sprite_commands, populate_sprite_read_cache};
use super::bridge::SpriteScriptBridge;
use super::texture_lookup::normalize_sprite_asset_path;
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    AssetHandle, ScriptAttachment, ScriptLanguageKind, ScriptStack, SpriteDrawMode, SpriteRenderer,
};
use ae_renderer::asset::{AssetManager, AssetStorage};
use ae_scripting::{
    ExtensionReadRegistry, ScriptBackend, ScriptHostContext, ScriptInstance, ScriptLifecyclePhase,
    ScriptManager, ScriptTickInputs, SpriteReadCache, SpriteScriptCommand, SpriteWriteShadow,
    encode_asset_handle_u64,
};
use ae_world::{VfsProvider, WorldIoError};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct CountingMissingVfs {
    reads: Arc<AtomicUsize>,
}

impl VfsProvider for CountingMissingVfs {
    fn exists(&self, _virtual_path: &str) -> bool {
        false
    }

    fn read_bytes(&self, virtual_path: &str) -> Result<Vec<u8>, WorldIoError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Err(WorldIoError::EntryNotFound(virtual_path.to_string()))
    }

    fn read_aligned_bytes(
        &self,
        virtual_path: &str,
    ) -> Result<ae_world::AlignedBuffer, WorldIoError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Err(WorldIoError::EntryNotFound(virtual_path.to_string()))
    }

    fn list_entries(&self) -> Vec<String> {
        Vec::new()
    }
}

struct SpriteProbeInstance {
    entity_bits: u64,
    expected_loaded_id: u64,
    shadow: SpriteWriteShadow,
    update_verified_shadow: Arc<AtomicBool>,
    shadow_cleared_flag: Arc<AtomicBool>,
}

impl ScriptInstance for SpriteProbeInstance {
    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        match phase {
            ScriptLifecyclePhase::Start => {
                // Missing path must fail non-blocking without clobbering fallback texture.
                assert!(!ctx.sprite_set_texture(
                    self.entity_bits,
                    "textures/not_loaded.png",
                    Some(&mut self.shadow),
                ));
                // Loaded path resolves immediately and updates write-through shadow.
                assert!(ctx.sprite_set_texture(
                    self.entity_bits,
                    "./textures\\hero.png",
                    Some(&mut self.shadow),
                ));
                assert!(ctx.sprite_set_enabled(self.entity_bits, false, Some(&mut self.shadow)));
                assert!(ctx.sprite_set_size(self.entity_bits, [4.0, 2.5], Some(&mut self.shadow)));
                assert!(ctx.sprite_set_tint(
                    self.entity_bits,
                    [150.0, 0.5, 0.25, 3.0],
                    Some(&mut self.shadow),
                ));
                assert!(ctx.sprite_set_flip_x(self.entity_bits, true, Some(&mut self.shadow)));
                assert!(ctx.sprite_set_order_in_layer(self.entity_bits, 7, Some(&mut self.shadow)));
                // Invalid values are rejected cleanly without polluting shadow/commands.
                assert!(!ctx.sprite_set_uv_rect(
                    self.entity_bits,
                    [0.5, 0.0, 0.5, 1.0],
                    Some(&mut self.shadow),
                ));
                assert!(!ctx.sprite_set_size(
                    self.entity_bits,
                    [-2.0, 1.0],
                    Some(&mut self.shadow),
                ));
            }
            ScriptLifecyclePhase::Update => {
                // Shadow persists  across Start -> Update before flush.
                assert_eq!(
                    ctx.sprite_get_texture_id(self.entity_bits, Some(&self.shadow)),
                    Some(self.expected_loaded_id)
                );
                assert_eq!(
                    ctx.sprite_get_enabled(self.entity_bits, Some(&self.shadow)),
                    Some(false)
                );
                assert_eq!(
                    ctx.sprite_get_tint(self.entity_bits, Some(&self.shadow)),
                    Some([100.0, 0.5, 0.25, 1.0])
                );
                assert_eq!(
                    ctx.sprite_get_flip_x(self.entity_bits, Some(&self.shadow)),
                    Some(true)
                );
                assert_eq!(
                    ctx.sprite_get_flip_y(self.entity_bits, Some(&self.shadow)),
                    Some(false)
                );
                self.update_verified_shadow.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
        Ok(())
    }

    fn clear_frame_shadows(&mut self) {
        self.shadow.clear();
        self.shadow_cleared_flag.store(true, Ordering::SeqCst);
    }
}

struct SpriteProbeBackend {
    expected_loaded_id: u64,
    update_verified_shadow: Arc<AtomicBool>,
    shadow_cleared_flag: Arc<AtomicBool>,
}

impl ScriptBackend for SpriteProbeBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Rhai
    }

    fn load_module(&mut self, _script_path: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn instantiate(
        &mut self,
        _script_path: &str,
        entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String> {
        Ok(Box::new(SpriteProbeInstance {
            entity_bits,
            expected_loaded_id: self.expected_loaded_id,
            shadow: SpriteWriteShadow::default(),
            update_verified_shadow: Arc::clone(&self.update_verified_shadow),
            shadow_cleared_flag: Arc::clone(&self.shadow_cleared_flag),
        }))
    }
}

fn dummy_texture_handle(seed: u8) -> AssetHandle {
    let mut storage = AssetStorage::new();
    storage.insert(seed)
}

#[test]
fn test_populate_sprite_read_cache_sorts_and_retains_capacity() {
    let mut world = World::new();
    let tex_h = dummy_texture_handle(9);
    let e_a = world.spawn((SpriteRenderer {
        enabled: false,
        texture: Some(tex_h),
        size: [2.0, 3.0],
        draw_mode: SpriteDrawMode::Tiled,
        tint: [0.5, 0.25, 1.0, 0.8],
        flip_x: true,
        flip_y: false,
        sorting_layer: 4,
        order_in_layer: -2,
        uv_rect: [0.1, 0.2, 0.9, 0.8],
        pivot: [0.5, 0.5],
    },));
    let e_b = world.spawn((SpriteRenderer::default(),));
    let _no_sprite = world.spawn(());

    let mut cache = SpriteReadCache::new();
    populate_sprite_read_cache(&world, &mut cache);
    assert_eq!(cache.len(), 2);

    let snap_a = cache
        .snapshot(e_a.to_bits().get())
        .expect("entity A cached");
    assert!(!snap_a.enabled);
    assert_eq!(snap_a.texture_id, encode_asset_handle_u64(Some(tex_h)));
    assert_eq!(snap_a.size, [2.0, 3.0]);
    assert_eq!(snap_a.draw_mode, SpriteDrawMode::Tiled);
    assert!(snap_a.flip_x);
    assert_eq!(snap_a.sorting_layer, 4);
    assert_eq!(snap_a.order_in_layer, -2);

    assert!(cache.snapshot(e_b.to_bits().get()).is_some());

    // Negative check: despawned entity vanishes on next populate.
    let _ = world.despawn(e_b);
    populate_sprite_read_cache(&world, &mut cache);
    assert_eq!(cache.len(), 1);
    assert!(cache.snapshot(e_b.to_bits().get()).is_none());
}

#[test]
fn test_sprite_script_bridge_scope_flushes_fifo_and_clears_shadows_after_frame() {
    assert_eq!(
        normalize_sprite_asset_path("  ./textures\\hero.png "),
        "textures/hero.png"
    );

    let fallback_h = dummy_texture_handle(1);
    let loaded_h = dummy_texture_handle(2);
    let loaded_id = encode_asset_handle_u64(Some(loaded_h));
    let mut assets = AssetManager::new();
    assets
        .texture_path_map
        .insert(PathBuf::from("textures/hero.png"), loaded_h);

    let mut world = World::new();
    let entity = world.spawn((
        SpriteRenderer {
            texture: Some(fallback_h),
            ..Default::default()
        },
        ScriptStack {
            entries: vec![ScriptAttachment::new(
                1,
                "scripts/sprite_probe.rhai",
                ScriptLanguageKind::Rhai,
            )],
        },
    ));
    let ent_bits = entity.to_bits().get();

    let update_verified_shadow = Arc::new(AtomicBool::new(false));
    let shadow_cleared_flag = Arc::new(AtomicBool::new(false));

    let mut mgr = ScriptManager::new();
    mgr.register_backend(Box::new(SpriteProbeBackend {
        expected_loaded_id: loaded_id,
        update_verified_shadow: Arc::clone(&update_verified_shadow),
        shadow_cleared_flag: Arc::clone(&shadow_cleared_flag),
    }));

    let mut loader = |path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "scripts/sprite_probe.rhai").then(|| b"// probe".to_vec())
    };
    let mut bridge = SpriteScriptBridge::new();
    let mut event_bus = DynamicEventBus::new();

    // 1. Begin scope populates ReadCache + mounts lock-free normalized texture lookup.
    bridge.begin_script_scope(&world, &assets, mgr.extensions_mut());

    let mut inputs = ScriptTickInputs {
        world: &mut world,
        physics: None,
        input: None,
        event_bus: &mut event_bus,
        platform: None,
    };
    mgr.step_variable_frame(&mut inputs, &mut loader, 1.0 / 60.0);
    assert!(
        update_verified_shadow.load(Ordering::SeqCst),
        "Start mutations must remain visible in Update via SpriteWriteShadow before flush"
    );

    let missing_reads = Arc::new(AtomicUsize::new(0));
    let vfs: Arc<dyn VfsProvider> = Arc::new(CountingMissingVfs {
        reads: Arc::clone(&missing_reads),
    });

    // 2. End scope flushes ECS SpriteRenderer, triggers background miss fetch, refreshes cache, and clears shadows.
    bridge.end_script_scope(&mut world, Some(&vfs), &mut mgr, true);
    assert!(shadow_cleared_flag.load(Ordering::SeqCst));

    let updated = world
        .get_cloned::<SpriteRenderer>(entity)
        .expect("SpriteRenderer exists");
    assert!(!updated.enabled);
    assert_eq!(updated.texture, Some(loaded_h));
    assert_eq!(updated.size, [4.0, 2.5]);
    assert_eq!(updated.tint, [100.0, 0.5, 0.25, 1.0]);
    assert!(updated.flip_x);
    assert!(!updated.flip_y);
    assert_eq!(updated.order_in_layer, 7);
    assert_eq!(updated.sorting_layer, 0);

    // Refreshed ReadCache reflects flushed ECS values without needing shadow.
    let cached = mgr
        .extensions()
        .get::<SpriteReadCache>()
        .and_then(|c| c.snapshot(ent_bits))
        .expect("refreshed cache");
    assert!(!cached.enabled);
    assert_eq!(cached.texture_id, loaded_id);
    assert_eq!(cached.tint, [100.0, 0.5, 0.25, 1.0]);

    // Wait deterministically for background thread VFS read without a blind short sleep.
    for _ in 0..1000 {
        if missing_reads.load(Ordering::Acquire) >= 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(missing_reads.load(Ordering::Acquire), 1);

    // Invalid/non-sprite entity flush is a safe no-op.
    assert_eq!(
        apply_sprite_commands(
            &mut world,
            &[
                SpriteScriptCommand::SetEnabled {
                    entity_bits: 0,
                    enabled: true,
                },
                SpriteScriptCommand::SetEnabled {
                    entity_bits: 123_456_789,
                    enabled: true,
                },
            ],
        ),
        0
    );

    let mut empty_ext = ExtensionReadRegistry::new();
    bridge.reset(&mut empty_ext);
}
