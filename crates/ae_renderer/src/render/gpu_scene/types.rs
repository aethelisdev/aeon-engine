// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data types, packed mesh identifiers, bitflags, and delta staging containers for [`super`].

use ae_pbr::Instance;
use ae_plugin_api::Shape;

/// Flag indicating an allocated, live GPU scene slot containing valid entity data.
pub const GPU_FLAG_ACTIVE: u32 = 1 << 0;
/// Flag indicating the entity is visible (`!Hidden` with valid finite world transform).
pub const GPU_FLAG_VISIBLE: u32 = 1 << 1;
/// Flag indicating negative determinant world scale requiring reversed backface culling.
pub const GPU_FLAG_MIRRORED: u32 = 1 << 2;
/// Flag exempting large, selected, player, or spatial-override entities from distance culling.
pub const GPU_FLAG_ALWAYS_VISIBLE: u32 = 1 << 3;
/// Flag indicating the entity is currently highlighted in editor selection outlines.
pub const GPU_FLAG_SELECTED: u32 = 1 << 4;
/// Flag indicating alpha-blended sprite/billboard submission rather than opaque instancing.
pub const GPU_FLAG_TRANSPARENT: u32 = 1 << 5;
/// Flag indicating the slot qualifies for GPU-driven indirect Forward/Prepass/Shadow execution
/// (opaque, positive-determinant winding, global sky IBL, single-mesh, zero custom textures).
pub const GPU_FLAG_INDIRECT_ELIGIBLE: u32 = 1 << 6;

const MODEL_MESH_BIT: u32 = 1 << 31;

/// Persistent zero-based index into the retained GPU scene instance and metadata buffers.
///
/// Allocated per live renderable entity and recycled via LIFO free-list without swap-remove so
/// unrelated entities never shift slots across frames.
#[repr(transparent)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GpuInstanceSlot(pub u32);

impl GpuInstanceSlot {
    /// Sentinel value representing an unallocated or invalid GPU scene slot.
    pub const INVALID: Self = Self(u32::MAX);

    /// Returns `true` when this handle points to a valid non-sentinel slot index.
    #[inline]
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 != u32::MAX
    }

    /// Returns the slot index as `usize` for array/buffer offset indexing.
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Compact 32-bit mesh identifier distinguishing built-in primitives from registered 3D models.
#[repr(transparent)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct GpuMeshId(pub u32);

impl GpuMeshId {
    /// Encodes a primitive [`Shape`] (`0..=5`) into a non-model [`GpuMeshId`].
    #[inline]
    #[must_use]
    pub const fn from_shape(shape: Shape) -> Self {
        let code = match shape {
            Shape::Triangle => 0,
            Shape::Cube => 1,
            Shape::Sphere => 2,
            Shape::Cylinder => 3,
            Shape::Capsule => 4,
            Shape::Torus => 5,
        };
        Self(code)
    }

    /// Encodes a 3D billboard sprite quad mesh (`6`).
    #[inline]
    #[must_use]
    pub const fn sprite_3d() -> Self {
        Self(6)
    }

    /// Encodes a dense zero-based model asset registry index with the high model discriminator bit set.
    #[inline]
    #[must_use]
    pub const fn from_model_index(index: u32) -> Self {
        Self((index & !MODEL_MESH_BIT) | MODEL_MESH_BIT)
    }

    /// Returns `true` when this mesh identifier references a registered 3D model asset.
    #[inline]
    #[must_use]
    pub const fn is_model(self) -> bool {
        (self.0 & MODEL_MESH_BIT) != 0
    }
}

/// Persistent GPU metadata paired 1:1 with [`ae_pbr::Instance`] at each [`GpuInstanceSlot`].
///
/// Padded cleanly to 32 bytes for aligned WGSL storage buffer access in GPU culling and material-
/// indexed indirect draw passes.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuInstanceMeta {
    /// World-space bounding sphere `[center_x, center_y, center_z, radius]`.
    pub bounding_sphere: [f32; 4],
    /// 1-based material override slot (`0` selects default shader parameters).
    pub material_id: u32,
    /// 1-based local reflection probe slot (`0` selects global sky environment IBL).
    pub probe_id: u32,
    /// Packed primitive or 3D model identifier ([`GpuMeshId::0`]).
    pub mesh_id: u32,
    /// Packed visibility and draw-state bitflags (`GPU_FLAG_*`).
    pub flags: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GpuInstanceMeta>() == 32);
    assert!(core::mem::align_of::<GpuInstanceMeta>() <= 16);
};

