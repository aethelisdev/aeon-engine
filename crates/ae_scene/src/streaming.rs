// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime world partition streaming coordinator linking `ae_world` chunks, cell-indexed
//! `.aesave` deltas, cross-cell [`PendingGuidResolver`], `AssetManager` reference counting,
//! and floating-origin camera-relative stability.

use ae_ecs::{Entity, EntityCommandBuffer, World, component_type_hash};
use ae_plugin_api::{
    BoundingRadius, Children, EntityGuid, LodGroup, ModelId, Parent, Position, SpriteId,
};
use ae_renderer::asset::AssetManager;
use ae_renderer::camera::FloatingOrigin;
use ae_renderer::render::RenderState;
use ae_world::{
    CellDelta, CellStreamingPlanner, DiskVfsProvider, EntityRecord, GuidGenerator, PartitionCell,
    PendingGuidLink, PendingGuidResolver, ResolvedGuidLink, SCENE_ASSET_BINDING_TYPE,
    SceneAssetBinding, SpatialCellCoord, VfsProvider, WorldDeltaSnapshot,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

/// Summary metrics emitted after advancing [`RuntimeStreamingManager::step`] for one frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamingStepReport {
    /// Spatial chunks streamed into the live ECS world during this tick.
    pub loaded_cells: Vec<SpatialCellCoord>,
    /// Spatial chunks removed from the live ECS world during this tick.
    pub unloaded_cells: Vec<SpatialCellCoord>,
    /// Total entities spawned across all newly loaded chunks (including save deltas).
    pub spawned_entities: usize,
    /// Total entities despawned across unloaded chunks (excluding relocated entities).
    pub despawned_entities: usize,
    /// Cross-cell [`EntityGuid`] links resolved by chunks loaded during this tick.
    pub resolved_links: Vec<ResolvedGuidLink>,
}

/// Orchestrates runtime open-world spatial chunk streaming backed by any [`VfsProvider`].
///
/// Handles:
/// - Hysteresis chunk load/unload scheduling via [`CellStreamingPlanner`],
/// - `O(log C)` per-cell `.aesave` [`CellDelta`] filtering and asymmetric `relocate_entity` replay,
/// - Deferred cross-cell parent and custom [`PendingGuidResolver`] link binding,
/// - Runtime boundary migration tracking so moving entities are never despawned with old cells,
/// - `AssetManager` reference-counted GPU resource retention across neighboring chunks.
pub struct RuntimeStreamingManager {
    planner: CellStreamingPlanner,
    guid_resolver: PendingGuidResolver,
    available_cells: HashSet<SpatialCellCoord>,
    loaded_cells: HashSet<SpatialCellCoord>,
    guid_to_entity: HashMap<EntityGuid, Entity>,
    entity_to_guid: HashMap<Entity, EntityGuid>,
    floating_origin: FloatingOrigin,
    vfs: Arc<dyn VfsProvider>,
    save_delta: Option<WorldDeltaSnapshot>,
    known_hashes: HashSet<u64>,
    pending_parent_links: HashMap<EntityGuid, Vec<Entity>>,
    scene_handle: Option<ae_plugin_api::SceneHandle>,
}

impl RuntimeStreamingManager {
    /// Creates a streaming manager backed by any thread-safe [`VfsProvider`] (`.aepak` or disk).
    #[must_use]
    pub fn new(
        vfs: Arc<dyn VfsProvider>,
        cell_size: f32,
        load_radius: i32,
        unload_radius: i32,
        available_cells: HashSet<SpatialCellCoord>,
    ) -> Self {
        let mut known_hashes = crate::scene_component_registry().known_type_hashes();
        known_hashes.insert(component_type_hash(SCENE_ASSET_BINDING_TYPE));
        Self {
            planner: CellStreamingPlanner::new(cell_size, load_radius, unload_radius),
            guid_resolver: PendingGuidResolver::new(),
            available_cells,
            loaded_cells: HashSet::new(),
            guid_to_entity: HashMap::new(),
            entity_to_guid: HashMap::new(),
            floating_origin: FloatingOrigin::new(SpatialCellCoord::ZERO, cell_size),
            vfs,
            save_delta: None,
            known_hashes,
            pending_parent_links: HashMap::new(),
            scene_handle: None,
        }
    }

