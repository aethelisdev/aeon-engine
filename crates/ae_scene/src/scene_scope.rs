// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scoped multi-scene spawning, singleton `PersistPolicy` deduplication, deterministic GUID
//! remapping, persistent subtree collection, and refcount-safe scene teardown.

pub mod remap;
pub mod spawn;
pub mod teardown;
#[cfg(test)]
mod tests;

pub use remap::{clear_dangling_entity_guids, remap_scene_entity_guids};
pub use spawn::{
    SceneSpawnReport, spawn_scene_records_scoped, spawn_scene_records_scoped_with_binder,
};
pub(crate) use spawn::{decode_and_bind_entity_record, decode_persist_marker_reused};
pub use teardown::{
    MAX_SCENE_HIERARCHY_DEPTH, SceneDespawnTarget, collect_persistent_subtree_entities,
    despawn_scene_entities, move_entity_subtree_to_scene, set_persist_across_scenes_subtree,
};
