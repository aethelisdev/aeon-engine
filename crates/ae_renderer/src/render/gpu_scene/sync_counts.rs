// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-slot mesh and indirect-eligibility tracking counters for [`super::sync::GpuSceneTracker`].

use super::allocator::GpuSceneSlotAllocator;
use super::types::{
    GPU_FLAG_INDIRECT_ELIGIBLE, GPU_FLAG_TRANSPARENT, GpuInstanceMeta, GpuInstanceSlot, GpuMeshId,
    GpuSceneDeltaBatch,
};

#[inline]
pub(super) const fn opaque_mesh_tracking_id(meta: &GpuInstanceMeta) -> Option<u32> {
    if (meta.flags & GPU_FLAG_TRANSPARENT) != 0 {
        return None;
    }
    Some(meta.mesh_id)
}

#[inline]
pub(super) const fn indirect_mesh_tracking_id(meta: &GpuInstanceMeta) -> Option<u32> {
    if (meta.flags & GPU_FLAG_TRANSPARENT) != 0 || (meta.flags & GPU_FLAG_INDIRECT_ELIGIBLE) == 0 {
        return None;
    }
    Some(meta.mesh_id)
}

#[inline]
fn adjust_mesh_count(
    prim_counts: &mut [u32; 6],
    model_counts: &mut Vec<u32>,
    mesh_id: u32,
    delta: i32,
) {
    if GpuMeshId(mesh_id).is_model() {
        let idx = (mesh_id & !(1 << 31)) as usize;
        if idx >= model_counts.len() {
            if delta <= 0 {
                return;
            }
            model_counts.resize(idx + 1, 0);
        }
        model_counts[idx] = model_counts[idx].saturating_add_signed(delta);
    } else if (mesh_id as usize) < prim_counts.len() {
        let idx = mesh_id as usize;
        prim_counts[idx] = prim_counts[idx].saturating_add_signed(delta);
    }
}

fn update_slot_table(
    slot_table: &mut Vec<u32>,
    prim_counts: &mut [u32; 6],
    model_counts: &mut Vec<u32>,
    slot_idx: usize,
    new_mesh_id: Option<u32>,
) -> i32 {
    if slot_table.len() <= slot_idx {
        slot_table.resize(slot_idx + 1, u32::MAX);
    }
    let old = slot_table[slot_idx];
    let target = new_mesh_id.unwrap_or(u32::MAX);
    if old == target {
        return 0;
    }
    let mut net_delta = 0;
    if old != u32::MAX {
        adjust_mesh_count(prim_counts, model_counts, old, -1);
        net_delta -= 1;
    }
    if target != u32::MAX {
        adjust_mesh_count(prim_counts, model_counts, target, 1);
        net_delta += 1;
    }
    slot_table[slot_idx] = target;
    net_delta
}

/// Compact per-slot opaque and GPU-indirect mesh counters synchronized incrementally with dirty slots.
#[derive(Default)]
pub(super) struct SlotMeshCounts {
    pub slot_mesh_ids: Vec<u32>,
    pub slot_indirect_mesh_ids: Vec<u32>,
    pub primitive_mesh_counts: [u32; 6],
    pub indirect_primitive_counts: [u32; 6],
    pub model_mesh_counts: Vec<u32>,
    pub indirect_model_counts: Vec<u32>,
    pub indirect_eligible_total: u32,
}

impl SlotMeshCounts {
    pub fn clear(&mut self) {
        self.slot_mesh_ids.clear();
        self.slot_indirect_mesh_ids.clear();
        self.primitive_mesh_counts = [0; 6];
        self.indirect_primitive_counts = [0; 6];
        self.model_mesh_counts.clear();
        self.indirect_model_counts.clear();
        self.indirect_eligible_total = 0;
    }

    pub fn record_slot(&mut self, slot: GpuInstanceSlot, meta: &GpuInstanceMeta) {
        let idx = slot.index();
        update_slot_table(
            &mut self.slot_mesh_ids,
            &mut self.primitive_mesh_counts,
            &mut self.model_mesh_counts,
            idx,
            opaque_mesh_tracking_id(meta),
        );
        if self.indirect_model_counts.len() < self.model_mesh_counts.len() {
            self.indirect_model_counts
                .resize(self.model_mesh_counts.len(), 0);
        }
        let indirect_delta = update_slot_table(
            &mut self.slot_indirect_mesh_ids,
            &mut self.indirect_primitive_counts,
            &mut self.indirect_model_counts,
            idx,
            indirect_mesh_tracking_id(meta),
        );
        self.indirect_eligible_total = self
            .indirect_eligible_total
            .saturating_add_signed(indirect_delta);
    }

    pub fn clear_slot(&mut self, slot_digests: &mut [u64], slot: GpuInstanceSlot) {
        let idx = slot.index();
        if let Some(d) = slot_digests.get_mut(idx) {
            *d = 0;
        }
        update_slot_table(
            &mut self.slot_mesh_ids,
            &mut self.primitive_mesh_counts,
            &mut self.model_mesh_counts,
            idx,
            None,
        );
        let indirect_delta = update_slot_table(
            &mut self.slot_indirect_mesh_ids,
            &mut self.indirect_primitive_counts,
            &mut self.indirect_model_counts,
            idx,
            None,
        );
        self.indirect_eligible_total = self
            .indirect_eligible_total
            .saturating_add_signed(indirect_delta);
    }

    pub fn free_slot_and_emit(
        &mut self,
        allocator: &mut GpuSceneSlotAllocator,
        slot_digests: &mut [u64],
        slot: GpuInstanceSlot,
        delta: &mut GpuSceneDeltaBatch,
    ) {
        if allocator.free_slot(slot).is_some() {
            self.clear_slot(slot_digests, slot);
            delta.push_freed(slot);
        }
    }
}