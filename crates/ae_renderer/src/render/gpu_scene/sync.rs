// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Incremental ECS-to-GPU delta synchronization (`GpuSceneTracker`).
//!
//! Processes only newly spawned/unhidden entities, [`ae_plugin_api::TransformDirty`] /
//! [`ae_plugin_api::VisualDirty`] entities, selection changes, and despawned/hidden owners
//! without re-scanning static 100k+ entity archetypes on clean frames.

use super::allocator::GpuSceneSlotAllocator;
use super::types::{
    GPU_FLAG_ACTIVE, GPU_FLAG_ALWAYS_VISIBLE, GPU_FLAG_MIRRORED, GPU_FLAG_SELECTED,
    GPU_FLAG_TRANSPARENT, GPU_FLAG_VISIBLE, GpuInstanceMeta, GpuInstanceSlot, GpuMeshId,
    GpuSceneDeltaBatch, GpuSceneSyncStats,
};
use crate::asset::{AssetHandle, AssetManager};
use crate::render::types::entity_stamp_set::EntityStampSet;
use crate::render::types::scene::{ExtractedReflectionProbe, PbrMaterialKey, RenderScene};
use crate::render::types::scene_extract::{
    AppearanceComponents, CullingMetaComponents, ParallelSceneQuery, TransformComponents,
    compute_culling_bounding_radius,
};
use ae_ecs::{Entity, World};
use ae_pbr::Instance;
use ae_plugin_api::{
    BoundingRadius, CharacterController, Hidden, PbrMaterial, PlayerTag, ReflectionProbe,
    TransformDirty, VisualDirty,
};
use ae_transform::SpatialGrid;
use std::collections::{HashMap, HashSet};

type DirtyTransformQuery<'a> = (
    Entity,
    &'a TransformDirty,
    TransformComponents<'a>,
    AppearanceComponents<'a>,
    CullingMetaComponents<'a>,
);

type DirtyVisualQuery<'a> = (
    Entity,
    &'a VisualDirty,
    TransformComponents<'a>,
    AppearanceComponents<'a>,
    CullingMetaComponents<'a>,
);

type SingleSyncQuery<'a> = (
    TransformComponents<'a>,
    AppearanceComponents<'a>,
    CullingMetaComponents<'a>,
);

/// Read-only inputs passed to [`GpuSceneTracker::sync_from_world`] each frame.
pub struct GpuSceneSyncParams<'a> {
    /// Active ECS world holding entities and transform/render components.
    pub world: &'a World,
    /// Loaded 3D model registry resolving bounding radii cleanly.
    pub asset_manager: &'a AssetManager,
    /// Active editor selection handles receiving outline tint flags.
    pub selected_entities: &'a HashSet<Entity>,
    /// Primary active selected entity highlighted at full selection weight, if any.
    pub active_entity: Option<Entity>,
    /// Spatial acceleration grid consulted for `always_visible` exemptions.
    pub spatial_grid: &'a SpatialGrid,
    /// Optional additional dirty entities (e.g., propagated hierarchy children without own marker).
    pub extra_dirty_entities: &'a [Entity],
}

struct SyncEmitContext<'a> {
    allocator: &'a mut GpuSceneSlotAllocator,
    slot_digests: &'a mut Vec<u64>,
    slot_mesh_ids: &'a mut Vec<u32>,
    primitive_mesh_counts: &'a mut [u32; 6],
    model_mesh_counts: &'a mut Vec<u32>,
    visited: &'a mut EntityStampSet,
    asset_manager: &'a AssetManager,
    selected_entities: &'a HashSet<Entity>,
    active_entity: Option<Entity>,
    spatial_grid: &'a SpatialGrid,
    reflection_probes: &'a [ExtractedReflectionProbe],
    material_dedup: &'a mut HashMap<PbrMaterialKey, u32>,
    materials: &'a mut Vec<PbrMaterial>,
    model_handle_to_id: &'a mut HashMap<AssetHandle, u32>,
    model_id_to_handle: &'a mut Vec<AssetHandle>,
    delta: &'a mut GpuSceneDeltaBatch,
}

