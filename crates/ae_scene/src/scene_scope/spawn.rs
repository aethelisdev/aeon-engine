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

/// Summary returned by [`spawn_scene_records_scoped`].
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

fn decode_persist_marker(
    registry: &ComponentRegistry,
    persist_hash: u64,
    rec: &EntityRecord,
) -> Option<PersistAcrossScenes> {
    let comp = rec
        .components
        .iter()
        .find(|c| c.type_hash == persist_hash)?;
    let handler = registry.get_by_type_hash(persist_hash)?;
    let mut scratch = World::new();
    let temp = scratch.spawn(());
    handler
        .apply_versioned(&mut scratch, temp, comp.schema_ver, &comp.payload)
        .ok()?;
    scratch.get_copied::<PersistAcrossScenes>(temp).ok()
}

fn compute_skipped_duplicate_indices(
    records: &[EntityRecord],
    registry: &ComponentRegistry,
    persist_hash: u64,
    existing_persistent_sources: &HashSet<EntityGuid>,
) -> Vec<bool> {
    let mut skipped = vec![false; records.len()];
    let mut skipped_guids: HashSet<EntityGuid> = HashSet::new();
    for (idx, rec) in records.iter().enumerate() {
        if let Some(marker) = decode_persist_marker(registry, persist_hash, rec)
            && marker.policy == PersistPolicy::UniqueBySourceGuid
            && !rec.guid.is_nil()
            && existing_persistent_sources.contains(&rec.guid)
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
/// 1. [`PersistPolicy::UniqueBySourceGuid`] skips duplicate singleton roots and their subtrees.
/// 2. Colliding records (including [`PersistPolicy::AllowDuplicateRemap`]) receive fresh
///    deterministic [`EntityGuid`]s.
/// 3. Internal GUID references are rewritten via [`remap_scene_entity_guids`].
/// 4. Every spawned entity receives runtime [`SceneMembership`] (`SceneHandle::PERSISTENT` for
///    persistent roots and their descendants).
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
    let registry = crate::scene_component_registry();
    let binding_hash = component_type_hash(SCENE_ASSET_BINDING_TYPE);
    let persist_hash = component_type_hash("PersistAcrossScenes");

    let mut occupied_guids: HashSet<EntityGuid> = HashSet::new();
    let mut existing_persistent_sources: HashSet<EntityGuid> = HashSet::new();
    for er in world.iter() {
        if let Some(guid) = er.get_copied::<EntityGuid>()
            && !guid.is_nil()
        {
            occupied_guids.insert(guid);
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

    let mut guid_gen = GuidGenerator::from_seed(0xAE05_5C4E_0000_0001 ^ scene.0);
    let mut remap: HashMap<EntityGuid, EntityGuid> = HashMap::new();
    let mut guid_to_entity: HashMap<EntityGuid, Entity> = HashMap::with_capacity(records.len());
    let mut pending_parents: Vec<(Entity, EntityGuid)> = Vec::new();
    let mut spawned_entities: Vec<Entity> = Vec::with_capacity(records.len());
    let mut remapped_guids = 0usize;
    let mut skipped_persistent_duplicates = 0usize;

    // First pass: spawn entities, resolve GUID collisions, decode components, and tag ownership.
    let mut spawned_persistent_roots: HashSet<Entity> = HashSet::new();
    for (idx, rec) in records.iter().enumerate() {
        if skipped[idx] {
            skipped_persistent_duplicates += 1;
            continue;
        }
        let ent = world.spawn(());
        let final_guid = if rec.guid.is_nil() {
            allocate_unique_guid(&mut guid_gen, &mut occupied_guids)
        } else if occupied_guids.insert(rec.guid) {
            rec.guid
        } else {
            let fresh = allocate_unique_guid(&mut guid_gen, &mut occupied_guids);
            remap.insert(rec.guid, fresh);
            remapped_guids += 1;
            fresh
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
            // Preserve the original authoring GUID for future UniqueBySourceGuid checks.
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

    // Second pass: rebuild Parent/Children links using remapped GUIDs where applicable.
    for (child, raw_parent_guid) in pending_parents {
        let resolved_parent_guid = remap
            .get(&raw_parent_guid)
            .copied()
            .unwrap_or(raw_parent_guid);
        if let Some(&parent) = guid_to_entity.get(&resolved_parent_guid) {
            link_parent_child(world, child, parent);
        }
    }

    // Promote descendants of persistent roots to SceneHandle::PERSISTENT membership.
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