    /// Assigns the owning [`ae_plugin_api::SceneHandle`] so streamed-in chunk entities
    /// automatically receive matching [`ae_plugin_api::SceneMembership`].
    pub fn set_scene_handle(&mut self, scene: ae_plugin_api::SceneHandle) {
        self.scene_handle = scene.is_valid().then_some(scene);
    }

    /// Returns the owning [`ae_plugin_api::SceneHandle`], if configured.
    #[inline]
    #[must_use]
    pub const fn scene_handle(&self) -> Option<ae_plugin_api::SceneHandle> {
        self.scene_handle
    }

    /// Creates a streaming manager rooted at a partitioned world directory (`Worlds/<Name>/`)
    /// and seeds it with already-loaded cells and live ECS entities.
    #[must_use]
    pub fn from_world_dir(
        world_dir: &Path,
        cell_size: f32,
        load_radius: i32,
        unload_radius: i32,
        available_cells: HashSet<SpatialCellCoord>,
        initially_loaded_cells: HashSet<SpatialCellCoord>,
        world: &World,
    ) -> Self {
        let vfs: Arc<dyn VfsProvider> = Arc::new(DiskVfsProvider::new(world_dir));
        let mut mgr = Self::new(vfs, cell_size, load_radius, unload_radius, available_cells);
        mgr.seed_loaded_world(initially_loaded_cells, world);
        mgr
    }

    /// Registers already-spawned partitioned entities from an initial full-world load so
    /// subsequent Play-mode streaming can unload/reload chunks cleanly.
    pub fn seed_loaded_world(
        &mut self,
        initially_loaded_cells: HashSet<SpatialCellCoord>,
        world: &World,
    ) {
        self.loaded_cells = initially_loaded_cells;
        let persistent = crate::scene_scope::collect_persistent_subtree_entities(world);
        for entity_ref in world.iter() {
            let ent = entity_ref.entity();
            if persistent.contains(&ent) || entity_ref.has::<ae_plugin_api::Parent>() {
                continue;
            }
            if let Some(expected_scene) = self.scene_handle
                && let Some(member) = entity_ref.get_copied::<ae_plugin_api::SceneMembership>()
                && member.scene != expected_scene
            {
                continue;
            }
            let Some(guid) = entity_ref.get_copied::<EntityGuid>() else {
                continue;
            };
            if guid.is_nil() {
                continue;
            }
            let Some(pos) = entity_ref.get_copied::<Position>() else {
                continue;
            };
            let cell =
                SpatialCellCoord::from_world_pos([pos.x, pos.y, pos.z], self.planner.cell_size);
            if !self.loaded_cells.contains(&cell) {
                continue;
            }
            self.guid_to_entity.insert(guid, ent);
            self.entity_to_guid.insert(ent, guid);
            self.guid_resolver.on_entity_spawned(cell, guid);
        }
    }

    /// Replaces the active cell-indexed runtime [`WorldDeltaSnapshot`] applied when loading chunks.
    pub fn set_save_delta(&mut self, delta: Option<WorldDeltaSnapshot>) {
        self.save_delta = delta;
    }

    /// Returns an immutable reference to the active [`VfsProvider`].
    #[must_use]
    pub fn vfs(&self) -> &Arc<dyn VfsProvider> {
        &self.vfs
    }

    /// Returns the active [`FloatingOrigin`] anchor updated from the camera's containing cell.
    #[must_use]
    pub const fn floating_origin(&self) -> FloatingOrigin {
        self.floating_origin
    }

