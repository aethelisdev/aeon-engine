// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scoped entity record spawning with `PersistPolicy` duplicate-singleton skipping,
//! deterministic GUID collision remapping, and shared component/asset decoding.

use super::remap::remap_scene_entity_guids;
use crate::streaming::{bind_entity_assets_from_binding, link_parent_child};
use ae_ecs::{ComponentRegistry, Entity, World, component_type_hash};
use ae_plugin_api::{
    EntityGuid, LineRenderer, PersistAcrossScenes, PersistPolicy, SceneHandle, SceneMembership,
    TransformDirty,
};
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_world::{
    EntityRecord, GuidGenerator, SCENE_ASSET_BINDING_TYPE, SceneAssetBinding, VfsProvider,
};
use std::collections::{HashMap, HashSet};

/// Summary returned by [`spawn_scene_records_scoped`] and [`spawn_scene_records_scoped_with_binder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneSpawnReport {
    /// Target scene handle assigned to non-persistent spawned entities.
    pub scene: SceneHandle,
    /// All entities actually spawned into `world` (excluding skipped persistent duplicates).
    pub spawned_entities: Vec<Entity>,
    /// Number of incoming entity records whose `EntityGuid` collided and was remapped.
    pub remapped_guids: usize,
    /// Number of incoming records skipped due to [`PersistPolicy::UniqueBySourceGuid`]
    /// (including descendants of skipped singleton roots).
    pub skipped_persistent_duplicates: usize,
}

impl SceneSpawnReport {
    fn empty(scene: SceneHandle) -> Self {
        Self {
            scene,
            spawned_entities: Vec::new(),
            remapped_guids: 0,
            skipped_persistent_duplicates: 0,
        }
    }
}

/// Decodes a single [`EntityRecord`]'s registered components onto `entity`, applying
/// `SceneAssetBinding` last (order-independent) and clearing raw serialized `LineRenderer`
/// handles when no binding record exists.
///
/// Shared across `loader.rs`, `streaming.rs`, and `scene_scope::spawn` so component decoding
/// never diverges across load paths.
pub(crate) fn decode_and_bind_entity_record<F>(
    registry: &ComponentRegistry,
    binding_hash: u64,
    rec: &EntityRecord,
    world: &mut World,
    asset_manager: &mut AssetManager,
    entity: Entity,
    on_asset_binding: &mut F,
) where
    F: FnMut(&mut World, &mut AssetManager, Entity, &SceneAssetBinding),
{
    let mut has_physics = false;
    let mut deferred_binding: Option<SceneAssetBinding> = None;
    for comp in &rec.components {
        if comp.type_hash == binding_hash {
            if let Ok(binding) = SceneAssetBinding::decode_record(comp) {
                deferred_binding = Some(binding);
            }
            continue;
        }
        if let Some(handler) = registry.get_by_type_hash(comp.type_hash)
            && handler
                .apply_versioned(world, entity, comp.schema_ver, &comp.payload)
                .is_ok()
            && matches!(
                handler.type_name(),
                "RigidBody" | "Collider" | "CharacterController"
            )
        {
            has_physics = true;
        }
    }
    if let Some(binding) = deferred_binding {
        on_asset_binding(world, asset_manager, entity, &binding);
    } else if let Ok(line) = world.get_mut::<LineRenderer>(entity) {
        line.texture = None;
        line.uv1.texture = None;
        line.custom_shader = None;
    }
    if has_physics {
        let _ = world.insert_one(entity, TransformDirty);
    }
}

/// Decodes a [`PersistAcrossScenes`] marker from `rec` using a reusable scratch world/entity.
///
/// Shared by `scene_scope::spawn` and `streaming.rs` so duplicate singleton detection never drifts.
pub(crate) fn decode_persist_marker_reused(
    registry: &ComponentRegistry,
    persist_hash: u64,
    rec: &EntityRecord,
    scratch: &mut World,
    scratch_entity: Entity,
) -> Option<PersistAcrossScenes> {
    let comp = rec
        .components
        .iter()
        .find(|c| c.type_hash == persist_hash)?;
    let handler = registry.get_by_type_hash(persist_hash)?;
    let _ = scratch.remove_one::<PersistAcrossScenes>(scratch_entity);
    handler
        .apply_versioned(scratch, scratch_entity, comp.schema_ver, &comp.payload)
        .ok()?;
    scratch
        .get_copied::<PersistAcrossScenes>(scratch_entity)
        .ok()
}

