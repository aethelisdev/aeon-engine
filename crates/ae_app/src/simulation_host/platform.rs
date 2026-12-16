// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Platform script executor callbacks (prefabs, one-shot audio, cursor lock) and world transform
//! synchronization helpers for [`super::SimulationHost`].

use ae_audio::AudioManager;
use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::Position;
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_scene::{Prefab, bind_entity_assets_from_binding};
use ae_scripting::ScriptPlatformExecutor;
use ae_transform::{SpatialGrid, clear_transform_dirty, update_hierarchy_transforms};
use ae_world::VfsProvider;

pub(super) struct AppScriptPlatformExecutor<'a> {
    pub(super) audio_manager: &'a mut AudioManager,
    pub(super) vfs: Option<&'a dyn VfsProvider>,
    pub(super) asset_manager: &'a mut AssetManager,
    pub(super) render_state: &'a RenderState,
    pub(super) cursor_lock_out: &'a mut Option<bool>,
}

impl ScriptPlatformExecutor for AppScriptPlatformExecutor<'_> {
    fn spawn_prefab(
        &mut self,
        world: &mut World,
        reserved_root: Entity,
        path: &str,
        position: [f32; 3],
    ) -> Result<(), String> {
        let bytes = self
            .vfs
            .and_then(|v| v.read_bytes(path).ok())
            .or_else(|| std::fs::read(path).ok())
            .ok_or_else(|| format!("Failed to read prefab '{path}'"))?;
        let prefab = Prefab::from_bytes(&bytes)?;
        let root_ent = prefab.instantiate_with_root(
            world,
            Some(Position::new(position[0], position[1], position[2])),
            Some(reserved_root),
        );
        let binding = world
            .get_cloned::<ae_world::SceneAssetBinding>(root_ent)
            .ok();
        if let Some(ref b) = binding {
            bind_entity_assets_from_binding(
                world,
                self.render_state,
                self.asset_manager,
                self.vfs,
                root_ent,
                b,
            );
        }
        update_hierarchy_transforms(world);
        Ok(())
    }

    fn play_audio(&mut self, clip_path: &str, volume: f32, pitch: f32) {
        let _ = self.audio_manager.play_one_shot(clip_path, volume, pitch);
    }

    fn set_cursor_locked(&mut self, locked: bool) {
        *self.cursor_lock_out = Some(locked);
    }
}

/// Synchronizes hierarchy transforms, 3D spatial partitioning, and Rapier physics poses for
/// all entities in `world`, then clears consumed `TransformDirty` markers across all entities.
///
/// Enforces exact dependency ordering: `update_hierarchy_transforms` produces fresh
/// `GlobalTransform` matrices -> `SpatialGrid::sync` updates spatial cells using current world
/// bounds and dirty/parent flags -> `PhysicsWorld::sync_ecs_to_physics` updates rigid bodies
/// and colliders -> `clear_transform_dirty` removes consumed dirty markers from both physics
/// and non-physics entities alike.
pub fn sync_world_transforms_and_physics(
    world: &mut World,
    spatial_grid: Option<&mut SpatialGrid>,
    asset_manager: &AssetManager,
    is_2d: bool,
    physics_world: Option<&mut PhysicsWorld>,
) {
    update_hierarchy_transforms(world);
    if !is_2d {
        if let Some(grid) = spatial_grid {
            grid.sync(world);
        }
        if let Some(pw) = physics_world {
            pw.sync_ecs_to_physics(world, |handle| {
                asset_manager
                    .get_physics_mesh_data(handle)
                    .map(|(v, i)| (v.as_slice(), i.as_slice()))
            });
        }
    }
    clear_transform_dirty(world);
}
