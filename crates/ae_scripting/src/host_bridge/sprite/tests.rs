// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for `SpriteReadCache`, `SpriteWriteShadow` layering, validation bounds,
//! non-blocking texture resolution, and `ExtensionCommandQueue` isolation.

use super::cache::{SpriteReadCache, resolve_sprite_snapshot};
use super::commands::SpriteScriptCommand;
use super::shadow::SpriteWriteShadow;
use super::types::{
    ResolvedSpriteTexture, SpriteSnapshot, SpriteTextureResolver, decode_asset_handle_u64,
    encode_asset_handle_u64, sanitize_sprite_tint, validate_sprite_draw_mode, validate_sprite_size,
    validate_sprite_uv_rect,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
use crate::host_bridge::commands::{ScriptCommand, ScriptPropertyLookup, ScriptReadView};
use crate::host_bridge::write_context::{ScriptDirectOutput, ScriptHostContext};
use crate::scheduler::HostScheduler;
use crate::symbols::SymbolInterner;
use ae_ecs::World;
use ae_plugin_api::{AssetHandle, ScriptPropertyValue, SpriteDrawMode};
use slotmap::SlotMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct DummyPropLookup;

impl ScriptPropertyLookup for DummyPropLookup {
    fn get_script_property(
        &self,
        _entity_bits: u64,
        _prop_name: &str,
    ) -> Option<ScriptPropertyValue> {
        None
    }
}

struct MockTextureResolver {
    loaded_handle: AssetHandle,
    queued_misses: AtomicUsize,
}

impl SpriteTextureResolver for MockTextureResolver {
    fn resolve_or_queue_texture(&self, asset_path: &str) -> Option<ResolvedSpriteTexture> {
        if asset_path == "textures/hero.png" {
            ResolvedSpriteTexture::from_handle(self.loaded_handle)
        } else {
            self.queued_misses.fetch_add(1, Ordering::Relaxed);
            None
        }
    }
}

fn valid_entity_bits() -> u64 {
    let mut world = World::new();
    world.spawn(()).to_bits().get()
}

fn make_test_handle(seed: u8) -> AssetHandle {
    let mut map: SlotMap<AssetHandle, u8> = SlotMap::with_key();
    map.insert(seed)
}

#[test]
fn test_asset_handle_u64_encoding_roundtrip_and_zero_sentinel() {
    assert_eq!(encode_asset_handle_u64(None), 0);
    assert_eq!(encode_asset_handle_u64(Some(AssetHandle::default())), 0);
    assert_eq!(decode_asset_handle_u64(0), None);

    let h = make_test_handle(42);
    let encoded = encode_asset_handle_u64(Some(h));
    assert_ne!(encoded, 0);
    assert_eq!(decode_asset_handle_u64(encoded), Some(h));
}

#[test]
fn test_sprite_tint_size_draw_mode_and_uv_validation_rejects_faults() {
    // Tint: separate RGB [0..100] and Alpha [0..1] clamping + non-finite rejection.
    assert_eq!(
        sanitize_sprite_tint([-2.0, 25.0, 150.0, 4.0]),
        Some([0.0, 25.0, 100.0, 1.0])
    );
    assert_eq!(sanitize_sprite_tint([1.0, f32::NAN, 1.0, 1.0]), None);
    assert_eq!(sanitize_sprite_tint([1.0, 1.0, 1.0, f32::INFINITY]), None);

    // Size: allows finite >= 0.0, rejects negative and non-finite.
    assert_eq!(validate_sprite_size([-0.0, 3.5]), Some([0.0, 3.5]));
    assert_eq!(validate_sprite_size([-0.1, 1.0]), None);
    assert_eq!(validate_sprite_size([f32::NAN, 1.0]), None);

    // UV rect: allows flipped valid spans, rejects degenerate or non-finite bounds.
    assert_eq!(
        validate_sprite_uv_rect([1.0, 0.25, 0.0, 0.75]),
        Some([1.0, 0.25, 0.0, 0.75])
    );
    assert_eq!(validate_sprite_uv_rect([0.5, 0.0, 0.5, 1.0]), None);
    assert_eq!(validate_sprite_uv_rect([0.0, 0.25, 1.0, 0.25]), None);
    assert_eq!(
        validate_sprite_uv_rect([0.0, 0.0, f32::INFINITY, 1.0]),
        None
    );

    // Draw mode: sliced rejects negative / non-finite borders.
    assert!(validate_sprite_draw_mode(SpriteDrawMode::Tiled).is_some());
    assert_eq!(
        validate_sprite_draw_mode(SpriteDrawMode::sliced(0.1, -0.1, 0.1, 0.1)),
        None
    );
    assert_eq!(
        validate_sprite_draw_mode(SpriteDrawMode::sliced(f32::NAN, 0.1, 0.1, 0.1)),
        None
    );
}

#[test]
fn test_sprite_write_shadow_persists_across_callbacks_and_isolates_lanes() {
    let entity_bits = valid_entity_bits();
    let fallback_handle = make_test_handle(1);
    let hero_handle = make_test_handle(2);
    let resolver = Arc::new(MockTextureResolver {
        loaded_handle: hero_handle,
        queued_misses: AtomicUsize::new(0),
    });

    let mut cache = SpriteReadCache::new();
    cache.set_texture_resolver(Arc::<MockTextureResolver>::clone(&resolver));
    cache.push_snapshot_unsorted(
        entity_bits,
        SpriteSnapshot {
            enabled: true,
            texture_id: encode_asset_handle_u64(Some(fallback_handle)),
            size: [1.0, 1.0],
            draw_mode: SpriteDrawMode::Simple,
            tint: [1.0, 1.0, 1.0, 1.0],
            flip_x: false,
            flip_y: false,
            sorting_layer: 0,
            order_in_layer: 0,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        },
    );
    cache.finish_populate();

    let mut extensions = ExtensionReadRegistry::new();
    extensions.insert(cache);

    let world = World::new();
    let props = DummyPropLookup;
    let mut symbols = SymbolInterner::new();
    let mut scheduler = HostScheduler::default();
    let mut commands: Vec<ScriptCommand> = Vec::new();
    let mut ext_commands = ExtensionCommandQueue::new();
    let mut debug_shapes = Vec::new();
    let mut logs = Vec::new();
    let mut pending_calls = Vec::new();

    let mut lane_a_shadow = SpriteWriteShadow::default();
    let lane_b_shadow = SpriteWriteShadow::default();

    {
        let mut ctx = ScriptHostContext::direct(
            ScriptReadView {
                world: &world,
                physics: None,
                input: None,
                properties: &props,
                global_symbols: None,
                extensions: Some(&extensions),
                player_cache: crate::host_bridge::PlayerLookupCache::Uncached,
                delta_time: 1.0 / 60.0,
                fixed_delta_time: 1.0 / 60.0,
                total_time: 0.0,
                frame_count: 1,
                self_entity_bits: entity_bits,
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

        // Invalid entity and empty texture path must fail before queuing or incrementing resolver.
        assert!(!ctx.sprite_set_texture(0, "textures/hero.png", Some(&mut lane_a_shadow)));
        assert!(!ctx.sprite_set_texture(entity_bits, "   ", Some(&mut lane_a_shadow)));
        assert_eq!(resolver.queued_misses.load(Ordering::Relaxed), 0);

        // Unloaded texture path must preserve fallback and return false cleanly.
        assert!(!ctx.sprite_set_texture(
            entity_bits,
            "textures/missing.png",
            Some(&mut lane_a_shadow)
        ));
        assert_eq!(resolver.queued_misses.load(Ordering::Relaxed), 1);
        assert_eq!(
            ctx.sprite_get_texture_id(entity_bits, Some(&lane_a_shadow)),
            Some(encode_asset_handle_u64(Some(fallback_handle)))
        );

        // Loaded texture updates write-through shadow immediately for same-tick getters.
        assert!(ctx.sprite_set_texture(entity_bits, "textures/hero.png", Some(&mut lane_a_shadow)));
        assert!(ctx.sprite_set_enabled(entity_bits, false, Some(&mut lane_a_shadow)));
        assert!(ctx.sprite_set_size(entity_bits, [3.0, 2.5], Some(&mut lane_a_shadow)));
        assert!(ctx.sprite_set_draw_mode(
            entity_bits,
            SpriteDrawMode::sliced(0.1, 0.2, 0.3, 0.4),
            Some(&mut lane_a_shadow),
        ));
        assert!(ctx.sprite_set_tint(
            entity_bits,
            [120.0, 0.5, 0.25, 2.0],
            Some(&mut lane_a_shadow)
        ));
        assert!(ctx.sprite_set_flip_x(entity_bits, true, Some(&mut lane_a_shadow)));
        assert!(ctx.sprite_set_sorting_layer(entity_bits, 5, Some(&mut lane_a_shadow)));
        assert!(ctx.sprite_set_order_in_layer(entity_bits, 12, Some(&mut lane_a_shadow)));
        assert!(ctx.sprite_set_uv_rect(
            entity_bits,
            [0.25, 0.0, 0.75, 1.0],
            Some(&mut lane_a_shadow)
        ));

        // Rejected invalid calls do not clobber valid shadow values.
        assert!(!ctx.sprite_set_uv_rect(
            entity_bits,
            [0.5, 0.0, 0.5, 1.0],
            Some(&mut lane_a_shadow)
        ));
        assert!(!ctx.sprite_set_tint(
            entity_bits,
            [1.0, f32::NAN, 1.0, 1.0],
            Some(&mut lane_a_shadow)
        ));
        assert!(!ctx.sprite_set_size(entity_bits, [-1.0, 2.0], Some(&mut lane_a_shadow)));

        // Lane A sees all 10 fields immediately without central ScriptCommand growth.
        assert_eq!(
            ctx.sprite_get_enabled(entity_bits, Some(&lane_a_shadow)),
            Some(false)
        );
        assert_eq!(
            ctx.sprite_get_texture_id(entity_bits, Some(&lane_a_shadow)),
            Some(encode_asset_handle_u64(Some(hero_handle)))
        );
        assert_eq!(
            ctx.sprite_get_size(entity_bits, Some(&lane_a_shadow)),
            Some([3.0, 2.5])
        );
        assert_eq!(
            ctx.sprite_get_draw_mode(entity_bits, Some(&lane_a_shadow)),
            Some(SpriteDrawMode::sliced(0.1, 0.2, 0.3, 0.4))
        );
        assert_eq!(
            ctx.sprite_get_tint(entity_bits, Some(&lane_a_shadow)),
            Some([100.0, 0.5, 0.25, 1.0])
        );
        assert_eq!(
            ctx.sprite_get_flip_x(entity_bits, Some(&lane_a_shadow)),
            Some(true)
        );
        assert_eq!(
            ctx.sprite_get_flip_y(entity_bits, Some(&lane_a_shadow)),
            Some(false)
        );
        assert_eq!(
            ctx.sprite_get_sorting_layer(entity_bits, Some(&lane_a_shadow)),
            Some(5)
        );
        assert_eq!(
            ctx.sprite_get_order_in_layer(entity_bits, Some(&lane_a_shadow)),
            Some(12)
        );
        assert_eq!(
            ctx.sprite_get_uv_rect(entity_bits, Some(&lane_a_shadow)),
            Some([0.25, 0.0, 0.75, 1.0])
        );

        // Lane B stays isolated in both 1-thread and N-thread builds within the same tick.
        assert_eq!(
            ctx.sprite_get_enabled(entity_bits, Some(&lane_b_shadow)),
            Some(true)
        );
        assert_eq!(
            ctx.sprite_get_texture_id(entity_bits, Some(&lane_b_shadow)),
            Some(encode_asset_handle_u64(Some(fallback_handle)))
        );
    }

    assert!(
        commands.is_empty(),
        "core ScriptCommand must stay decoupled"
    );
    let queued = ext_commands.drain::<SpriteScriptCommand>();
    assert_eq!(queued.len(), 9);

    // Boxed ExtensionCommand roundtrip works identically for sharded worker merging.
    let boxed: Box<dyn ExtensionCommand> = Box::new(SpriteScriptCommand::SetFlip {
        entity_bits,
        flip_x: Some(false),
        flip_y: Some(true),
    });
    boxed.push_resolved(&symbols, &mut ext_commands);
    assert_eq!(ext_commands.drain::<SpriteScriptCommand>().len(), 1);

    // Clearing entity shadow (e.g. despawn) or frame shadow (flush/rollback) reverts cleanly.
    lane_a_shadow.clear_entity(entity_bits);
    assert!(lane_a_shadow.is_empty());
    lane_a_shadow.record_command(&SpriteScriptCommand::SetEnabled {
        entity_bits,
        enabled: false,
    });
    assert!(!lane_a_shadow.is_empty());
    lane_a_shadow.clear();
    assert!(lane_a_shadow.is_empty());
    let base_cache = extensions.get::<SpriteReadCache>();
    let reverted = resolve_sprite_snapshot(entity_bits, base_cache, Some(&lane_a_shadow))
        .expect("cached snapshot");
    assert!(reverted.enabled);
    assert_eq!(reverted.size, [1.0, 1.0]);
    assert_eq!(
        resolve_sprite_snapshot(999_999, base_cache, Some(&lane_a_shadow)),
        None
    );
}