/// Retained CPU-side batch of dirty instance writes and slot deactivations emitted per frame.
///
/// Vectors retain heap capacity across frames via [`Self::clear`] so steady-state static frames
/// allocate zero bytes.
#[derive(Default, Debug, Clone)]
pub struct GpuSceneDeltaBatch {
    /// Target [`GpuInstanceSlot`] indices receiving updated instance/meta payloads this frame.
    pub slots: Vec<GpuInstanceSlot>,
    /// Updated [`ae_pbr::Instance`] payloads indexed in lockstep with [`Self::slots`].
    pub instances: Vec<Instance>,
    /// Updated [`GpuInstanceMeta`] payloads indexed in lockstep with [`Self::slots`].
    pub metas: Vec<GpuInstanceMeta>,
    /// Subset of slots deactivated this frame via entity despawn, hiding, or component removal.
    pub freed_slots: Vec<GpuInstanceSlot>,
}

impl GpuSceneDeltaBatch {
    /// Clears all staged slot updates while preserving allocated vector capacities.
    #[inline]
    pub fn clear(&mut self) {
        self.slots.clear();
        self.instances.clear();
        self.metas.clear();
        self.freed_slots.clear();
    }

    /// Appends a live or updated entity payload for GPU upload at `slot`.
    #[inline]
    pub fn push_update(
        &mut self,
        slot: GpuInstanceSlot,
        instance: Instance,
        meta: GpuInstanceMeta,
    ) {
        self.slots.push(slot);
        self.instances.push(instance);
        self.metas.push(meta);
    }

    /// Records a deactivated slot so GPU storage zeros out its `flags` and skips draw culling.
    #[inline]
    pub fn push_freed(&mut self, slot: GpuInstanceSlot) {
        self.slots.push(slot);
        self.instances.push(Instance::default());
        self.metas.push(GpuInstanceMeta::default());
        self.freed_slots.push(slot);
    }

    /// Returns total dirty writes (updates plus deactivations) queued for upload this frame.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Returns `true` when zero dirty slot updates or deactivations occurred this frame.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Merges `newer` slot updates into `self` in-place (overwriting matching slots cleanly) so
    /// deltas accumulated across skipped render frames never lose writes or duplicate slots.
    pub fn merge_from(&mut self, newer: &Self) {
        if newer.is_empty() {
            return;
        }
        if self.is_empty() {
            self.slots.extend_from_slice(&newer.slots);
            self.instances.extend_from_slice(&newer.instances);
            self.metas.extend_from_slice(&newer.metas);
            self.freed_slots.extend_from_slice(&newer.freed_slots);
            return;
        }
        for (i, &slot) in newer.slots.iter().enumerate() {
            if let Some(pos) = self.slots.iter().position(|&s| s == slot) {
                self.instances[pos] = newer.instances[i];
                self.metas[pos] = newer.metas[i];
            } else {
                self.slots.push(slot);
                self.instances.push(newer.instances[i]);
                self.metas.push(newer.metas[i]);
            }
        }
        for &freed in &newer.freed_slots {
            if !self.freed_slots.contains(&freed) {
                self.freed_slots.push(freed);
            }
        }
        // If a freed slot was later re-allocated and updated, drop it from freed_slots cleanly.
        self.freed_slots.retain(|&freed| {
            !newer
                .slots
                .iter()
                .enumerate()
                .any(|(i, &s)| s == freed && (newer.metas[i].flags & GPU_FLAG_ACTIVE) != 0)
        });
    }
}

/// Summary telemetry emitted by [`super::GpuSceneTracker::sync_from_world`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuSceneSyncStats {
    /// `true` when `world.structural_revision()` triggered structural spawn/despawn reconciliation.
    pub structural_scan: bool,
    /// Total currently live allocated GPU slots.
    pub live_slots: u32,
    /// Upper slot watermark (`live_slots + free_slots.len()`) bounding GPU buffer size.
    pub high_water_mark: u32,
    /// Number of newly allocated or dirty-updated slots queued this frame (excluding freed slots).
    pub dirty_updates: u32,
    /// Number of slots deactivated and returned to the free-list this frame.
    pub freed_slots: u32,
}