    /// Returns the number of spatial cells currently resident in memory.
    #[must_use]
    pub fn loaded_cell_count(&self) -> usize {
        self.loaded_cells.len()
    }

    /// Returns `true` when `coord` is currently loaded.
    #[must_use]
    pub fn is_cell_loaded(&self, coord: SpatialCellCoord) -> bool {
        self.loaded_cells.contains(&coord)
    }

    /// Resolves a live [`Entity`] handle by persistent [`EntityGuid`], if currently streamed in.
    #[must_use]
    pub fn resolve_entity(&self, guid: EntityGuid) -> Option<Entity> {
        self.guid_to_entity.get(&guid).copied()
    }

    /// Registers a cross-cell [`EntityGuid`] dependency; resolves immediately when present or queues
    /// until the target entity's chunk streams into memory.
    pub fn register_cross_cell_link(&mut self, link: PendingGuidLink) -> Option<ResolvedGuidLink> {
        self.guid_resolver.register_or_queue(link)
    }

    /// Advances runtime chunk streaming for the current `camera_pos`:
    /// 1. Updates floating origin and runtime entity cell-boundary ownership.
    /// 2. Unloads distant cells outside `unload_radius`, dropping GPU assets via ref-counting.
    /// 3. Streams missing cells inside `load_radius` (bounded by `max_loads_per_tick`), applies
    ///    `O(log C)` per-cell save deltas, and resolves deferred cross-cell links.
    pub fn step<F>(
        &mut self,
        world: &mut World,
        asset_manager: &mut AssetManager,
        camera_pos: [f32; 3],
        max_loads_per_tick: usize,
        mut on_asset_binding: F,
    ) -> StreamingStepReport
    where
        F: FnMut(&mut World, &mut AssetManager, Entity, &SceneAssetBinding),
    {
        self.floating_origin.cell =
            SpatialCellCoord::from_world_pos(camera_pos, self.planner.cell_size);
        self.sync_entity_cell_migrations(world);

        let plan = self
            .planner
            .plan(camera_pos, &self.available_cells, &self.loaded_cells);

        let mut report = StreamingStepReport::default();
        self.unload_cells(&plan.to_unload, world, asset_manager, &mut report);

        let load_budget = if max_loads_per_tick == 0 {
            plan.to_load.len()
        } else {
            max_loads_per_tick.min(plan.to_load.len())
        };
        for &cell_coord in plan.to_load.iter().take(load_budget) {
            if let Err(err) = self.load_single_cell(
                cell_coord,
                world,
                asset_manager,
                &mut on_asset_binding,
                &mut report,
            ) {
                log::warn!("Streaming load failed for cell {cell_coord:?}: {err}");
            }
        }

        report
    }

    fn sync_entity_cell_migrations(&mut self, world: &World) {
        let mut moved: Vec<(EntityGuid, SpatialCellCoord)> = Vec::new();
        for (&guid, &ent) in &self.guid_to_entity {
            if let Ok(pos) = world.get_copied::<Position>(ent) {
                let current_cell =
                    SpatialCellCoord::from_world_pos([pos.x, pos.y, pos.z], self.planner.cell_size);
                if self.guid_resolver.entity_cell(guid) != Some(current_cell) {
                    moved.push((guid, current_cell));
                }
            }
        }
        for (guid, new_cell) in moved {
            self.guid_resolver.on_entity_moved_cell(guid, new_cell);
        }
    }

