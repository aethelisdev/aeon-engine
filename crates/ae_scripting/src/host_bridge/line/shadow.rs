// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted-`Vec` per-lane `LineRenderer` write-through shadow overlay.
//!
//! Enables deterministic intra-tick read-after-write visibility across `on_trigger` → `on_update`
//! → `on_late_update` without mutating the shared [`super::LineReadCache`].

use super::cache::LineReadCache;
use super::commands::LineScriptCommand;
use super::types::LineSnapshot;
use crate::host_bridge::sorted_table::{sorted_entry_or_default, sorted_get, sorted_remove};

/// Partial intra-tick write-through overrides for one entity's [`LineSnapshot`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LineEntityShadow {
    /// Overridden `enabled` flag.
    pub enabled: Option<bool>,
    /// Overridden control point count (`SetPoints` / `SetPoints2D`).
    pub point_count: Option<usize>,
    /// Overridden `width_multiplier`.
    pub width_multiplier: Option<f32>,
    /// Overridden `closed_loop` flag.
    pub closed_loop: Option<bool>,
    /// Overridden `uv_scroll` velocity.
    pub uv_scroll: Option<[f32; 2]>,
    /// Overridden `emissive_intensity`.
    pub emissive_intensity: Option<f32>,
    /// Overridden 2D `sorting_layer`.
    pub sorting_layer: Option<i32>,
    /// Overridden 2D `order_in_layer`.
    pub order_in_layer: Option<i32>,
}

impl LineEntityShadow {
    /// Layers recorded overrides over `base`.
    #[must_use]
    pub fn merge_into(self, mut base: LineSnapshot) -> LineSnapshot {
        if let Some(v) = self.enabled {
            base.enabled = v;
        }
        if let Some(v) = self.point_count {
            base.point_count = v;
        }
        if let Some(v) = self.width_multiplier {
            base.width_multiplier = v;
        }
        if let Some(v) = self.closed_loop {
            base.closed_loop = v;
        }
        if let Some(v) = self.uv_scroll {
            base.uv_scroll = v;
        }
        if let Some(v) = self.emissive_intensity {
            base.emissive_intensity = v;
        }
        if let Some(v) = self.sorting_layer {
            base.sorting_layer = v;
        }
        if let Some(v) = self.order_in_layer {
            base.order_in_layer = v;
        }
        base
    }
}

/// Resolves an entity's effective [`LineSnapshot`] by merging optional lane `shadow` onto `cache`.
#[must_use]
pub fn resolve_line_snapshot(
    entity_bits: u64,
    cache: Option<&LineReadCache>,
    shadow: Option<&LineWriteShadow>,
) -> Option<LineSnapshot> {
    let base = cache.and_then(|c| c.snapshot(entity_bits))?;
    match shadow.and_then(|s| s.get(entity_bits)) {
        Some(ov) => Some(ov.merge_into(base)),
        None => Some(base),
    }
}

/// Per-lane sorted-`Vec` shadow overlay storing pending [`LineScriptCommand`] mutations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineWriteShadow {
    by_entity: Vec<(u64, LineEntityShadow)>,
}

impl LineWriteShadow {
    /// Clears all pending shadow overrides while retaining allocated `Vec` capacity.
    pub fn clear(&mut self) {
        self.by_entity.clear();
    }

    /// Removes shadowed overrides for one entity upon despawn.
    pub fn clear_entity(&mut self, entity_bits: u64) {
        sorted_remove(&mut self.by_entity, &entity_bits);
    }

    /// Returns the recorded shadow override for `entity_bits`, if any.
    #[must_use]
    pub fn get(&self, entity_bits: u64) -> Option<LineEntityShadow> {
        sorted_get(&self.by_entity, &entity_bits)
    }

    /// Records `cmd` into the sorted shadow table for immediate intra-tick getter reads.
    pub fn record_command(&mut self, cmd: &LineScriptCommand) {
        match cmd {
            LineScriptCommand::SetEnabled {
                entity_bits,
                enabled,
            } => {
                sorted_entry_or_default(&mut self.by_entity, *entity_bits).enabled = Some(*enabled);
            }
            LineScriptCommand::SetPoints {
                entity_bits,
                points,
            } => {
                sorted_entry_or_default(&mut self.by_entity, *entity_bits).point_count =
                    Some(points.len());
            }
            LineScriptCommand::SetPoints2D {
                entity_bits,
                points,
                ..
            } => {
                sorted_entry_or_default(&mut self.by_entity, *entity_bits).point_count =
                    Some(points.len());
            }
            LineScriptCommand::SetWidthMultiplier { entity_bits, width } => {
                sorted_entry_or_default(&mut self.by_entity, *entity_bits).width_multiplier =
                    Some(*width);
            }
            LineScriptCommand::SetClosedLoop {
                entity_bits,
                closed,
            } => {
                sorted_entry_or_default(&mut self.by_entity, *entity_bits).closed_loop =
                    Some(*closed);
            }
            LineScriptCommand::SetUvScroll {
                entity_bits,
                scroll,
            } => {
                sorted_entry_or_default(&mut self.by_entity, *entity_bits).uv_scroll =
                    Some(*scroll);
            }
            LineScriptCommand::SetEmissiveIntensity {
                entity_bits,
                intensity,
            } => {
                sorted_entry_or_default(&mut self.by_entity, *entity_bits).emissive_intensity =
                    Some(*intensity);
            }
            LineScriptCommand::SetSorting {
                entity_bits,
                sorting_layer,
                order_in_layer,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, *entity_bits);
                if let Some(layer) = sorting_layer {
                    entry.sorting_layer = Some(*layer);
                }
                if let Some(order) = order_in_layer {
                    entry.order_in_layer = Some(*order);
                }
            }
            LineScriptCommand::SetPoint { .. }
            | LineScriptCommand::BakeToModel { .. }
            | LineScriptCommand::BakeToCollider2D { .. } => {}
        }
    }
}