/// Retained incremental ECS change tracker maintaining stable [`GpuInstanceSlot`] assignments and
/// emitting minimal [`GpuSceneDeltaBatch`] payloads per frame.
#[derive(Default)]
pub struct GpuSceneTracker {
    /// Stable free-list slot allocator mapping live renderable entities to GPU buffer slots.
    pub allocator: GpuSceneSlotAllocator,
    last_structural_revision: u64,
    has_initialized: bool,
    slot_digests: Vec<u64>,
    slot_mesh_ids: Vec<u32>,
    primitive_mesh_counts: [u32; 6],
    model_mesh_counts: Vec<u32>,
    material_dedup: HashMap<PbrMaterialKey, u32>,
    materials: Vec<PbrMaterial>,
    reflection_probes: Vec<ExtractedReflectionProbe>,
    prev_reflection_probes: Vec<ExtractedReflectionProbe>,
    model_handle_to_id: HashMap<AssetHandle, u32>,
    model_id_to_handle: Vec<AssetHandle>,
    prev_selected: HashSet<Entity>,
    prev_active_entity: Option<Entity>,
    visited_this_frame: EntityStampSet,
    stale_slots_scratch: Vec<GpuInstanceSlot>,
    dirty_entities_scratch: Vec<Entity>,
}

impl GpuSceneTracker {
    /// Synchronizes retained GPU scene slots and metadata against `params.world`, recording only
    /// newly spawned/unhidden, dirty-transformed/visual, selection-toggled, and despawned/hidden
    /// entities into `delta`.
    ///
    /// Clean static frames with unchanged `world.structural_revision()` and zero dirty archetypes
    /// execute in `O(1)` without scanning scene entities.
    pub fn sync_from_world(
        &mut self,
        params: &GpuSceneSyncParams<'_>,
        delta: &mut GpuSceneDeltaBatch,
    ) -> GpuSceneSyncStats {
        delta.clear();
        self.visited_this_frame.clear();

        let structural_rev = params.world.structural_revision();
        let structure_changed =
            !self.has_initialized || structural_rev != self.last_structural_revision;
        let probes_changed = self.refresh_reflection_probes(params.world, structure_changed);
        self.refresh_selection_delta(params);

        if structure_changed {
            self.reconcile_structural_changes(params, probes_changed, delta);
            self.last_structural_revision = structural_rev;
            self.has_initialized = true;
        } else {
            self.sync_dirty_archetypes(params, probes_changed, delta);
        }

        let freed_count = delta.freed_slots.len() as u32;
        let dirty_count = (delta.slots.len() as u32).saturating_sub(freed_count);
        GpuSceneSyncStats {
            structural_scan: structure_changed,
            live_slots: self.allocator.live_count() as u32,
            high_water_mark: self.allocator.high_water_mark(),
            dirty_updates: dirty_count,
            freed_slots: freed_count,
        }
    }

    /// Returns deduplicated PBR material overrides referenced by `GpuInstanceMeta::material_id - 1`.
    #[must_use]
    pub fn materials(&self) -> &[PbrMaterial] {
        &self.materials
    }

    /// Returns active sorted reflection probe metadata referenced by `GpuInstanceMeta::probe_id - 1`.
    #[must_use]
    pub fn reflection_probes(&self) -> &[ExtractedReflectionProbe] {
        &self.reflection_probes
    }

    /// Resolves a registered 3D model [`AssetHandle`] from a [`GpuMeshId`] returned in [`GpuInstanceMeta`].
    #[must_use]
    pub fn resolve_model_handle(&self, mesh_id: GpuMeshId) -> Option<AssetHandle> {
        if !mesh_id.is_model() {
            return None;
        }
        let idx = (mesh_id.0 & !(1 << 31)) as usize;
        self.model_id_to_handle.get(idx).copied()
    }

