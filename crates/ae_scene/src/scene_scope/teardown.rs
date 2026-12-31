// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent subtree collection, refcount-safe selective scene teardown with cross-scene
//! `EntityGuid` / `Joint2D` cleanup, and hierarchy-safe runtime scene transfers.

use super::remap::clear_dangling_entity_guids;
#[cfg(test)]
use crate::streaming::link_parent_child;
use crate::streaming::release_entity_assets;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Children, EntityGuid, Parent, PersistAcrossScenes, PersistPolicy, SceneHandle, SceneMembership,
};
use ae_renderer::asset::AssetManager;
use std::collections::HashSet;

/// Maximum parent-child depth traversed during cycle-safe scene subtree operations.
pub const MAX_SCENE_HIERARCHY_DEPTH: usize = 64;

/// Scope passed to [`despawn_scene_entities`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneDespawnTarget {
    /// Unloads only entities owned by the specified [`SceneHandle`] (skipping persistent subtrees).
    Scene(SceneHandle),
    /// Unloads all non-persistent entities across every loaded scene (used by `Single` transitions).
    AllNonPersistent,
    /// Unloads every entity in the world including [`PersistAcrossScenes`] subtrees (used when
    /// exiting editor Play mode back to the backed-up Edit scene).
    All,
}

fn collect_subtree_into(world: &World, root: Entity, out: &mut HashSet<Entity>) {
    let mut stack: Vec<(Entity, usize)> = vec![(root, 0)];
    while let Some((curr, depth)) = stack.pop() {
        if !world.contains(curr) || !out.insert(curr) {
            continue;
        }
        let mut child_buf = Vec::new();
        let _ = world.inspect::<Children, _>(curr, |children| {
            for &child in &children.0 {
                if world.contains(child) && !out.contains(&child) {
                    child_buf.push(child);
                }
            }
        });
        if child_buf.is_empty() {
            continue;
        }
        if depth >= MAX_SCENE_HIERARCHY_DEPTH {
            log::warn!(
                "Scene hierarchy depth limit ({MAX_SCENE_HIERARCHY_DEPTH}) reached at entity {curr:?}; {} deeper descendant(s) excluded",
                child_buf.len()
            );
            continue;
        }
        for child in child_buf {
            stack.push((child, depth + 1));
        }
    }
}

/// Collects every entity carrying [`PersistAcrossScenes`] together with all of its reachable
/// [`Children`] descendants (cycle-guarded, bounded by [`MAX_SCENE_HIERARCHY_DEPTH`]).
#[must_use]
pub fn collect_persistent_subtree_entities(world: &World) -> HashSet<Entity> {
    let mut persistent = HashSet::new();
    let roots: Vec<Entity> = world
        .query::<(Entity, &PersistAcrossScenes)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for root in roots {
        collect_subtree_into(world, root, &mut persistent);
    }
    persistent
}

fn detach_from_parent(world: &mut World, entity: Entity) {
    let Ok(parent) = world.get_copied::<Parent>(entity) else {
        return;
    };
    let _ = world.remove_one::<Parent>(entity);
    if parent.0 != entity
        && let Ok(children) = world.get_mut::<Children>(parent.0)
    {
        children.0.retain(|&c| c != entity);
    }
}

