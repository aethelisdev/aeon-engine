// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure ECS cache population and FIFO [`SpriteScriptCommand`] flush onto [`SpriteRenderer`].

use ae_ecs::{Entity, World};
use ae_plugin_api::SpriteRenderer;
use ae_scripting::{SpriteReadCache, SpriteScriptCommand, SpriteSnapshot};

/// Refreshes `cache` cleanly from all ECS entities carrying [`SpriteRenderer`].
///
/// Retains allocated `Vec` capacity across ticks via `clear_sprites` and produces canonical sorted
/// order for $O(\log N)$ deterministic lookups without `BTreeMap` node allocations.
pub fn populate_sprite_read_cache(world: &World, cache: &mut SpriteReadCache) {
    cache.clear_sprites();
    for (ent, sprite) in world.query::<(Entity, &SpriteRenderer)>().iter() {
        cache.push_snapshot_unsorted(ent.to_bits().get(), SpriteSnapshot::from_component(sprite));
    }
    cache.finish_populate();
}

/// Applies drained [`SpriteScriptCommand`] packets in exact FIFO order onto ECS [`SpriteRenderer`].
///
/// Ignores stale, despawned, or non-sprite entities without panicking.
pub fn apply_sprite_commands(world: &mut World, cmds: &[SpriteScriptCommand]) -> usize {
    let mut applied = 0usize;
    for &cmd in cmds {
        let Some(entity) = Entity::from_bits(command_entity_bits(&cmd)) else {
            continue;
        };
        let Ok(()) = world.mutate::<SpriteRenderer, _>(entity, |sprite| match cmd {
            SpriteScriptCommand::SetEnabled { enabled, .. } => {
                sprite.enabled = enabled;
            }
            SpriteScriptCommand::SetSize { size, .. } => {
                sprite.size = size;
            }
            SpriteScriptCommand::SetDrawMode { draw_mode, .. } => {
                sprite.draw_mode = draw_mode;
            }
            SpriteScriptCommand::SetTint { tint, .. } => {
                sprite.tint = tint;
            }
            SpriteScriptCommand::SetFlip { flip_x, flip_y, .. } => {
                if let Some(fx) = flip_x {
                    sprite.flip_x = fx;
                }
                if let Some(fy) = flip_y {
                    sprite.flip_y = fy;
                }
            }
            SpriteScriptCommand::SetSorting {
                sorting_layer,
                order_in_layer,
                ..
            } => {
                if let Some(layer) = sorting_layer {
                    sprite.sorting_layer = layer;
                }
                if let Some(order) = order_in_layer {
                    sprite.order_in_layer = order;
                }
            }
            SpriteScriptCommand::SetUvRect { uv_rect, .. } => {
                sprite.uv_rect = uv_rect;
            }
            SpriteScriptCommand::SetTexture { handle, .. } => {
                sprite.texture = handle;
            }
        }) else {
            continue;
        };
        applied += 1;
    }
    applied
}

#[inline]
#[must_use]
const fn command_entity_bits(cmd: &SpriteScriptCommand) -> u64 {
    match *cmd {
        SpriteScriptCommand::SetEnabled { entity_bits, .. }
        | SpriteScriptCommand::SetSize { entity_bits, .. }
        | SpriteScriptCommand::SetDrawMode { entity_bits, .. }
        | SpriteScriptCommand::SetTint { entity_bits, .. }
        | SpriteScriptCommand::SetFlip { entity_bits, .. }
        | SpriteScriptCommand::SetSorting { entity_bits, .. }
        | SpriteScriptCommand::SetUvRect { entity_bits, .. }
        | SpriteScriptCommand::SetTexture { entity_bits, .. } => entity_bits,
    }
}