    /// Returns exact live opaque primitive slot counts ordered by [`Shape`] code (`0..=5`).
    #[inline]
    #[must_use]
    pub const fn primitive_mesh_counts(&self) -> &[u32; 6] {
        &self.primitive_mesh_counts
    }

    /// Returns exact live opaque slot counts per registered model index (`model_id_to_handle`).
    #[inline]
    #[must_use]
    pub fn model_mesh_counts(&self) -> &[u32] {
        &self.model_mesh_counts
    }

    /// Returns registered model asset handles indexed identically to [`Self::model_mesh_counts`].
    #[inline]
    #[must_use]
    pub fn model_handles(&self) -> &[AssetHandle] {
        &self.model_id_to_handle
    }

    /// Clears transient [`VisualDirty`] marker components across `world` after GPU scene delta sync.
    ///
    /// Allocates zero bytes on clean frames when no entity carries [`VisualDirty`].
    pub fn clear_visual_dirty(&mut self, world: &mut World) {
        self.dirty_entities_scratch.clear();
        for (entity, _) in world.query::<(Entity, &VisualDirty)>().iter() {
            self.dirty_entities_scratch.push(entity);
        }
        for &entity in &self.dirty_entities_scratch {
            let _ = world.remove_one::<VisualDirty>(entity);
        }
        if !self.dirty_entities_scratch.is_empty() {
            self.last_structural_revision = world.structural_revision();
        }
    }

    /// Advances the cached structural revision cleanly when transient frame markers
    /// ([`TransformDirty`] / [`VisualDirty`]) are cleared right after [`Self::sync_from_world`]
    /// so the next static frame avoids triggering a spurious full structural rescan.
    #[inline]
    pub fn acknowledge_marker_cleanup(&mut self, current_structural_revision: u64) {
        if self.has_initialized {
            self.last_structural_revision = current_structural_revision;
        }
    }

    /// Resets all tracked slot assignments and caches while preserving allocated heap capacity.
    pub fn clear(&mut self) {
        self.allocator.clear();
        self.last_structural_revision = 0;
        self.has_initialized = false;
        self.slot_digests.clear();
        self.slot_mesh_ids.clear();
        self.primitive_mesh_counts = [0; 6];
        self.model_mesh_counts.clear();
        self.material_dedup.clear();
        self.materials.clear();
        self.reflection_probes.clear();
        self.prev_reflection_probes.clear();
        self.model_handle_to_id.clear();
        self.model_id_to_handle.clear();
        self.prev_selected.clear();
        self.prev_active_entity = None;
        self.visited_this_frame.clear();
        self.stale_slots_scratch.clear();
        self.dirty_entities_scratch.clear();
    }

    fn refresh_reflection_probes(&mut self, world: &World, structure_changed: bool) -> bool {
        let probe_dirty = structure_changed
            || world
                .query::<(&ReflectionProbe, &TransformDirty)>()
                .iter()
                .next()
                .is_some()
            || world
                .query::<(&ReflectionProbe, &VisualDirty)>()
                .iter()
                .next()
                .is_some();
        if !probe_dirty {
            return false;
        }
        std::mem::swap(
            &mut self.prev_reflection_probes,
            &mut self.reflection_probes,
        );
        RenderScene::collect_reflection_probes_into(world, &mut self.reflection_probes);
        self.reflection_probes != self.prev_reflection_probes
    }

    fn refresh_selection_delta(&mut self, params: &GpuSceneSyncParams<'_>) {
        self.dirty_entities_scratch.clear();
        let active_changed = self.prev_active_entity != params.active_entity;
        let selection_set_changed = self.prev_selected.len() != params.selected_entities.len()
            || self
                .prev_selected
                .iter()
                .any(|e| !params.selected_entities.contains(e));

        if !active_changed && !selection_set_changed {
            return;
        }

        if selection_set_changed {
            for &old_ent in &self.prev_selected {
                if !params.selected_entities.contains(&old_ent) {
                    self.dirty_entities_scratch.push(old_ent);
                }
            }
            for &new_ent in params.selected_entities {
                if !self.prev_selected.contains(&new_ent) {
                    self.dirty_entities_scratch.push(new_ent);
                }
            }
            self.prev_selected.clear();
            for &e in params.selected_entities {
                self.prev_selected.insert(e);
            }
        }

        if active_changed {
            if let Some(prev) = self.prev_active_entity {
                self.dirty_entities_scratch.push(prev);
            }
            if let Some(curr) = params.active_entity {
                self.dirty_entities_scratch.push(curr);
            }
            self.prev_active_entity = params.active_entity;
        }
    }