/// Despawns non-persistent entities matching `target`, releasing their GPU asset refcounts,
/// detaching surviving persistent children from despawned parents, pruning removed children from
/// surviving parents' [`Children`] lists, and clearing dangling cross-scene [`EntityGuid`]
/// references (marking broken [`ae_plugin_api::Joint2D`] links `broken = true`).
///
/// Returns the exact list of entities despawned from `world` so downstream systems (`ScriptManager`,
/// `UiRuntimeState`, `AudioManager`, `PhysicsWorld`, `Physics2DWorld`) can prune incrementally.
pub fn despawn_scene_entities(
    world: &mut World,
    asset_manager: &mut AssetManager,
    target: SceneDespawnTarget,
) -> Vec<Entity> {
    let persistent = if target == SceneDespawnTarget::All {
        HashSet::new()
    } else {
        collect_persistent_subtree_entities(world)
    };
    let candidates: Vec<Entity> = world
        .iter()
        .filter_map(|er| {
            let ent = er.entity();
            if target != SceneDespawnTarget::All && persistent.contains(&ent) {
                return None;
            }
            match target {
                SceneDespawnTarget::All | SceneDespawnTarget::AllNonPersistent => Some(ent),
                SceneDespawnTarget::Scene(handle) => {
                    let owned = er
                        .get_copied::<SceneMembership>()
                        .is_some_and(|m| m.scene == handle);
                    owned.then_some(ent)
                }
            }
        })
        .collect();

    if candidates.is_empty() {
        return Vec::new();
    }

    let despawn_set: HashSet<Entity> = candidates.iter().copied().collect();
    let despawn_guids: HashSet<EntityGuid> = candidates
        .iter()
        .filter_map(|&e| world.get_copied::<EntityGuid>(e).ok())
        .filter(|g| !g.is_nil())
        .collect();

    let survivors: Vec<Entity> = world
        .iter()
        .map(|er| er.entity())
        .filter(|e| !despawn_set.contains(e))
        .collect();
    for &survivor in &survivors {
        if let Ok(parent) = world.get_copied::<Parent>(survivor)
            && despawn_set.contains(&parent.0)
        {
            let _ = world.remove_one::<Parent>(survivor);
        }
        if let Ok(children) = world.get_mut::<Children>(survivor) {
            children.0.retain(|c| !despawn_set.contains(c));
        }
    }
    if !despawn_guids.is_empty() {
        let _ = clear_dangling_entity_guids(world, &survivors, &despawn_guids);
    }

    let mut despawned = Vec::with_capacity(candidates.len());
    for ent in candidates {
        release_entity_assets(world, asset_manager, ent);
        if world.despawn(ent).is_ok() {
            despawned.push(ent);
        }
    }
    despawned
}

/// Moves `entity` and its entire [`Children`] subtree to `target_scene`.
///
/// Detaches `entity`'s [`Parent`] link when the parent belongs to a different scene so zero
/// cross-scene dangling hierarchies remain. Returns the number of updated entities (`0` if
/// `target_scene` is invalid or `entity` no longer exists).
pub fn move_entity_subtree_to_scene(
    world: &mut World,
    entity: Entity,
    target_scene: SceneHandle,
) -> usize {
    if !target_scene.is_valid() || !world.contains(entity) {
        return 0;
    }
    if let Ok(parent) = world.get_copied::<Parent>(entity) {
        let parent_scene = world
            .get_copied::<SceneMembership>(parent.0)
            .ok()
            .map(|m| m.scene);
        if parent_scene != Some(target_scene) {
            detach_from_parent(world, entity);
        }
    }
    let mut subtree = HashSet::new();
    collect_subtree_into(world, entity, &mut subtree);
    for &ent in &subtree {
        let _ = world.insert_one(ent, SceneMembership::new(target_scene));
    }
    subtree.len()
}

/// Attaches or removes [`PersistAcrossScenes`] across `entity`'s subtree and updates
/// [`SceneMembership`] atomically (never partially mutating when `fallback_scene` is invalid).
///
/// When `persist == true`, `source_guid` is auto-populated from `entity`'s own [`EntityGuid`]
/// if unset. When `persist == false`, [`PersistAcrossScenes`] is cleared from every entity in
/// the subtree so nested persistent children never leave inconsistent ownership state.
pub fn set_persist_across_scenes_subtree(
    world: &mut World,
    entity: Entity,
    persist: bool,
    policy: PersistPolicy,
    fallback_scene: SceneHandle,
) -> usize {
    if !world.contains(entity) {
        return 0;
    }
    if persist {
        let entity_guid = world
            .get_copied::<EntityGuid>(entity)
            .unwrap_or(EntityGuid::NIL);
        if let Ok(existing) = world.get_mut::<PersistAcrossScenes>(entity) {
            existing.policy = policy;
            existing.ensure_source_guid(entity_guid);
        } else {
            let mut marker = PersistAcrossScenes::new(policy);
            marker.ensure_source_guid(entity_guid);
            let _ = world.insert_one(entity, marker);
        }
        move_entity_subtree_to_scene(world, entity, SceneHandle::PERSISTENT)
    } else {
        if !fallback_scene.is_valid() {
            return 0;
        }
        let mut subtree = HashSet::new();
        collect_subtree_into(world, entity, &mut subtree);
        for &ent in &subtree {
            let _ = world.remove_one::<PersistAcrossScenes>(ent);
        }
        move_entity_subtree_to_scene(world, entity, fallback_scene)
    }
}

/// Re-exports parent-child attachment helper strictly for internal scene tests.
#[cfg(test)]
pub(super) fn test_link_parent_child(world: &mut World, child: Entity, parent: Entity) {
    link_parent_child(world, child, parent);
}
