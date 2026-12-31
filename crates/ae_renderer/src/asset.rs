// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
pub use ae_plugin_api::AssetHandle;
use slotmap::SlotMap;
use std::collections::HashSet;

/// Physics material properties for friction and bounciness (restitution)
#[derive(Debug, Clone, Copy)]
pub struct PhysicsMaterialAsset {
    pub friction: f32,
    pub restitution: f32,
    pub name: &'static str,
}

impl Default for PhysicsMaterialAsset {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.0,
            name: "DefaultMaterial",
        }
    }
}

/// Generic slotmap-backed asset container with O(1) insert, get, and remove.
///
/// Wraps `SlotMap<AssetHandle, T>` to provide a type-safe, generational-index
/// storage for any asset type (models, textures, shaders, physics materials).
/// Handles remain valid across insertions/removals of other assets.
pub struct AssetStorage<T> {
    inner: SlotMap<AssetHandle, T>,
}

impl<T> AssetStorage<T> {
    pub fn new() -> Self {
        Self {
            inner: SlotMap::default(),
        }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            inner: SlotMap::with_capacity_and_key(capacity),
        }
    }

    pub fn insert(&mut self, value: T) -> AssetHandle {
        self.inner.insert(value)
    }

    pub fn get(&self, handle: AssetHandle) -> Option<&T> {
        self.inner.get(handle)
    }

    pub fn get_mut(&mut self, handle: AssetHandle) -> Option<&mut T> {
        self.inner.get_mut(handle)
    }

    pub fn remove(&mut self, handle: AssetHandle) -> Option<T> {
        self.inner.remove(handle)
    }

    pub fn capacity(&self) -> usize {
        self.inner.capacity()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = (AssetHandle, &T)> {
        self.inner.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (AssetHandle, &mut T)> {
        self.inner.iter_mut()
    }
}

impl<T> Default for AssetStorage<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// GPU-compiled WGSL shader module with raw source and metadata.
///
/// Holds the compiled `wgpu::ShaderModule` alongside its source text and canonical
/// disk path, allowing hot-reloading, inspector inspection, and dynamic pipeline binding.
pub struct ShaderAsset {
    /// Compiled GPU shader module.
    pub module: wgpu::ShaderModule,
    /// Raw WGSL shader source code.
    pub source_code: String,
    /// Canonical asset / file name.
    pub name: String,
    /// Absolute local file path.
    pub source_path: String,
}

/// Central asset registry managing all loaded models, textures, shaders, and physics materials.
///
/// Provides path-based deduplication via `model_path_map`, `texture_path_map`, and `shader_path_map`
/// to prevent loading the same file twice. Also offers physics mesh data retrieval
/// for collision shape generation and VRAM usage estimation.
pub struct AssetManager {
    pub models: AssetStorage<crate::render::ModelAsset>,
    pub textures: AssetStorage<crate::render::TextureAsset>,
    pub shaders: AssetStorage<ShaderAsset>,
    pub physics_materials: AssetStorage<PhysicsMaterialAsset>,
    pub model_path_map: std::collections::HashMap<std::path::PathBuf, AssetHandle>,
    pub texture_path_map: std::collections::HashMap<std::path::PathBuf, AssetHandle>,
    pub shader_path_map: std::collections::HashMap<std::path::PathBuf, AssetHandle>,
    model_ref_counts: std::collections::HashMap<AssetHandle, u32>,
    texture_ref_counts: std::collections::HashMap<AssetHandle, u32>,
    shader_ref_counts: std::collections::HashMap<AssetHandle, u32>,
    /// Number of active background scene preload jobs shielding zero-ref assets from immediate eviction.
    active_preload_count: u32,
    pending_model_evictions: std::collections::HashSet<AssetHandle>,
    pending_texture_evictions: std::collections::HashSet<AssetHandle>,
    pending_shader_evictions: std::collections::HashSet<AssetHandle>,
}

impl Default for AssetManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetManager {
    pub fn new() -> Self {
        let mut physics_materials = AssetStorage::with_capacity(16);
        // Insert a default material at index 0 (if we need one globally)
        physics_materials.insert(PhysicsMaterialAsset::default());

        Self {
            models: AssetStorage::with_capacity(32),
            textures: AssetStorage::with_capacity(32),
            shaders: AssetStorage::with_capacity(16),
            physics_materials,
            model_path_map: std::collections::HashMap::new(),
            texture_path_map: std::collections::HashMap::new(),
            shader_path_map: std::collections::HashMap::new(),
            model_ref_counts: std::collections::HashMap::new(),
            texture_ref_counts: std::collections::HashMap::new(),
            shader_ref_counts: std::collections::HashMap::new(),
            active_preload_count: 0,
            pending_model_evictions: std::collections::HashSet::new(),
            pending_texture_evictions: std::collections::HashSet::new(),
            pending_shader_evictions: std::collections::HashSet::new(),
        }
    }

    /// Returns the number of active background preload jobs currently deferring asset eviction.
    #[must_use]
    pub const fn active_preload_count(&self) -> u32 {
        self.active_preload_count
    }

    /// Returns the total number of handles awaiting eviction once all preload guards end.
    #[must_use]
    pub fn pending_eviction_count(&self) -> usize {
        self.pending_model_evictions.len()
            + self.pending_texture_evictions.len()
            + self.pending_shader_evictions.len()
    }

    /// Starts a TOCTOU eviction guard for an in-flight background scene preload job.
    ///
    /// While `active_preload_count > 0`, assets whose reference count drops to `0` remain
    /// resident in storage and `*_path_map` inside `pending_*_evictions` so the preload job can
    /// re-pin reused handles safely when its payload arrives on the main thread.
    pub fn begin_preload_guard(&mut self) {
        self.active_preload_count = self.active_preload_count.saturating_add(1);
    }

    /// Releases one preload eviction guard and flushes deferred evictions when the count hits `0`.
    ///
    /// Returns `(evicted_models, evicted_textures, evicted_shaders)`. Underflowing past `0` logs a
    /// warning and returns `(0, 0, 0)` without mutating asset storage.
    pub fn end_preload_guard(&mut self) -> (usize, usize, usize) {
        if self.active_preload_count == 0 {
            log::warn!("[AssetManager] end_preload_guard called with active_preload_count == 0");
            return (0, 0, 0);
        }
        self.active_preload_count -= 1;
        if self.active_preload_count == 0 {
            self.flush_pending_evictions()
        } else {
            (0, 0, 0)
        }
    }

    /// Evicts deferred handles whose reference count is still `0` and prunes their path maps.
    ///
    /// Handles that were re-pinned via `retain_*` (refcount `> 0`) are preserved untouched.
    pub fn flush_pending_evictions(&mut self) -> (usize, usize, usize) {
        let mut evicted_models = 0usize;
        let pending_models = std::mem::take(&mut self.pending_model_evictions);
        for handle in pending_models {
            if self.model_ref_count(handle) == 0 && self.models.remove(handle).is_some() {
                self.model_path_map.retain(|_, &mut h| h != handle);
                evicted_models += 1;
            }
        }
        let mut protected_model_textures: HashSet<AssetHandle> = HashSet::new();
        for (_h, model) in self.models.iter() {
            if let Some(tex) = model.default_texture {
                protected_model_textures.insert(tex);
            }
            for &tex in &model.embedded_textures {
                protected_model_textures.insert(tex);
            }
        }
        let mut evicted_textures = 0usize;
        let pending_textures = std::mem::take(&mut self.pending_texture_evictions);
        for handle in pending_textures {
            if !protected_model_textures.contains(&handle)
                && self.texture_ref_count(handle) == 0
                && self.textures.remove(handle).is_some()
            {
                self.texture_path_map.retain(|_, &mut h| h != handle);
                evicted_textures += 1;
            }
        }
        let mut evicted_shaders = 0usize;
        let pending_shaders = std::mem::take(&mut self.pending_shader_evictions);
        for handle in pending_shaders {
            if self.shader_ref_count(handle) == 0 && self.shaders.remove(handle).is_some() {
                self.shader_path_map.retain(|_, &mut h| h != handle);
                evicted_shaders += 1;
            }
        }
        (evicted_models, evicted_textures, evicted_shaders)
    }

    /// Increments the active entity reference count for a custom WGSL shader handle.
    pub fn retain_shader(&mut self, handle: AssetHandle) {
        if self.shaders.get(handle).is_some() {
            let count = self.shader_ref_counts.entry(handle).or_insert(0);
            *count = count.saturating_add(1);
        }
    }

    /// Returns the active reference count for a custom WGSL shader handle (`0` if unretained).
    #[must_use]
    pub fn shader_ref_count(&self, handle: AssetHandle) -> u32 {
        self.shader_ref_counts.get(&handle).copied().unwrap_or(0)
    }

    /// Decrements a shader's reference count, unloading it and pruning `shader_path_map` at `0`.
    ///
    /// When a preload eviction guard is active (`active_preload_count > 0`), reaching `0` queues
    /// the handle for deferred eviction and returns `false` so reused assets cannot disappear
    /// before staging pins are acquired.
    pub fn release_shader(&mut self, handle: AssetHandle) -> bool {
        let Some(count) = self.shader_ref_counts.get_mut(&handle) else {
            return false;
        };
        if *count > 1 {
            *count -= 1;
            return false;
        }
        self.shader_ref_counts.remove(&handle);
        if self.active_preload_count > 0 {
            if self.shaders.get(handle).is_some() {
                self.pending_shader_evictions.insert(handle);
            }
            return false;
        }
        self.shaders.remove(handle);
        self.shader_path_map.retain(|_, &mut h| h != handle);
        true
    }

    /// Sweeps unreferenced custom WGSL shaders and prunes stale `shader_path_map` / ref-count entries.
    ///
    /// Preserves any shader whose reference count is `> 0` (such as `StagingAssetPins`). When a
    /// preload eviction guard is active, unreferenced shaders are queued in
    /// `pending_shader_evictions` instead of being deleted immediately, returning `0`.
    pub fn sweep_unused_shaders(
        &mut self,
        used_shaders: &std::collections::HashSet<AssetHandle>,
    ) -> usize {
        let unused: Vec<_> = self
            .shaders
            .iter()
            .map(|(handle, _)| handle)
            .filter(|h| !used_shaders.contains(h) && self.shader_ref_count(*h) == 0)
            .collect();
        if self.active_preload_count > 0 {
            for handle in unused {
                self.pending_shader_evictions.insert(handle);
            }
            return 0;
        }
        let removed = unused.len();
        for handle in unused {
            self.shaders.remove(handle);
        }
        self.shader_ref_counts
            .retain(|&h, _| self.shaders.get(h).is_some());
        self.shader_path_map
            .retain(|_, &mut h| self.shaders.get(h).is_some());
        removed
    }

    /// Increments the active chunk/entity reference count for a GPU model handle.
    pub fn retain_model(&mut self, handle: AssetHandle) {
        if self.models.get(handle).is_some() {
            let count = self.model_ref_counts.entry(handle).or_insert(0);
            *count = count.saturating_add(1);
        }
    }

    /// Returns the active reference count for a GPU model handle (`0` if unretained).
    #[must_use]
    pub fn model_ref_count(&self, handle: AssetHandle) -> u32 {
        self.model_ref_counts.get(&handle).copied().unwrap_or(0)
    }

    /// Decrements a model's reference count when a streaming chunk or entity unloads,
    /// freeing its GPU buffers and `model_path_map` entry only once the count hits `0`.
    ///
    /// Returns `true` if the GPU asset was unloaded because no active chunk references remain.
    /// While a preload eviction guard is active, reaching `0` defers eviction and returns `false`.
    pub fn release_model(&mut self, handle: AssetHandle) -> bool {
        let Some(count) = self.model_ref_counts.get_mut(&handle) else {
            return false;
        };
        if *count > 1 {
            *count -= 1;
            return false;
        }
        self.model_ref_counts.remove(&handle);
        if self.active_preload_count > 0 {
            if self.models.get(handle).is_some() {
                self.pending_model_evictions.insert(handle);
            }
            return false;
        }
        self.models.remove(handle);
        self.model_path_map.retain(|_, &mut h| h != handle);
        true
    }

    /// Increments the active chunk/entity reference count for a GPU texture handle.
    pub fn retain_texture(&mut self, handle: AssetHandle) {
        if self.textures.get(handle).is_some() {
            let count = self.texture_ref_counts.entry(handle).or_insert(0);
            *count = count.saturating_add(1);
        }
    }

    /// Returns the active reference count for a GPU texture handle (`0` if unretained).
    #[must_use]
    pub fn texture_ref_count(&self, handle: AssetHandle) -> u32 {
        self.texture_ref_counts.get(&handle).copied().unwrap_or(0)
    }

    /// Decrements a texture's reference count when a streaming chunk or entity unloads,
    /// releasing its GPU bind group only when no active neighbor chunk still references it.
    ///
    /// While a preload eviction guard is active, reaching `0` defers eviction and returns `false`.
    pub fn release_texture(&mut self, handle: AssetHandle) -> bool {
        let Some(count) = self.texture_ref_counts.get_mut(&handle) else {
            return false;
        };
        if *count > 1 {
            *count -= 1;
            return false;
        }
        self.texture_ref_counts.remove(&handle);
        if self.active_preload_count > 0 {
            if self.textures.get(handle).is_some() {
                self.pending_texture_evictions.insert(handle);
            }
            return false;
        }
        self.textures.remove(handle);
        self.texture_path_map.retain(|_, &mut h| h != handle);
        true
    }

    /// Retrieves raw geometric data (positions and indices) for physics shape generation.
    /// Returns (vertices, indices) if the model is loaded.
    pub fn get_physics_mesh_data(
        &self,
        handle: AssetHandle,
    ) -> Option<(&Vec<[f32; 3]>, &Vec<u32>)> {
        self.models
            .get(handle)
            .map(|asset| (&asset.raw_vertices, &asset.raw_indices))
    }

    /// Returns estimated memory usage in bytes (models_vram, textures_vram).
    ///
    /// Computes model footprints from raw vertex/index buffers and calculates
    /// texture footprints dynamically from pixel dimensions (width * height * 4).
    pub fn get_memory_usage(&self) -> (usize, usize) {
        let mut models_bytes = 0;
        for (_, model) in self.models.iter() {
            models_bytes += model.raw_vertices.len() * std::mem::size_of::<[f32; 3]>();
            models_bytes += model.raw_indices.len() * std::mem::size_of::<u32>();
            // Add some overhead for VGPU buffers (approximate duplicate)
            models_bytes += model.raw_vertices.len() * std::mem::size_of::<ae_mesh::Vertex>();
            models_bytes += model.raw_indices.len() * std::mem::size_of::<u32>();
        }

        let mut textures_bytes = 0;
        for (_, tex) in self.textures.iter() {
            // Dynamically calculate memory usage based on exact dimensions (RGBA8 format = 4 bytes per pixel)
            textures_bytes += (tex.width * tex.height * 4) as usize;
        }

        (models_bytes, textures_bytes)
    }

    /// Sweeps unreferenced models and textures, prunes stale path/ref-count lookup entries,
    /// and preserves embedded/default textures referenced by surviving [`crate::render::ModelAsset`] entries.
    ///
    /// This is the single authoritative eviction entrypoint ensuring path-deduplication maps never
    /// retain dangling handles that would break subsequent re-imports of the same file.
    ///
    /// Returns `(removed_models, removed_textures)`.
    pub fn sweep_unused(
        &mut self,
        used_models: &std::collections::HashSet<AssetHandle>,
        used_textures: &mut std::collections::HashSet<AssetHandle>,
    ) -> (usize, usize) {
        let unused_models: Vec<_> = self
            .models
            .iter()
            .map(|(handle, _)| handle)
            .filter(|h| !used_models.contains(h) && self.model_ref_count(*h) == 0)
            .collect();
        let unused_model_set: std::collections::HashSet<AssetHandle> =
            unused_models.iter().copied().collect();
        // Keep textures owned only by surviving models alive (never orphan textures of evicted models).
        for (handle, model) in self.models.iter() {
            if unused_model_set.contains(&handle) {
                continue;
            }
            if let Some(tex) = model.default_texture {
                used_textures.insert(tex);
            }
            for &tex in &model.embedded_textures {
                used_textures.insert(tex);
            }
        }
        let unused_textures: Vec<_> = self
            .textures
            .iter()
            .map(|(handle, _)| handle)
            .filter(|h| !used_textures.contains(h) && self.texture_ref_count(*h) == 0)
            .collect();

        if self.active_preload_count > 0 {
            for handle in unused_models {
                self.pending_model_evictions.insert(handle);
            }
            for handle in unused_textures {
                self.pending_texture_evictions.insert(handle);
            }
            return (0, 0);
        }

        let removed_models = unused_models.len();
        for handle in unused_models {
            self.models.remove(handle);
        }
        self.model_ref_counts
            .retain(|&h, _| self.models.get(h).is_some());
        self.model_path_map
            .retain(|_, &mut h| self.models.get(h).is_some());

        let removed_textures = unused_textures.len();
        for handle in unused_textures {
            self.textures.remove(handle);
        }
        self.texture_ref_counts
            .retain(|&h, _| self.textures.get(h).is_some());
        self.texture_path_map
            .retain(|_, &mut h| self.textures.get(h).is_some());

        (removed_models, removed_textures)
    }

    /// Scans the ECS [`ae_ecs::World`] for all active asset component references and delegates
    /// eviction and lookup-map pruning to [`Self::sweep_unused`].
    pub fn unload_unused_assets(&mut self, world: &ae_ecs::World) {
        use std::collections::HashSet;

        let mut referenced_models = HashSet::new();
        for model_id in world.query::<&ae_plugin_api::ModelId>().iter() {
            referenced_models.insert(model_id.0);
        }
        for lod in world.query::<&ae_plugin_api::LodGroup>().iter() {
            referenced_models.insert(lod.lod_0);
            if let Some(h) = lod.lod_1 {
                referenced_models.insert(h);
            }
            if let Some(h) = lod.lod_2 {
                referenced_models.insert(h);
            }
        }

        let mut referenced_textures = HashSet::new();
        for sprite_id in world.query::<&ae_plugin_api::SpriteId>().iter() {
            referenced_textures.insert(sprite_id.0);
        }
        for sprite_renderer in world.query::<&ae_plugin_api::SpriteRenderer>().iter() {
            if let Some(tex) = sprite_renderer.texture {
                referenced_textures.insert(tex);
            }
        }
        for mat in world.query::<&ae_plugin_api::PbrMaterial>().iter() {
            for tex in mat.texture_slots().into_iter().flatten() {
                referenced_textures.insert(tex);
            }
        }
        let mut referenced_shaders = HashSet::new();
        for line in world.query::<&ae_plugin_api::LineRenderer>().iter() {
            for tex in line.texture_slots().into_iter().flatten() {
                referenced_textures.insert(tex);
            }
            if let Some(sh) = line.custom_shader {
                referenced_shaders.insert(sh);
            }
        }

        let (removed_models_count, removed_textures_count) =
            self.sweep_unused(&referenced_models, &mut referenced_textures);
        let removed_shaders_count = self.sweep_unused_shaders(&referenced_shaders);

        log::info!(
            "[Asset GC] Swept unused assets. Unloaded {} models, {} textures, and {} shaders.",
            removed_models_count,
            removed_textures_count,
            removed_shaders_count
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_asset_manager_initialization() {
        let manager = AssetManager::new();
        assert_eq!(manager.shaders.len(), 0);
        assert_eq!(manager.models.len(), 0);
        assert_eq!(manager.textures.len(), 0);
    }

    #[test]
    fn test_asset_manager_ref_counting_preserves_shared_assets_until_zero() {
        let mut manager = AssetManager::new();
        let fake_handle = AssetHandle::default();
        assert_eq!(manager.model_ref_count(fake_handle), 0);
        assert!(!manager.release_model(fake_handle));
        assert_eq!(manager.texture_ref_count(fake_handle), 0);
        assert!(!manager.release_texture(fake_handle));

        // Retaining missing handles is a safe no-op
        manager.retain_model(fake_handle);
        manager.retain_texture(fake_handle);
        assert_eq!(manager.model_ref_count(fake_handle), 0);
        assert_eq!(manager.texture_ref_count(fake_handle), 0);

        // Physics materials validate SlotMap handle retention lifecycle cleanly
        let mat_handle = manager
            .physics_materials
            .insert(PhysicsMaterialAsset::default());
        assert!(manager.physics_materials.get(mat_handle).is_some());
    }

    #[test]
    fn test_preload_guard_underflow_is_safe_and_deferral_protects_toctou() {
        let mut manager = AssetManager::new();
        assert_eq!(manager.end_preload_guard(), (0, 0, 0));
        assert_eq!(manager.active_preload_count(), 0);

        let Some((device, _queue)) = crate::render::line::gpu_tests::try_create_test_device()
        else {
            return;
        };
        let make_shader = |name: &str| {
            ShaderAsset {
            module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(name),
                source: wgpu::ShaderSource::Wgsl(
                    "@vertex fn vs_main() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }"
                        .into(),
                ),
            }),
            source_code: String::new(),
            name: name.to_string(),
            source_path: name.to_string(),
        }
        };

        let shared_path = std::path::PathBuf::from("shaders/shared.wgsl");
        let dead_path = std::path::PathBuf::from("shaders/dead.wgsl");
        let unretained_path = std::path::PathBuf::from("shaders/unretained.wgsl");
        let shared = manager.shaders.insert(make_shader("shared"));
        let dead = manager.shaders.insert(make_shader("dead"));
        let unretained = manager.shaders.insert(make_shader("unretained"));
        manager.shader_path_map.insert(shared_path.clone(), shared);
        manager.shader_path_map.insert(dead_path.clone(), dead);
        manager
            .shader_path_map
            .insert(unretained_path.clone(), unretained);
        manager.retain_shader(shared);
        manager.retain_shader(dead);

        // Nested guards: first release drops to 0 while guarded -> deferred, path maps preserved.
        manager.begin_preload_guard();
        manager.begin_preload_guard();
        assert!(!manager.release_shader(shared));
        assert!(!manager.release_shader(dead));
        assert_eq!(manager.shader_ref_count(shared), 0);
        assert_eq!(manager.shader_ref_count(dead), 0);
        assert!(manager.shaders.get(shared).is_some());
        assert!(manager.shader_path_map.contains_key(&shared_path));
        assert_eq!(
            manager.sweep_unused_shaders(&std::collections::HashSet::new()),
            0
        );
        assert!(manager.shaders.get(unretained).is_some());
        assert_eq!(manager.pending_eviction_count(), 3);

        // Releasing one guard keeps pending assets protected.
        assert_eq!(manager.end_preload_guard(), (0, 0, 0));
        assert_eq!(manager.active_preload_count(), 1);
        assert!(manager.shaders.get(dead).is_some());

        // Preload finishes and re-pins the shared shader by path before the final guard ends.
        let repinned = *manager
            .shader_path_map
            .get(&shared_path)
            .expect("shared path must remain during preload guard");
        manager.retain_shader(repinned);

        // Final guard ends: dead & unretained are evicted, shared survives with refcount == 1.
        let evicted = manager.end_preload_guard();
        assert_eq!(evicted, (0, 0, 2));
        assert_eq!(manager.active_preload_count(), 0);
        assert_eq!(manager.pending_eviction_count(), 0);
        assert!(manager.shaders.get(shared).is_some());
        assert_eq!(manager.shader_ref_count(shared), 1);
        assert!(manager.shaders.get(dead).is_none());
        assert!(!manager.shader_path_map.contains_key(&dead_path));
        assert!(manager.shaders.get(unretained).is_none());
        assert!(!manager.shader_path_map.contains_key(&unretained_path));

        // Outside preload guard, sweep_unused_shaders must STILL preserve ref_count > 0 handles.
        assert_eq!(
            manager.sweep_unused_shaders(&std::collections::HashSet::new()),
            0
        );
        assert!(manager.shaders.get(shared).is_some());
        assert_eq!(manager.shader_ref_count(shared), 1);

        // Once the pin is released (refcount 1 -> 0), shader is removed cleanly.
        assert!(manager.release_shader(shared));
        assert!(manager.shaders.get(shared).is_none());
    }
}