pub(crate) fn compute_skipped_duplicate_indices(
    records: &[EntityRecord],
    registry: &ComponentRegistry,
    persist_hash: u64,
    existing_persistent_sources: &HashSet<EntityGuid>,
) -> Vec<bool> {
    let mut skipped = vec![false; records.len()];
    let mut skipped_guids: HashSet<EntityGuid> = HashSet::new();
    let mut accepted_unique_sources: HashSet<EntityGuid> = existing_persistent_sources.clone();
    let mut scratch = World::new();
    let scratch_ent = scratch.spawn(());

    for (idx, rec) in records.iter().enumerate() {
        if let Some(marker) =
            decode_persist_marker_reused(registry, persist_hash, rec, &mut scratch, scratch_ent)
            && marker.policy == PersistPolicy::UniqueBySourceGuid
            && !rec.guid.is_nil()
            && !accepted_unique_sources.insert(rec.guid)
        {
            skipped[idx] = true;
            skipped_guids.insert(rec.guid);
        }
    }
    // Propagate skips down parent_guid chains regardless of record order (cycle-safe fixed point).
    loop {
        let mut changed = false;
        for (idx, rec) in records.iter().enumerate() {
            if skipped[idx] {
                continue;
            }
            if let Some(parent_guid) = rec.parent_guid
                && skipped_guids.contains(&parent_guid)
            {
                skipped[idx] = true;
                if !rec.guid.is_nil() {
                    skipped_guids.insert(rec.guid);
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    skipped
}

/// Computes `(skipped_by_unique_policy, inherits_persistent)` per record for chunk streaming.
///
/// Reuses [`compute_skipped_duplicate_indices`] so `UniqueBySourceGuid` subtree skipping shares a
/// single source of truth across scoped spawns and partitioned chunk streaming.
pub(crate) fn compute_streaming_persistent_plan(
    records: &[EntityRecord],
    registry: &ComponentRegistry,
    persist_hash: u64,
    existing_persistent_sources: &HashSet<EntityGuid>,
    existing_persistent_guids: &HashSet<EntityGuid>,
) -> (Vec<bool>, Vec<bool>) {
    let skipped = compute_skipped_duplicate_indices(
        records,
        registry,
        persist_hash,
        existing_persistent_sources,
    );
    let mut persistent_guids = existing_persistent_guids.clone();
    let mut inherits_persistent = vec![false; records.len()];
    let mut scratch = World::new();
    let scratch_ent = scratch.spawn(());
    for (idx, rec) in records.iter().enumerate() {
        if skipped[idx] {
            continue;
        }
        if decode_persist_marker_reused(registry, persist_hash, rec, &mut scratch, scratch_ent)
            .is_some()
        {
            inherits_persistent[idx] = true;
            if !rec.guid.is_nil() {
                persistent_guids.insert(rec.guid);
            }
        }
    }
    loop {
        let mut changed = false;
        for (idx, rec) in records.iter().enumerate() {
            if skipped[idx] || inherits_persistent[idx] {
                continue;
            }
            if let Some(pg) = rec.parent_guid
                && persistent_guids.contains(&pg)
            {
                inherits_persistent[idx] = true;
                if !rec.guid.is_nil() {
                    persistent_guids.insert(rec.guid);
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (skipped, inherits_persistent)
}

fn allocate_unique_guid(
    guid_gen: &mut GuidGenerator,
    occupied: &mut HashSet<EntityGuid>,
) -> EntityGuid {
    loop {
        let candidate = guid_gen.next_entity_guid();
        if !candidate.is_nil() && occupied.insert(candidate) {
            return candidate;
        }
    }
}

/// Spawns `records` into `world` scoped to `scene` using an injectable asset-binding callback
/// (enabling headless deterministic testing without a GPU device).
///
/// 1. Rejects invalid `scene` handles ([`SceneHandle::INVALID`]) safely with an empty report.
/// 2. [`PersistPolicy::UniqueBySourceGuid`] skips duplicate singleton roots (both cross-world and
///    intra-batch) and their descendant subtrees.
/// 3. Colliding records against pre-existing world entities receive fresh deterministic
///    [`EntityGuid`]s recorded in `remap`; intra-batch duplicate GUIDs receive isolated fresh
///    GUIDs without hijacking the first record's children or internal references.
/// 4. Non-persistent parent -> persistent child edges are NOT linked so persistent roots remain
///    independent of unloadable scene parents.
/// 5. Internal GUID references are rewritten via [`remap_scene_entity_guids`].
pub fn spawn_scene_records_scoped_with_binder<F>(
    scene: SceneHandle,
    records: Vec<EntityRecord>,
    asset_manager: &mut AssetManager,
    world: &mut World,
    mut on_asset_binding: F,
) -> SceneSpawnReport
where
    F: FnMut(&mut World, &mut AssetManager, Entity, &SceneAssetBinding),
{
    if !scene.is_valid() || records.is_empty() {
        return SceneSpawnReport::empty(scene);
    }
    let registry = crate::scene_component_registry();
    let binding_hash = component_type_hash(SCENE_ASSET_BINDING_TYPE);
    let persist_hash = component_type_hash("PersistAcrossScenes");

    let mut preexisting_guids: HashSet<EntityGuid> = HashSet::new();
    let mut existing_persistent_sources: HashSet<EntityGuid> = HashSet::new();
    for er in world.iter() {
        if let Some(guid) = er.get_copied::<EntityGuid>()
            && !guid.is_nil()
        {
            preexisting_guids.insert(guid);
            if let Some(marker) = er.get_copied::<PersistAcrossScenes>() {
                existing_persistent_sources.insert(marker.effective_source_guid(guid));
            }
        }
    }

    let skipped = compute_skipped_duplicate_indices(
        &records,
        registry,
        persist_hash,
        &existing_persistent_sources,
    );

    let mut occupied_guids = preexisting_guids.clone();
    let mut intra_batch_seen: HashSet<EntityGuid> = HashSet::with_capacity(records.len());
    let mut guid_gen = GuidGenerator::from_seed(0xAE05_5C4E_0000_0001 ^ scene.0);
    let mut remap: HashMap<EntityGuid, EntityGuid> = HashMap::new();
    let mut guid_to_entity: HashMap<EntityGuid, Entity> = HashMap::with_capacity(records.len());
    let mut pending_parents: Vec<(Entity, EntityGuid)> = Vec::new();
    let mut spawned_entities: Vec<Entity> = Vec::with_capacity(records.len());
    let mut remapped_guids = 0usize;
    let mut skipped_persistent_duplicates = 0usize;
    let mut spawned_persistent_roots: HashSet<Entity> = HashSet::new();

    for (idx, rec) in records.iter().enumerate() {
        if skipped[idx] {
            skipped_persistent_duplicates += 1;
            continue;
        }
        let ent = world.spawn(());
        let final_guid = if rec.guid.is_nil() {
            allocate_unique_guid(&mut guid_gen, &mut occupied_guids)
        } else if !intra_batch_seen.insert(rec.guid) {
            // Intra-batch duplicate: isolate with a fresh GUID without poisoning `remap`.
            remapped_guids += 1;
            allocate_unique_guid(&mut guid_gen, &mut occupied_guids)
        } else if preexisting_guids.contains(&rec.guid) {
            let fresh = allocate_unique_guid(&mut guid_gen, &mut occupied_guids);
            remap.insert(rec.guid, fresh);
            remapped_guids += 1;
            fresh
        } else {
            occupied_guids.insert(rec.guid);
            rec.guid
        };
        let _ = world.insert_one(ent, final_guid);
        guid_to_entity.insert(final_guid, ent);

        decode_and_bind_entity_record(
            registry,
            binding_hash,
            rec,
            world,
            asset_manager,
            ent,
            &mut on_asset_binding,
        );

        let effective_membership = if let Ok(marker) = world.get_mut::<PersistAcrossScenes>(ent) {
            let origin = if rec.guid.is_nil() {
                final_guid
            } else {
                rec.guid
            };
            marker.source_guid = Some(origin);
            spawned_persistent_roots.insert(ent);
            SceneHandle::PERSISTENT
        } else {
            scene
        };
        let _ = world.insert_one(ent, SceneMembership::new(effective_membership));

        if let Some(parent_guid) = rec.parent_guid {
            pending_parents.push((ent, parent_guid));
        }
        spawned_entities.push(ent);
    }

    // Rebuild Parent/Children links while avoiding non-persistent parent -> persistent child links.
    for (child, raw_parent_guid) in pending_parents {
        let resolved_parent_guid = remap
            .get(&raw_parent_guid)
            .copied()
            .unwrap_or(raw_parent_guid);
        if let Some(&parent) = guid_to_entity.get(&resolved_parent_guid) {
            let child_is_persistent = spawned_persistent_roots.contains(&child);
            let parent_is_persistent = spawned_persistent_roots.contains(&parent);
            if child_is_persistent && !parent_is_persistent {
                continue;
            }
            link_parent_child(world, child, parent);
        }
    }

    if !spawned_persistent_roots.is_empty() {
        let persistent_tree = super::teardown::collect_persistent_subtree_entities(world);
        for &ent in &spawned_entities {
            if persistent_tree.contains(&ent) {
                let _ = world.insert_one(ent, SceneMembership::new(SceneHandle::PERSISTENT));
            }
        }
    }

    if !remap.is_empty() {
        let _ = remap_scene_entity_guids(world, &spawned_entities, &remap);
    }

    SceneSpawnReport {
        scene,
        spawned_entities,
        remapped_guids,
        skipped_persistent_duplicates,
    }
}

/// Spawns `records` into `world` scoped to `scene` using [`bind_entity_assets_from_binding`]
/// against `render_state` and optional `vfs`.
pub fn spawn_scene_records_scoped(
    scene: SceneHandle,
    records: Vec<EntityRecord>,
    vfs: Option<&dyn VfsProvider>,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    world: &mut World,
) -> SceneSpawnReport {
    spawn_scene_records_scoped_with_binder(
        scene,
        records,
        asset_manager,
        world,
        |w, am, ent, binding| {
            bind_entity_assets_from_binding(w, render_state, am, vfs, ent, binding);
        },
    )
}