    fn reconcile_structural_changes(
        &mut self,
        params: &GpuSceneSyncParams<'_>,
        probes_changed: bool,
        delta: &mut GpuSceneDeltaBatch,
    ) {
        self.stale_slots_scratch.clear();
        for (slot_idx, owner_opt) in self.allocator.slot_owners().iter().enumerate() {
            let Some(owner) = *owner_opt else {
                continue;
            };
            if !params.world.contains(owner) || params.world.has::<Hidden>(owner) {
                self.stale_slots_scratch
                    .push(GpuInstanceSlot(slot_idx as u32));
            }
        }
        for &slot in &self.stale_slots_scratch {
            free_and_emit_slot(
                &mut self.allocator,
                &mut self.slot_digests,
                &mut self.slot_mesh_ids,
                &mut self.primitive_mesh_counts,
                &mut self.model_mesh_counts,
                slot,
                delta,
            );
        }

        let mut ctx = SyncEmitContext {
            allocator: &mut self.allocator,
            slot_digests: &mut self.slot_digests,
            slot_mesh_ids: &mut self.slot_mesh_ids,
            primitive_mesh_counts: &mut self.primitive_mesh_counts,
            model_mesh_counts: &mut self.model_mesh_counts,
            visited: &mut self.visited_this_frame,
            asset_manager: params.asset_manager,
            selected_entities: params.selected_entities,
            active_entity: params.active_entity,
            spatial_grid: params.spatial_grid,
            reflection_probes: &self.reflection_probes,
            material_dedup: &mut self.material_dedup,
            materials: &mut self.materials,
            model_handle_to_id: &mut self.model_handle_to_id,
            model_id_to_handle: &mut self.model_id_to_handle,
            delta,
        };

        for (entity, transforms, appearance, (bounding_radius, kcc, player_tag, _)) in
            params.world.query::<ParallelSceneQuery<'_>>().iter()
        {
            let Some((instance, meta)) = build_slot_payload(
                &mut ctx,
                entity,
                transforms,
                appearance,
                (bounding_radius, kcc, player_tag),
            ) else {
                free_ctx_entity(&mut ctx, entity);
                continue;
            };

            let Some((slot, is_new)) = ctx.allocator.allocate_or_get(entity) else {
                continue;
            };
            ctx.visited.insert(entity);
            record_slot_mesh(
                ctx.slot_mesh_ids,
                ctx.primitive_mesh_counts,
                ctx.model_mesh_counts,
                slot,
                opaque_mesh_tracking_id(&meta),
            );
            let digest = compute_payload_digest(&instance, &meta);
            if ctx.slot_digests.len() <= slot.index() {
                ctx.slot_digests.resize(slot.index() + 1, 0);
            }
            let dirty = is_new
                || probes_changed
                || ctx.slot_digests[slot.index()] != digest
                || params.world.has::<TransformDirty>(entity)
                || params.world.has::<VisualDirty>(entity);
            if dirty {
                ctx.slot_digests[slot.index()] = digest;
                ctx.delta.push_update(slot, instance, meta);
            }
        }

        // Reclaim any live slot whose owner lost Position or renderable components in this world.
        self.stale_slots_scratch.clear();
        for (slot_idx, owner_opt) in self.allocator.slot_owners().iter().enumerate() {
            let Some(owner) = *owner_opt else {
                continue;
            };
            if self.visited_this_frame.insert(owner) {
                self.stale_slots_scratch
                    .push(GpuInstanceSlot(slot_idx as u32));
            }
        }
        for &slot in &self.stale_slots_scratch {
            free_and_emit_slot(
                &mut self.allocator,
                &mut self.slot_digests,
                &mut self.slot_mesh_ids,
                &mut self.primitive_mesh_counts,
                &mut self.model_mesh_counts,
                slot,
                delta,
            );
        }
    }

