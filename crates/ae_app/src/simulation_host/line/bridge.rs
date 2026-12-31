// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stateful `LineRenderer` scripting coordinator owned by [`crate::SimulationHost`].

use super::apply::{
    PendingLineBake, apply_line_commands, flush_pending_line_model_bakes, populate_line_read_cache,
};
use ae_ecs::World;
use ae_renderer::asset::AssetManager;
use ae_renderer::render::RenderState;
use ae_scripting::{ExtensionReadRegistry, LineReadCache, LineScriptCommand, ScriptManager};

/// Coordinates `LineReadCache` population, FIFO [`LineScriptCommand`] ECS flushing, and
/// deferred GPU model bake execution inside [`crate::SimulationHost`].
#[derive(Debug, Default)]
pub struct LineScriptBridge {
    pending_model_bakes: Vec<PendingLineBake>,
}

impl LineScriptBridge {
    /// Creates an empty line scripting bridge.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending_model_bakes: Vec::new(),
        }
    }

    /// Refreshes [`LineReadCache`] prior to script callbacks.
    pub fn begin_script_scope(&mut self, world: &World, extensions: &mut ExtensionReadRegistry) {
        let cache = extensions.get_or_default_mut::<LineReadCache>();
        populate_line_read_cache(world, cache);
    }

    /// Drains queued [`LineScriptCommand`]s in FIFO order onto ECS, executes `BakeToCollider2D`,
    /// queues `BakeToModel` jobs for GPU flush, and refreshes [`LineReadCache`].
    pub fn end_script_scope(&mut self, world: &mut World, script_manager: &mut ScriptManager) {
        let cmds = script_manager.drain_extension_commands::<LineScriptCommand>();
        if !cmds.is_empty() {
            apply_line_commands(
                world,
                cmds,
                &mut self.pending_model_bakes,
                script_manager.extension_commands_mut(),
            );
            let cache = script_manager
                .extensions_mut()
                .get_or_default_mut::<LineReadCache>();
            populate_line_read_cache(world, cache);
        }
    }

    /// Uploads any pending `BakeToModel` jobs into `asset_manager.models` and assigns `ModelId`.
    pub fn flush_model_bakes(
        &mut self,
        world: &mut World,
        render_state: &RenderState,
        asset_manager: &mut AssetManager,
        camera: &ae_camera::Camera,
    ) -> usize {
        let vp_h = render_state
            .viewport_texture
            .as_ref()
            .map_or(render_state.config.height, |vt| vt.height)
            .max(1);
        flush_pending_line_model_bakes(
            world,
            render_state,
            asset_manager,
            camera,
            vp_h,
            &mut self.pending_model_bakes,
        )
    }

    /// Returns how many `BakeToModel` jobs are currently queued for GPU upload.
    #[inline]
    #[must_use]
    pub fn pending_model_bake_count(&self) -> usize {
        self.pending_model_bakes.len()
    }

    /// Removes pending `BakeToModel` jobs whose source or target entity is no longer alive.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        let before = self.pending_model_bakes.len();
        self.pending_model_bakes
            .retain(|job| world.contains(job.source_entity) && world.contains(job.target_entity));
        before - self.pending_model_bakes.len()
    }

    /// Clears pending bakes and cached snapshots upon Edit ↔ Play mode transitions.
    pub fn reset(&mut self, extensions: &mut ExtensionReadRegistry) {
        self.pending_model_bakes.clear();
        if let Some(cache) = extensions.get_mut::<LineReadCache>() {
            cache.clear_lines();
        }
    }
}