    fn unload_cells(
        &mut self,
        cells: &[SpatialCellCoord],
        world: &mut World,
        asset_manager: &mut AssetManager,
        report: &mut StreamingStepReport,
    ) {
        if cells.is_empty() {
            return;
        }
        let persistent = crate::scene_scope::collect_persistent_subtree_entities(world);
        let mut cmd = EntityCommandBuffer::new();
        for &cell in cells {
            if !self.loaded_cells.remove(&cell) {
                continue;
            }
            let despawn_guids = self.guid_resolver.on_cell_unloaded(cell);
            for guid in despawn_guids {
                self.pending_parent_links.remove(&guid);
                if let Some(entity) = self.guid_to_entity.remove(&guid) {
                    self.entity_to_guid.remove(&entity);
                    if persistent.contains(&entity) {
                        continue;
                    }
                    if let Some(expected_scene) = self.scene_handle
                        && let Ok(member) =
                            world.get_copied::<ae_plugin_api::SceneMembership>(entity)
                        && member.scene != expected_scene
                    {
                        continue;
                    }
                    release_entity_assets(world, asset_manager, entity);
                    cmd.despawn(entity);
                    report.despawned_entities += 1;
                }
            }
            report.unloaded_cells.push(cell);
        }
        cmd.apply(world);
    }

    fn load_single_cell<F>(
        &mut self,
        cell_coord: SpatialCellCoord,
        world: &mut World,
        asset_manager: &mut AssetManager,
        on_asset_binding: &mut F,
        report: &mut StreamingStepReport,
    ) -> Result<(), String>
    where
        F: FnMut(&mut World, &mut AssetManager, Entity, &SceneAssetBinding),
    {
        let rel_path = cell_coord.relative_chunk_path();
        let bytes = self.vfs.read_bytes(&rel_path).map_err(|e| e.to_string())?;
        let chunk = PartitionCell::decode_chunk(&bytes, Some(&self.known_hashes))
            .map_err(|e| e.to_string())?;
        let cell_delta = self
            .save_delta
            .as_ref()
            .and_then(|snap| snap.delta_for_cell(cell_coord));

        let records = collect_effective_cell_records(chunk.entities, cell_delta);
        let spawned_guids =
            self.spawn_cell_records(records, world, asset_manager, on_asset_binding);

        report.spawned_entities += spawned_guids.len();
        self.loaded_cells.insert(cell_coord);
        let resolved = self.guid_resolver.on_cell_loaded(cell_coord, spawned_guids);
        report.resolved_links.extend(resolved);
        report.loaded_cells.push(cell_coord);
        Ok(())
    }

    fn spawn_cell_records<F>(
        &mut self,
        records: Vec<EntityRecord>,
        world: &mut World,
        asset_manager: &mut AssetManager,
        on_asset_binding: &mut F,
    ) -> Vec<EntityGuid>
    where
        F: FnMut(&mut World, &mut AssetManager, Entity, &SceneAssetBinding),
    {
        let registry = crate::scene_component_registry();
        let binding_hash = component_type_hash(SCENE_ASSET_BINDING_TYPE);
        let persist_hash = component_type_hash("PersistAcrossScenes");
        let mut guid_gen = GuidGenerator::new();
        let mut spawned_guids = Vec::with_capacity(records.len());
        let mut existing_persistent_sources: HashSet<EntityGuid> = HashSet::new();
        let mut existing_persistent_guids: HashSet<EntityGuid> = HashSet::new();
        for er in world.iter() {
            let Some(guid) = er.get_copied::<EntityGuid>().filter(|g| !g.is_nil()) else {
                continue;
            };
            if let Some(marker) = er.get_copied::<ae_plugin_api::PersistAcrossScenes>() {
                existing_persistent_sources.insert(marker.effective_source_guid(guid));
                existing_persistent_guids.insert(guid);
            } else if er
                .get_copied::<ae_plugin_api::SceneMembership>()
                .is_some_and(|m| m.scene == ae_plugin_api::SceneHandle::PERSISTENT)
            {
                existing_persistent_guids.insert(guid);
            }
        }
        let (skipped, inherits_persistent) =
            crate::scene_scope::spawn::compute_streaming_persistent_plan(
                &records,
                registry,
                persist_hash,
                &existing_persistent_sources,
                &existing_persistent_guids,
            );

        for (idx, rec) in records.into_iter().enumerate() {
            if skipped[idx] || (!rec.guid.is_nil() && self.guid_to_entity.contains_key(&rec.guid)) {
                continue;
            }
            let entity_guid = if rec.guid.is_nil() {
                guid_gen.next_entity_guid()
            } else {
                rec.guid
            };
            let entity = world.spawn((entity_guid,));
            self.guid_to_entity.insert(entity_guid, entity);
            self.entity_to_guid.insert(entity, entity_guid);
            spawned_guids.push(entity_guid);

            crate::scene_scope::decode_and_bind_entity_record(
                registry,
                binding_hash,
                &rec,
                world,
                asset_manager,
                entity,
                on_asset_binding,
            );
            if let Ok(m) = world.get_mut::<ae_plugin_api::PersistAcrossScenes>(entity) {
                m.ensure_source_guid(entity_guid);
                let _ = world.insert_one(
                    entity,
                    ae_plugin_api::SceneMembership::new(ae_plugin_api::SceneHandle::PERSISTENT),
                );
            } else if inherits_persistent[idx] {
                let _ = world.insert_one(
                    entity,
                    ae_plugin_api::SceneMembership::new(ae_plugin_api::SceneHandle::PERSISTENT),
                );
            } else if let Some(scene) = self.scene_handle {
                let _ = world.insert_one(entity, ae_plugin_api::SceneMembership::new(scene));
            }
            if let Some(parent_guid) = rec.parent_guid {
                self.attach_or_defer_parent(world, entity, parent_guid);
            }
            self.resolve_pending_children_for(world, entity_guid, entity);
        }

        spawned_guids
    }