    fn sync_dirty_archetypes(
        &mut self,
        params: &GpuSceneSyncParams<'_>,
        probes_changed: bool,
        delta: &mut GpuSceneDeltaBatch,
    ) {
        let mut ctx = SyncEmitContext {
            allocator: &mut self.allocator,
            slot_digests: &mut self.slot_digests,
            slot_mesh_ids: &mut self.slot_mesh_ids,
            primitive_mesh_counts: &mut self.primitive_mesh_counts,
            model_mesh_counts: &mut self.model_mesh_counts,
            visited: &mut self.visited_this_frame,
            asset_manager: params.asset_manager,
            selected_entities: params.selected_entities,
            active_entity: params.active_entity,
            spatial_grid: params.spatial_grid,
            reflection_probes: &self.reflection_probes,
            material_dedup: &mut self.material_dedup,
            materials: &mut self.materials,
            model_handle_to_id: &mut self.model_handle_to_id,
            model_id_to_handle: &mut self.model_id_to_handle,
            delta,
        };

        for (entity, _, transforms, appearance, (r, kcc, tag, _)) in
            params.world.query::<DirtyTransformQuery<'_>>().iter()
        {
            emit_dirty_entity(&mut ctx, entity, transforms, appearance, (r, kcc, tag));
        }

        for (entity, _, transforms, appearance, (r, kcc, tag, _)) in
            params.world.query::<DirtyVisualQuery<'_>>().iter()
        {
            emit_dirty_entity(&mut ctx, entity, transforms, appearance, (r, kcc, tag));
        }

        for &entity in &self.dirty_entities_scratch {
            emit_single_entity_by_id(&mut ctx, params.world, entity);
        }

        for &entity in params.extra_dirty_entities {
            emit_single_entity_by_id(&mut ctx, params.world, entity);
        }

        if probes_changed {
            for (entity, transforms, appearance, (r, kcc, tag, _)) in
                params.world.query::<ParallelSceneQuery<'_>>().iter()
            {
                emit_dirty_entity(&mut ctx, entity, transforms, appearance, (r, kcc, tag));
            }
        }
    }
}

