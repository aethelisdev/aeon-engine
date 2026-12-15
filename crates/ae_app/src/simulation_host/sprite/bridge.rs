// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stateful `SpriteRenderer` scripting coordinator owned by [`crate::SimulationHost`].
//!
//! Orchestrates pre-tick cache population (`SpriteReadCache`), non-blocking async texture upload
//! pumping, FIFO [`SpriteScriptCommand`] ECS flushing, and frame shadow cleanup.

use super::apply::{apply_sprite_commands, populate_sprite_read_cache};
use super::texture_lookup::{
    CompletedTextureBytesVfs, SpriteTextureLookup, spawn_background_texture_reads,
};
use crate::render_host::RenderHost;
use ae_ecs::World;
use ae_renderer::asset::AssetManager;
use ae_scripting::{
    ExtensionReadRegistry, ScriptManager, SpriteReadCache, SpriteScriptCommand,
    SpriteTextureResolver,
};
use ae_world::VfsProvider;
use std::sync::{Arc, mpsc};

/// Owns the per-tick sprite texture resolver and background fetch channel inside [`crate::SimulationHost`].
pub struct SpriteScriptBridge {
    lookup: Arc<SpriteTextureLookup>,
    completed_tx: mpsc::Sender<(String, Option<Vec<u8>>)>,
    completed_rx: mpsc::Receiver<(String, Option<Vec<u8>>)>,
    pending_scratch: Vec<String>,
}

impl Default for SpriteScriptBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl SpriteScriptBridge {
    /// Creates an initialized sprite scripting bridge.
    #[must_use]
    pub fn new() -> Self {
        let (completed_tx, completed_rx) = mpsc::channel();
        Self {
            lookup: Arc::new(SpriteTextureLookup::new()),
            completed_tx,
            completed_rx,
            pending_scratch: Vec::new(),
        }
    }

    /// Uploads any background-fetched texture byte payloads into `render.asset_manager` before the
    /// next script scope refreshes its read-only index.
    pub fn pump_completed_textures(&mut self, render: &mut RenderHost) {
        while let Ok((path, bytes_opt)) = self.completed_rx.try_recv() {
            let mut missing = true;
            if let Some(bytes) = bytes_opt {
                let single_vfs = CompletedTextureBytesVfs {
                    expected_path: &path,
                    bytes: &bytes,
                };
                let handle = render.render_state.load_texture_from_vfs(
                    &mut render.asset_manager,
                    &single_vfs,
                    &path,
                );
                if ae_scripting::encode_asset_handle_u64(Some(handle)) != 0 {
                    missing = false;
                }
            }
            self.lookup.mark_settled(&path, missing);
        }
    }

    /// Refreshes [`SpriteReadCache`] from ECS and mounts the lock-free [`SpriteTextureLookup`] into
    /// `extensions` prior to script callbacks.
    pub fn begin_script_scope(
        &mut self,
        world: &World,
        asset_manager: &AssetManager,
        extensions: &mut ExtensionReadRegistry,
    ) {
        let cache = extensions.get_or_default_mut::<SpriteReadCache>();
        cache.clear_texture_resolver();
        if let Some(lookup) = Arc::get_mut(&mut self.lookup) {
            lookup.refresh_from_assets(asset_manager);
        }
        populate_sprite_read_cache(world, cache);
        cache.set_texture_resolver(Arc::clone(&self.lookup) as Arc<dyn SpriteTextureResolver>);
    }

    /// Unmounts the texture resolver, drains queued [`SpriteScriptCommand`]s in FIFO order into ECS,
    /// spawns async reads for newly requested missing texture paths, and refreshes caches.
    pub fn end_script_scope(
        &mut self,
        world: &mut World,
        vfs: Option<&Arc<dyn VfsProvider>>,
        script_manager: &mut ScriptManager,
        clear_shadows: bool,
    ) {
        if let Some(cache) = script_manager.extensions_mut().get_mut::<SpriteReadCache>() {
            cache.clear_texture_resolver();
        }

        self.lookup
            .drain_pending_requests(&mut self.pending_scratch);
        if !self.pending_scratch.is_empty() {
            let batch = core::mem::take(&mut self.pending_scratch);
            spawn_background_texture_reads(batch, vfs.cloned(), self.completed_tx.clone());
        }

        let cmds = script_manager.drain_extension_commands::<SpriteScriptCommand>();
        if !cmds.is_empty() {
            apply_sprite_commands(world, &cmds);
            let cache = script_manager
                .extensions_mut()
                .get_or_default_mut::<SpriteReadCache>();
            populate_sprite_read_cache(world, cache);
        }

        if clear_shadows {
            script_manager.clear_frame_shadows();
        }
    }

    /// Clears pending async queues and cached texture handles upon Play/Edit mode transitions.
    pub fn reset(&mut self, extensions: &mut ExtensionReadRegistry) {
        if let Some(cache) = extensions.get_mut::<SpriteReadCache>() {
            cache.clear_texture_resolver();
            cache.clear_sprites();
        }
        while self.completed_rx.try_recv().is_ok() {}
        if let Some(lookup) = Arc::get_mut(&mut self.lookup) {
            lookup.reset_queue();
        }
        self.pending_scratch.clear();
    }
}