    fn attach_or_defer_parent(
        &mut self,
        world: &mut World,
        child: Entity,
        parent_guid: EntityGuid,
    ) {
        if let Some(&parent_ent) = self.guid_to_entity.get(&parent_guid) {
            link_parent_child(world, child, parent_ent);
        } else {
            self.pending_parent_links
                .entry(parent_guid)
                .or_default()
                .push(child);
        }
    }

    fn resolve_pending_children_for(
        &mut self,
        world: &mut World,
        parent_guid: EntityGuid,
        parent_ent: Entity,
    ) {
        if let Some(children) = self.pending_parent_links.remove(&parent_guid) {
            for child in children {
                if world.contains(child) {
                    link_parent_child(world, child, parent_ent);
                }
            }
        }
    }
}

pub(crate) fn link_parent_child(world: &mut World, child: Entity, parent: Entity) {
    let _ = world.insert_one(child, Parent(parent));
    if let Ok(list) = world.get_mut::<Children>(parent) {
        if !list.0.contains(&child) {
            list.0.push(child);
        }
    } else {
        let _ = world.insert_one(parent, Children(vec![child]));
    }
}

/// GPU asset slot kind yielded by [`visit_entity_asset_handles`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntityAssetSlot {
    Model,
    Texture,
    Shader,
}