#[inline]
const fn opaque_mesh_tracking_id(meta: &GpuInstanceMeta) -> Option<u32> {
    if (meta.flags & GPU_FLAG_TRANSPARENT) != 0 {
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
    let id = GpuMeshId(mesh_id);
    if id.is_model() {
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

fn record_slot_mesh(
    slot_mesh_ids: &mut Vec<u32>,
    prim_counts: &mut [u32; 6],
    model_counts: &mut Vec<u32>,
    slot: GpuInstanceSlot,
    new_mesh_id: Option<u32>,
) {
    let idx = slot.index();
    if slot_mesh_ids.len() <= idx {
        slot_mesh_ids.resize(idx + 1, u32::MAX);
    }
    let old = slot_mesh_ids[idx];
    let target = new_mesh_id.unwrap_or(u32::MAX);
    if old == target {
        return;
    }
    if old != u32::MAX {
        adjust_mesh_count(prim_counts, model_counts, old, -1);
    }
    if target != u32::MAX {
        adjust_mesh_count(prim_counts, model_counts, target, 1);
    }
    slot_mesh_ids[idx] = target;
}

fn clear_slot_metadata(
    slot_digests: &mut [u64],
    slot_mesh_ids: &mut Vec<u32>,
    prim_counts: &mut [u32; 6],
    model_counts: &mut Vec<u32>,
    slot: GpuInstanceSlot,
) {
    if let Some(d) = slot_digests.get_mut(slot.index()) {
        *d = 0;
    }
    record_slot_mesh(slot_mesh_ids, prim_counts, model_counts, slot, None);
}

fn free_and_emit_slot(
    allocator: &mut GpuSceneSlotAllocator,
    slot_digests: &mut [u64],
    slot_mesh_ids: &mut Vec<u32>,
    prim_counts: &mut [u32; 6],
    model_counts: &mut Vec<u32>,
    slot: GpuInstanceSlot,
    delta: &mut GpuSceneDeltaBatch,
) {
    if allocator.free_slot(slot).is_some() {
        clear_slot_metadata(slot_digests, slot_mesh_ids, prim_counts, model_counts, slot);
        delta.push_freed(slot);
    }
}

fn free_ctx_entity(ctx: &mut SyncEmitContext<'_>, entity: Entity) {
    if let Some(slot) = ctx.allocator.free_entity(entity) {
        clear_slot_metadata(
            ctx.slot_digests,
            ctx.slot_mesh_ids,
            ctx.primitive_mesh_counts,
            ctx.model_mesh_counts,
            slot,
        );
        ctx.delta.push_freed(slot);
    }
}

fn emit_single_entity_by_id(ctx: &mut SyncEmitContext<'_>, world: &World, entity: Entity) {
    if !world.contains(entity) || world.has::<Hidden>(entity) {
        free_ctx_entity(ctx, entity);
        return;
    }
    let mut query = world.query_one::<SingleSyncQuery<'_>>(entity);
    if let Ok((transforms, appearance, (r, kcc, tag, _))) = query.get() {
        emit_dirty_entity(ctx, entity, transforms, appearance, (r, kcc, tag));
    }
}

fn emit_dirty_entity(
    ctx: &mut SyncEmitContext<'_>,
    entity: Entity,
    transforms: TransformComponents<'_>,
    appearance: AppearanceComponents<'_>,
    culling: (
        Option<&BoundingRadius>,
        Option<&CharacterController>,
        Option<&PlayerTag>,
    ),
) {
    if !ctx.visited.insert(entity) {
        return;
    }
    let Some((instance, meta)) = build_slot_payload(ctx, entity, transforms, appearance, culling)
    else {
        free_ctx_entity(ctx, entity);
        return;
    };
    let Some((slot, _is_new)) = ctx.allocator.allocate_or_get(entity) else {
        return;
    };
    record_slot_mesh(
        ctx.slot_mesh_ids,
        ctx.primitive_mesh_counts,
        ctx.model_mesh_counts,
        slot,
        opaque_mesh_tracking_id(&meta),
    );
    let digest = compute_payload_digest(&instance, &meta);
    if ctx.slot_digests.len() <= slot.index() {
        ctx.slot_digests.resize(slot.index() + 1, 0);
    }
    ctx.slot_digests[slot.index()] = digest;
    ctx.delta.push_update(slot, instance, meta);
}

fn build_slot_payload(
    ctx: &mut SyncEmitContext<'_>,
    entity: Entity,
    transforms: TransformComponents<'_>,
    appearance: AppearanceComponents<'_>,
    culling: (
        Option<&BoundingRadius>,
        Option<&CharacterController>,
        Option<&PlayerTag>,
    ),
) -> Option<(Instance, GpuInstanceMeta)> {
    let (pos, rot, scale, global_transform) = transforms;
    let (color, emissive, model_id, shape, sprite_id, sprite_renderer, lod_group, pbr_material) =
        appearance;

    if global_transform.is_none()
        && (!pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite())
    {
        return None;
    }
    let model_matrix = ae_transform::resolve_world_matrix(global_transform, Some(pos), rot, scale);
    let p_world = cgmath::Vector3::new(model_matrix.w.x, model_matrix.w.y, model_matrix.w.z);
    if !p_world.x.is_finite() || !p_world.y.is_finite() || !p_world.z.is_finite() {
        return None;
    }

    let base_color = color
        .map(|c| [c.r, c.g, c.b, c.a])
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    let is_selected = !ctx.selected_entities.is_empty() && ctx.selected_entities.contains(&entity);
    let final_color = if is_selected {
        [
            (base_color[0] * 1.1 + 0.1).min(1.0),
            (base_color[1] * 1.1 + 0.15).min(1.0),
            (base_color[2] * 1.1 + 0.2).min(1.0),
            base_color[3],
        ]
    } else {
        base_color
    };
    let emissive_rgb = emissive.map_or([0.0; 3], |em| em.hdr_color());
    let mut instance = Instance {
        model_matrix: Into::<[[f32; 4]; 4]>::into(model_matrix),
        color: final_color,
        emissive: [emissive_rgb[0], emissive_rgb[1], emissive_rgb[2], 1.0],
    };

    let active_model_handle = model_id
        .map(|m| m.0)
        .or_else(|| lod_group.map(|lod| lod.lod_0));
    let mut transparent = false;
    let mesh_id = if let Some(m_handle) = active_model_handle {
        let model_idx = *ctx.model_handle_to_id.entry(m_handle).or_insert_with(|| {
            let idx = ctx.model_id_to_handle.len() as u32;
            ctx.model_id_to_handle.push(m_handle);
            idx
        });
        GpuMeshId::from_model_index(model_idx)
    } else if let Some(s) = shape {
        GpuMeshId::from_shape(*s)
    } else if sprite_id.is_some() || sprite_renderer.and_then(|sr| sr.texture).is_some() {
        transparent = true;
        if let Some(sr) = sprite_renderer {
            instance.color = [
                instance.color[0] * sr.tint[0],
                instance.color[1] * sr.tint[1],
                instance.color[2] * sr.tint[2],
                instance.color[3] * sr.tint[3],
            ];
        }
        GpuMeshId::sprite_3d()
    } else {
        return None;
    };

    let (bounding_radius, kcc, player_tag) = culling;
    let scale_arr = scale.map_or([1.0, 1.0, 1.0], |s| [s.x, s.y, s.z]);
    let culling_radius =
        compute_culling_bounding_radius(ctx.asset_manager, bounding_radius, model_id, scale_arr);

    let is_mirrored = if let Some(s) = scale {
        (s.x * s.y * s.z) < 0.0
    } else {
        instance.is_mirrored()
    };
    let is_always_visible = kcc.is_some()
        || player_tag.is_some()
        || scale_arr[0] > 10.0
        || scale_arr[2] > 10.0
        || is_selected
        || ctx.spatial_grid.is_always_visible(entity);

    let probe_id = if ctx.reflection_probes.is_empty() {
        0
    } else {
        RenderScene::select_probe_for_point(
            ctx.reflection_probes,
            [p_world.x, p_world.y, p_world.z],
        )
    };
    let material_id = match pbr_material {
        Some(mat) => {
            let key = PbrMaterialKey::from_component(mat);
            *ctx.material_dedup.entry(key).or_insert_with(|| {
                ctx.materials.push(*mat);
                ctx.materials.len() as u32
            })
        }
        None => 0,
    };

    let mut flags = GPU_FLAG_ACTIVE | GPU_FLAG_VISIBLE;
    if is_mirrored {
        flags |= GPU_FLAG_MIRRORED;
    }
    if is_always_visible {
        flags |= GPU_FLAG_ALWAYS_VISIBLE;
    }
    if is_selected {
        flags |= GPU_FLAG_SELECTED;
    }
    if transparent {
        flags |= GPU_FLAG_TRANSPARENT;
    }
    let _ = ctx.active_entity;

    let meta = GpuInstanceMeta {
        bounding_sphere: [p_world.x, p_world.y, p_world.z, culling_radius],
        material_id,
        probe_id,
        mesh_id: mesh_id.0,
        flags,
    };
    Some((instance, meta))
}

#[inline]
fn compute_payload_digest(instance: &Instance, meta: &GpuInstanceMeta) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytemuck::bytes_of(instance)
        .iter()
        .chain(bytemuck::bytes_of(meta).iter())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}