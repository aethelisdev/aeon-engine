// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted-`Vec` per-lane `SpriteRenderer` write-through shadow overlay.
//!
//! Each script lane maintains its own isolated [`SpriteWriteShadow`] across intra-tick callbacks
//! (`on_trigger_enter` -> `on_update` -> `on_late_update`) for deterministic `1-Thread == N-Thread`
//! semantics, resetting only at frame flush (`clear_frame_shadows`), rollback, despawn, or mode switch.

use super::commands::SpriteScriptCommand;
use super::types::SpriteSnapshot;
use crate::host_bridge::sorted_table::{sorted_entry_or_default, sorted_get, sorted_remove};
use ae_plugin_api::SpriteDrawMode;

/// Partial intra-tick write-through overrides for one entity's [`SpriteSnapshot`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SpriteEntityShadow {
    /// Overridden `enabled` toggle.
    pub enabled: Option<bool>,
    /// Overridden `texture_id` (`u64`).
    pub texture_id: Option<u64>,
    /// Overridden planar extent `[width, height]`.
    pub size: Option<[f32; 2]>,
    /// Overridden [`SpriteDrawMode`].
    pub draw_mode: Option<SpriteDrawMode>,
    /// Overridden RGBA tint.
    pub tint: Option<[f32; 4]>,
    /// Overridden horizontal flip flag.
    pub flip_x: Option<bool>,
    /// Overridden vertical flip flag.
    pub flip_y: Option<bool>,
    /// Overridden sorting layer.
    pub sorting_layer: Option<i32>,
    /// Overridden order within sorting layer.
    pub order_in_layer: Option<i32>,
    /// Overridden UV rectangle `[u0, v0, u1, v1]`.
    pub uv_rect: Option<[f32; 4]>,
}

impl SpriteEntityShadow {
    /// Applies every shadowed override onto `base`, returning the effective intra-tick snapshot.
    #[must_use]
    pub fn merge_into(self, mut base: SpriteSnapshot) -> SpriteSnapshot {
        if let Some(enabled) = self.enabled {
            base.enabled = enabled;
        }
        if let Some(texture_id) = self.texture_id {
            base.texture_id = texture_id;
        }
        if let Some(size) = self.size {
            base.size = size;
        }
        if let Some(draw_mode) = self.draw_mode {
            base.draw_mode = draw_mode;
        }
        if let Some(tint) = self.tint {
            base.tint = tint;
        }
        if let Some(flip_x) = self.flip_x {
            base.flip_x = flip_x;
        }
        if let Some(flip_y) = self.flip_y {
            base.flip_y = flip_y;
        }
        if let Some(sorting_layer) = self.sorting_layer {
            base.sorting_layer = sorting_layer;
        }
        if let Some(order_in_layer) = self.order_in_layer {
            base.order_in_layer = order_in_layer;
        }
        if let Some(uv_rect) = self.uv_rect {
            base.uv_rect = uv_rect;
        }
        base
    }
}

/// Per-lane sorted-`Vec` shadow overlay storing pending [`SpriteScriptCommand`] mutations.
///
/// Clears without releasing heap capacity (`Vec::clear`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpriteWriteShadow {
    by_entity: Vec<(u64, SpriteEntityShadow)>,
}

impl SpriteWriteShadow {
    /// Clears all pending shadow overrides while retaining allocated `Vec` capacity.
    pub fn clear(&mut self) {
        self.by_entity.clear();
    }

    /// Removes shadowed overrides for one entity upon despawn.
    pub fn clear_entity(&mut self, entity_bits: u64) {
        sorted_remove(&mut self.by_entity, &entity_bits);
    }

    /// Returns `true` when zero sprite overrides have been recorded in the active frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_entity.is_empty()
    }

    /// Returns the recorded shadow override for `entity_bits`, if any.
    #[must_use]
    pub fn get(&self, entity_bits: u64) -> Option<SpriteEntityShadow> {
        sorted_get(&self.by_entity, &entity_bits)
    }

    /// Records `cmd` into the sorted shadow table for immediate intra-tick getter reads.
    pub fn record_command(&mut self, cmd: &SpriteScriptCommand) {
        match *cmd {
            SpriteScriptCommand::SetEnabled {
                entity_bits,
                enabled,
            } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).enabled = Some(enabled);
            }
            SpriteScriptCommand::SetSize { entity_bits, size } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).size = Some(size);
            }
            SpriteScriptCommand::SetDrawMode {
                entity_bits,
                draw_mode,
            } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).draw_mode =
                    Some(draw_mode);
            }
            SpriteScriptCommand::SetTint { entity_bits, tint } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).tint = Some(tint);
            }
            SpriteScriptCommand::SetFlip {
                entity_bits,
                flip_x,
                flip_y,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                if let Some(fx) = flip_x {
                    entry.flip_x = Some(fx);
                }
                if let Some(fy) = flip_y {
                    entry.flip_y = Some(fy);
                }
            }
            SpriteScriptCommand::SetSorting {
                entity_bits,
                sorting_layer,
                order_in_layer,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                if let Some(layer) = sorting_layer {
                    entry.sorting_layer = Some(layer);
                }
                if let Some(order) = order_in_layer {
                    entry.order_in_layer = Some(order);
                }
            }
            SpriteScriptCommand::SetUvRect {
                entity_bits,
                uv_rect,
            } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).uv_rect = Some(uv_rect);
            }
            SpriteScriptCommand::SetTexture {
                entity_bits,
                texture_id,
                ..
            } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).texture_id =
                    Some(texture_id);
            }
        }
    }
}