/// Visits every GPU asset handle (`ModelId`, `LodGroup`, `SpriteId`, and `LineRenderer` texture,
/// `uv1.texture`, and `custom_shader` slots) currently referenced by `entity`.
///
/// Shared SSOT consumed by both [`release_entity_assets`] and `StagingAssetPins::pin_world_entities`
/// so pin and release handle coverage never drifts.
pub(crate) fn visit_entity_asset_handles(
    world: &World,
    entity: Entity,
    mut on_handle: impl FnMut(EntityAssetSlot, ae_renderer::asset::AssetHandle),
) {
    if let Ok(model_id) = world.get_copied::<ModelId>(entity) {
        on_handle(EntityAssetSlot::Model, model_id.0);
    }
    if let Ok(lg) = world.get_copied::<LodGroup>(entity) {
        on_handle(EntityAssetSlot::Model, lg.lod_0);
        if let Some(l1) = lg.lod_1 {
            on_handle(EntityAssetSlot::Model, l1);
        }
        if let Some(l2) = lg.lod_2 {
            on_handle(EntityAssetSlot::Model, l2);
        }
    }
    if let Ok(sprite_id) = world.get_copied::<SpriteId>(entity) {
        on_handle(EntityAssetSlot::Texture, sprite_id.0);
    } else if let Ok(Some(tex)) =
        world.inspect::<ae_plugin_api::SpriteRenderer, _>(entity, |sr| sr.texture)
    {
        on_handle(EntityAssetSlot::Texture, tex);
    }
    if let Ok(line) = world.get_cloned::<ae_plugin_api::LineRenderer>(entity) {
        if let Some(tex) = line.texture {
            on_handle(EntityAssetSlot::Texture, tex);
        }
        if let Some(uv1_tex) = line.uv1.texture {
            on_handle(EntityAssetSlot::Texture, uv1_tex);
        }
        if let Some(shader) = line.custom_shader {
            on_handle(EntityAssetSlot::Shader, shader);
        }
    }
    if let Ok(mat) = world.get_cloned::<ae_plugin_api::PbrMaterial>(entity) {
        for slot in mat.texture_slots().into_iter().flatten() {
            on_handle(EntityAssetSlot::Texture, slot);
        }
    }
}

/// Releases all GPU asset reference counts (`ModelId`, `SpriteId`, and `LineRenderer` texture,
/// `uv1.texture`, and `custom_shader` slots) held by `entity` before despawn.
pub fn release_entity_assets(world: &World, asset_manager: &mut AssetManager, entity: Entity) {
    visit_entity_asset_handles(world, entity, |slot, h| {
        let _ = match slot {
            EntityAssetSlot::Model => asset_manager.release_model(h),
            EntityAssetSlot::Texture => asset_manager.release_texture(h),
            EntityAssetSlot::Shader => asset_manager.release_shader(h),
        };
    });
}

/// Retains every live GPU asset handle referenced by entities in `world` (`+1` refcount per
/// component reference), mirroring [`release_entity_assets`] via [`visit_entity_asset_handles`].
///
/// Called immediately after `EditorState::restore_scene` re-spawns Edit-mode snapshots (which
/// deserialize raw `AssetHandle`s without retaining) and BEFORE `StagingAssetPins::release_all`
/// so returning from Play mode never drops Edit-scene refcounts to `0`.
pub fn retain_world_entities(world: &World, asset_manager: &mut AssetManager) {
    for ent_ref in world.iter() {
        visit_entity_asset_handles(world, ent_ref.entity(), |slot, h| match slot {
            EntityAssetSlot::Model => asset_manager.retain_model(h),
            EntityAssetSlot::Texture => asset_manager.retain_texture(h),
            EntityAssetSlot::Shader => asset_manager.retain_shader(h),
        });
    }
}

fn collect_effective_cell_records(
    base_entities: Vec<EntityRecord>,
    cell_delta: Option<&CellDelta>,
) -> Vec<EntityRecord> {
    let Some(delta) = cell_delta else {
        return base_entities;
    };
    let destroyed: HashSet<EntityGuid> = delta.destroyed_entities.iter().copied().collect();
    let modified_map: HashMap<EntityGuid, &EntityRecord> = delta
        .modified_entities
        .iter()
        .map(|rec| (rec.guid, rec))
        .collect();

    let mut effective = Vec::with_capacity(base_entities.len() + delta.spawned_entities.len());
    for rec in base_entities {
        if destroyed.contains(&rec.guid) {
            continue;
        }
        if let Some(&override_rec) = modified_map.get(&rec.guid) {
            effective.push(override_rec.clone());
        } else {
            effective.push(rec);
        }
    }
    for spawned in &delta.spawned_entities {
        effective.push(spawned.clone());
    }
    effective
}

/// Walks `root` and all descendants (cycle-safe, max depth `64`) and binds every attached
/// [`SceneAssetBinding`] via [`bind_entity_assets_from_binding`].
pub fn bind_subtree_assets(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    vfs: Option<&dyn VfsProvider>,
    root: Entity,
) {
    let mut visited = std::collections::HashSet::new();
    let mut stack = vec![(root, 0usize)];
    while let Some((entity, depth)) = stack.pop() {
        if depth > crate::MAX_SCENE_HIERARCHY_DEPTH
            || !world.contains(entity)
            || !visited.insert(entity)
        {
            continue;
        }
        if let Ok(binding) = world.get_cloned::<SceneAssetBinding>(entity) {
            bind_entity_assets_from_binding(
                world,
                render_state,
                asset_manager,
                vfs,
                entity,
                &binding,
            );
        }
        let _ = world.inspect::<ae_plugin_api::Children, _>(entity, |children| {
            for &child in &children.0 {
                stack.push((child, depth + 1));
            }
        });
    }
}

/// Applies `SceneAssetBinding` onto a newly spawned or streamed entity, resolving handles
/// via canonical cache or `VfsProvider` and incrementing asset reference counts.
pub fn bind_entity_assets_from_binding(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    vfs: Option<&dyn VfsProvider>,
    entity: Entity,
    binding: &SceneAssetBinding,
) {
    let resolve_model = |am: &mut AssetManager, p: &str| {
        if let Some(&mid) = am.model_path_map.get(std::path::Path::new(p))
            && am.models.get(mid).is_some()
        {
            return Some(mid);
        }
        if let Ok(canon) = std::fs::canonicalize(p)
            && let Some(&mid) = am.model_path_map.get(&canon)
            && am.models.get(mid).is_some()
        {
            return Some(mid);
        }
        if let Some(provider) = vfs {
            let (mid, _, _) = render_state.load_model_from_vfs(am, provider, p);
            if am.models.get(mid).is_some() {
                return Some(mid);
            }
        }
        if std::path::Path::new(p).is_file() {
            let (mid, _, _) = render_state.load_model(am, p);
            if am.models.get(mid).is_some() {
                return Some(mid);
            }
        }
        None
    };

    if let Some(ref lg) = binding.lod_group {
        let l0_h = resolve_model(asset_manager, &lg.lod_0_path);
        let l1_h = lg
            .lod_1_path
            .as_ref()
            .and_then(|p| resolve_model(asset_manager, p));
        let l2_h = lg
            .lod_2_path
            .as_ref()
            .and_then(|p| resolve_model(asset_manager, p));

        if let Some(lod_0) = l0_h {
            asset_manager.retain_model(lod_0);
            if let Some(h1) = l1_h {
                asset_manager.retain_model(h1);
            }
            if let Some(h2) = l2_h {
                asset_manager.retain_model(h2);
            }
            let _ = world.insert_one(
                entity,
                LodGroup {
                    lod_0,
                    lod_1: l1_h,
                    lod_2: l2_h,
                    threshold_1: lg.threshold_1,
                    threshold_2: lg.threshold_2,
                },
            );
        }
    }

    if let Some(ref mp) = binding.model_path
        && let Some(mid) = resolve_model(asset_manager, mp)
    {
        asset_manager.retain_model(mid);
        let _ = world.insert_one(entity, ModelId(mid));
        if let Some(m) = asset_manager.models.get(mid) {
            if !world.has::<BoundingRadius>(entity) {
                let max_dim = (m.max[0] - m.min[0])
                    .max(m.max[1] - m.min[1])
                    .max(m.max[2] - m.min[2]);
                let _ = world.insert_one(entity, BoundingRadius(max_dim * 0.5));
            }
            if let Some(ref skel) = m.skeleton
                && !world.has::<ae_animation::Skeleton>(entity)
            {
                let _ = world.insert_one(entity, skel.clone());
            }
            if !m.animations.is_empty() && !world.has::<ae_animation::AnimationPlayer>(entity) {
                let mut player = ae_animation::AnimationPlayer::default();
                player.play(m.animations[0].clone());
                let _ = world.insert_one(entity, player);
            }
        }
    }

    let resolve_texture = |am: &mut AssetManager, path: &str| {
        std::fs::canonicalize(path)
            .ok()
            .and_then(|c| am.texture_path_map.get(&c).copied())
            .or_else(|| {
                vfs.map(|provider| render_state.load_texture_from_vfs(am, provider, path))
                    .filter(|&h| am.textures.get(h).is_some())
            })
            .or_else(|| {
                std::path::Path::new(path)
                    .is_file()
                    .then(|| render_state.load_texture(am, path))
                    .filter(|&h| am.textures.get(h).is_some())
            })
    };

    if let Some(ref sp) = binding.sprite_path
        && let Some(tid) = resolve_texture(asset_manager, sp)
    {
        asset_manager.retain_texture(tid);
        let _ = world.insert_one(entity, SpriteId(tid));
        if let Ok(sr) = world.get_mut::<ae_plugin_api::SpriteRenderer>(entity) {
            sr.texture = Some(tid);
        }
        if let Ok(ui_img) = world.get_mut::<ae_plugin_api::UiImage>(entity)
            && ui_img.sprite_id.is_none()
        {
            let norm = sp.replace('\\', "/");
            let guid = vfs
                .and_then(|v| v.entry_guid(&norm))
                .unwrap_or_else(|| ae_world::asset_guid_from_virtual_path(&norm));
            ui_img.sprite_id = Some(guid.as_u128() as u64);
        }
    }

    if let Some(ref ltp) = binding.line_texture_path {
        let resolved_tex = resolve_texture(asset_manager, ltp);
        if let Some(tid) = resolved_tex {
            asset_manager.retain_texture(tid);
        }
        if let Ok(line) = world.get_mut::<ae_plugin_api::LineRenderer>(entity) {
            line.texture = resolved_tex;
        }
    } else if let Ok(line) = world.get_mut::<ae_plugin_api::LineRenderer>(entity) {
        // Clear raw serialized AssetHandle when no binding path exists to avoid aliasing.
        line.texture = None;
    }

    if let Some(ref lutp) = binding.line_uv1_texture_path {
        let resolved_uv1 = resolve_texture(asset_manager, lutp);
        if let Some(tid) = resolved_uv1 {
            asset_manager.retain_texture(tid);
        }
        if let Ok(line) = world.get_mut::<ae_plugin_api::LineRenderer>(entity) {
            line.uv1.texture = resolved_uv1;
        }
    } else if let Ok(line) = world.get_mut::<ae_plugin_api::LineRenderer>(entity) {
        line.uv1.texture = None;
    }

    if let Some(ref lsp) = binding.line_shader_path {
        let sh_opt = std::fs::canonicalize(lsp)
            .ok()
            .and_then(|c| asset_manager.shader_path_map.get(&c).copied())
            .or_else(|| {
                vfs.and_then(|provider| {
                    render_state
                        .load_shader_from_vfs(asset_manager, provider, lsp)
                        .ok()
                })
            })
            .or_else(|| {
                std::path::Path::new(lsp)
                    .is_file()
                    .then(|| render_state.load_shader(asset_manager, lsp).ok())
                    .flatten()
            });
        if let Some(sh) = sh_opt {
            asset_manager.retain_shader(sh);
        }
        if let Ok(line) = world.get_mut::<ae_plugin_api::LineRenderer>(entity) {
            line.custom_shader = sh_opt;
        }
    } else if let Ok(line) = world.get_mut::<ae_plugin_api::LineRenderer>(entity) {
        line.custom_shader = None;
    }
}

#[cfg(test)]
#[path = "streaming_tests.rs"]
mod tests;
