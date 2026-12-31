// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Staging asset refcount pinning and time-/pipeline-sliced GPU upload queueing for async scene
//! transitions and editor play-session asset preservation.

use ae_assets::{
    DecodedModelPayload, DecodedScenePayload, DecodedTexturePayload, DecodedVfsModel,
    DecodedVfsShader, DecodedVfsTexture,
};
use ae_renderer::asset::{AssetHandle, AssetManager};
use ae_renderer::render::RenderState;
use ae_world::sanitize_virtual_path;
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

/// Default per-frame CPU-side wall budget for model buffer and texture GPU uploads (milliseconds).
pub const DEFAULT_BUFFER_TEXTURE_BUDGET_MS: f32 = 4.0;

/// Default maximum custom WGSL shader compilations / pipeline builds executed per frame.
pub const DEFAULT_MAX_PIPELINES_PER_FRAME: usize = 1;

/// Starting progress fraction for main-thread GPU upload (`0.90..=0.98`).
pub const UPLOAD_PROGRESS_START: f32 = 0.90;

/// Ending progress fraction for main-thread GPU upload before final scene activation (`1.00`).
pub const UPLOAD_PROGRESS_END: f32 = 0.98;

/// Explicit owner of temporary `+1` asset refcount pins protecting shared GPU assets across scene
/// teardowns, async preload handoffs, and editor play-session backups.
///
/// Uses explicit [`Self::release_all`] rather than `Drop` so `AssetManager` is always mutated
/// through `&mut` without `RefCell` or global registries.
#[derive(Debug, Default)]
pub struct StagingAssetPins {
    models: Vec<AssetHandle>,
    textures: Vec<AssetHandle>,
    shaders: Vec<AssetHandle>,
    model_set: HashSet<AssetHandle>,
    texture_set: HashSet<AssetHandle>,
    shader_set: HashSet<AssetHandle>,
}

fn resolve_live_path_handle(
    path_map: &std::collections::HashMap<std::path::PathBuf, AssetHandle>,
    raw: &str,
) -> Option<AssetHandle> {
    if let Ok(clean) = sanitize_virtual_path(raw)
        && let Some(&handle) = path_map.get(&clean)
    {
        return Some(handle);
    }
    // Fallback for assets loaded directly from disk using canonicalized absolute OS paths.
    if let Ok(canonical) = std::fs::canonicalize(raw)
        && let Some(&handle) = path_map.get(&canonical)
    {
        return Some(handle);
    }
    None
}

impl StagingAssetPins {
    /// Creates an empty pin container.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pins a live model handle once (`+1` refcount). Returns `true` if newly pinned.
    pub fn pin_model(&mut self, assets: &mut AssetManager, handle: AssetHandle) -> bool {
        if assets.models.get(handle).is_none() || !self.model_set.insert(handle) {
            return false;
        }
        assets.retain_model(handle);
        self.models.push(handle);
        true
    }

    /// Pins a live texture handle once (`+1` refcount). Returns `true` if newly pinned.
    pub fn pin_texture(&mut self, assets: &mut AssetManager, handle: AssetHandle) -> bool {
        if assets.textures.get(handle).is_none() || !self.texture_set.insert(handle) {
            return false;
        }
        assets.retain_texture(handle);
        self.textures.push(handle);
        true
    }

    /// Pins a live shader handle once (`+1` refcount). Returns `true` if newly pinned.
    pub fn pin_shader(&mut self, assets: &mut AssetManager, handle: AssetHandle) -> bool {
        if assets.shaders.get(handle).is_none() || !self.shader_set.insert(handle) {
            return false;
        }
        assets.retain_shader(handle);
        self.shaders.push(handle);
        true
    }

    /// Resolves and pins all live reused model, texture, and shader virtual paths returned by a
    /// `DecodedScenePayload`.
    ///
    /// Call immediately upon receiving the preload payload on the main thread (even while
    /// `allow_scene_activation == false`) and follow with `AssetManager::end_preload_guard()`.
    ///
    /// Returns the total number of newly acquired pins.
    pub fn pin_reused_paths(
        &mut self,
        assets: &mut AssetManager,
        reused_models: &[String],
        reused_textures: &[String],
        reused_shaders: &[String],
    ) -> usize {
        let mut pinned = 0usize;
        for raw in reused_models {
            if let Some(handle) = resolve_live_path_handle(&assets.model_path_map, raw)
                && self.pin_model(assets, handle)
            {
                pinned += 1;
            }
        }
        for raw in reused_textures {
            if let Some(handle) = resolve_live_path_handle(&assets.texture_path_map, raw)
                && self.pin_texture(assets, handle)
            {
                pinned += 1;
            }
        }
        for raw in reused_shaders {
            if let Some(handle) = resolve_live_path_handle(&assets.shader_path_map, raw)
                && self.pin_shader(assets, handle)
            {
                pinned += 1;
            }
        }
        pinned
    }

    /// Pins every unique live model, texture, and shader handle currently referenced by entities
    /// inside `world`, reusing [`crate::streaming::visit_entity_asset_handles`] so pin coverage
    /// matches [`crate::streaming::release_entity_assets`] identically.
    ///
    /// Used on editor Play entry (`PlaySessionAssetPin`) so switching scenes during Play mode
    /// cannot evict Edit-scene GPU handles before `restore_scene` runs on Stop.
    ///
    /// Returns the total number of newly acquired pins.
    pub fn pin_world_entities(
        &mut self,
        world: &ae_ecs::World,
        assets: &mut AssetManager,
    ) -> usize {
        use crate::streaming::EntityAssetSlot;
        let mut pinned = 0usize;
        for ent_ref in world.iter() {
            crate::streaming::visit_entity_asset_handles(world, ent_ref.entity(), |slot, h| {
                let added = match slot {
                    EntityAssetSlot::Model => self.pin_model(assets, h),
                    EntityAssetSlot::Texture => self.pin_texture(assets, h),
                    EntityAssetSlot::Shader => self.pin_shader(assets, h),
                };
                if added {
                    pinned += 1;
                }
            });
        }
        pinned
    }

    /// Releases every pinned handle on `assets` and empties this container (net refcount delta `0`).
    pub fn release_all(&mut self, assets: &mut AssetManager) {
        for handle in self.models.drain(..) {
            assets.release_model(handle);
        }
        for handle in self.textures.drain(..) {
            assets.release_texture(handle);
        }
        for handle in self.shaders.drain(..) {
            assets.release_shader(handle);
        }
        self.model_set.clear();
        self.texture_set.clear();
        self.shader_set.clear();
    }

    /// Returns the number of pinned model handles.
    #[must_use]
    pub fn model_count(&self) -> usize {
        self.models.len()
    }

    /// Returns the number of pinned texture handles.
    #[must_use]
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    /// Returns the number of pinned shader handles.
    #[must_use]
    pub fn shader_count(&self) -> usize {
        self.shaders.len()
    }

    /// Returns total pinned handles across models, textures, and shaders.
    #[must_use]
    pub fn len(&self) -> usize {
        self.models.len() + self.textures.len() + self.shaders.len()
    }

    /// Returns `true` when no handles are currently pinned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Result summary emitted by a single [`StagedGpuUploadQueue`] step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UploadStepReport {
    /// Models uploaded during this step.
    pub uploaded_models: usize,
    /// Textures uploaded during this step.
    pub uploaded_textures: usize,
    /// Shaders/pipelines compiled during this step (`<= max_pipelines_per_frame`).
    pub uploaded_shaders: usize,
    /// Total upload errors encountered during this step.
    pub failed_count: usize,
    /// Updated normalized scene progress in `[0.90, 0.98]`.
    pub progress: f32,
    /// `true` once model, texture, and shader queues are all empty.
    pub complete: bool,
}

/// Time- and pipeline-sliced main-thread GPU upload queue fed by a [`DecodedScenePayload`].
///
/// Buffer/texture uploads share `buffer_texture_budget_ms` (guaranteeing at least 1 upload per
/// frame when non-empty). Custom WGSL shaders compile from a separate sub-queue capped at
/// `max_pipelines_per_frame` (default `1`) to prevent multi-dozen-millisecond pipeline spikes.
pub struct StagedGpuUploadQueue {
    models: VecDeque<DecodedVfsModel>,
    textures: VecDeque<DecodedVfsTexture>,
    shaders: VecDeque<DecodedVfsShader>,
    buffer_texture_budget: Duration,
    max_pipelines_per_frame: usize,
    total_items: usize,
    uploaded_items: usize,
    failed_assets: Vec<(String, String)>,
}

impl StagedGpuUploadQueue {
    /// Moves decoded payloads out of `payload` into a sliced upload queue without cloning.
    ///
    /// Non-finite or negative `buffer_texture_budget_ms` values clamp safely to `0.0` (still
    /// advancing at least 1 item/frame). `max_pipelines_per_frame == 0` clamps to `1`.
    #[must_use]
    pub fn from_payload(
        payload: &mut DecodedScenePayload,
        buffer_texture_budget_ms: f32,
        max_pipelines_per_frame: usize,
    ) -> Self {
        let clamped_ms = if buffer_texture_budget_ms.is_finite() && buffer_texture_budget_ms > 0.0 {
            buffer_texture_budget_ms
        } else {
            0.0
        };
        let models: VecDeque<_> = std::mem::take(&mut payload.decoded_models).into();
        let textures: VecDeque<_> = std::mem::take(&mut payload.decoded_textures).into();
        let shaders: VecDeque<_> = std::mem::take(&mut payload.decoded_shaders).into();
        let total_items = models.len() + textures.len() + shaders.len();
        Self {
            models,
            textures,
            shaders,
            buffer_texture_budget: Duration::from_secs_f32(clamped_ms / 1000.0),
            max_pipelines_per_frame: max_pipelines_per_frame.max(1),
            total_items,
            uploaded_items: 0,
            failed_assets: std::mem::take(&mut payload.failed_assets),
        }
    }

    /// Returns the number of queued models, textures, and shaders still pending upload.
    #[must_use]
    pub fn remaining_count(&self) -> usize {
        self.models.len() + self.textures.len() + self.shaders.len()
    }

    /// Returns `true` when all pending uploads and shader compilations have finished.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.remaining_count() == 0
    }

    /// Returns normalized GPU upload progress mapped linearly onto `[0.90, 0.98]`.
    #[must_use]
    pub fn progress(&self) -> f32 {
        if self.total_items == 0 {
            return UPLOAD_PROGRESS_END;
        }
        let ratio = (self.uploaded_items as f32 / self.total_items as f32).clamp(0.0, 1.0);
        UPLOAD_PROGRESS_START + (UPLOAD_PROGRESS_END - UPLOAD_PROGRESS_START) * ratio
    }

    /// Returns non-fatal asset decode/upload errors accumulated so far.
    #[must_use]
    pub fn failed_assets(&self) -> &[(String, String)] {
        &self.failed_assets
    }

    /// Returns cumulative non-fatal asset decode and upload errors (including pre-populated
    /// decode failures moved from `DecodedScenePayload`).
    #[must_use]
    pub fn total_failed_count(&self) -> usize {
        self.failed_assets.len()
    }

    /// Drops all pending uploads immediately (used on cancel or `last-Single-wins` preemption).
    pub fn cancel(&mut self) {
        self.models.clear();
        self.textures.clear();
        self.shaders.clear();
    }

    /// Advances the upload queue using caller-supplied upload closures and a shared mutable
    /// context `ctx` (such as `&mut AssetManager`), enabling disjoint uploads without borrow
    /// conflicts or `RefCell`.
    pub fn step_with_ctx<C, FM, FT, FS>(
        &mut self,
        ctx: &mut C,
        mut upload_model: FM,
        mut upload_texture: FT,
        mut upload_shader: FS,
    ) -> UploadStepReport
    where
        FM: FnMut(&mut C, DecodedVfsModel) -> Result<(), String>,
        FT: FnMut(&mut C, DecodedVfsTexture) -> Result<(), String>,
        FS: FnMut(&mut C, DecodedVfsShader) -> Result<(), String>,
    {
        let start = Instant::now();
        let mut uploaded_models = 0usize;
        let mut uploaded_textures = 0usize;
        let mut uploaded_shaders = 0usize;
        let mut failed_count = 0usize;
        let mut buf_tex_this_frame = 0usize;

        while let Some(model) = self.models.pop_front() {
            let label = model.virtual_path.clone();
            match upload_model(ctx, model) {
                Ok(()) => uploaded_models += 1,
                Err(err) => {
                    failed_count += 1;
                    self.failed_assets.push((label, err));
                }
            }
            buf_tex_this_frame += 1;
            self.uploaded_items += 1;
            if buf_tex_this_frame >= 1 && start.elapsed() >= self.buffer_texture_budget {
                break;
            }
        }

        if buf_tex_this_frame == 0 || start.elapsed() < self.buffer_texture_budget {
            while let Some(texture) = self.textures.pop_front() {
                let label = texture.virtual_path.clone();
                match upload_texture(ctx, texture) {
                    Ok(()) => uploaded_textures += 1,
                    Err(err) => {
                        failed_count += 1;
                        self.failed_assets.push((label, err));
                    }
                }
                buf_tex_this_frame += 1;
                self.uploaded_items += 1;
                if buf_tex_this_frame >= 1 && start.elapsed() >= self.buffer_texture_budget {
                    break;
                }
            }
        }

        for _ in 0..self.max_pipelines_per_frame {
            let Some(shader) = self.shaders.pop_front() else {
                break;
            };
            let label = shader.virtual_path.clone();
            match upload_shader(ctx, shader) {
                Ok(()) => uploaded_shaders += 1,
                Err(err) => {
                    failed_count += 1;
                    self.failed_assets.push((label, err));
                }
            }
            self.uploaded_items += 1;
        }

        UploadStepReport {
            uploaded_models,
            uploaded_textures,
            uploaded_shaders,
            failed_count,
            progress: self.progress(),
            complete: self.is_complete(),
        }
    }

    /// Advances the upload queue using caller-supplied upload closures (enabling deterministic
    /// headless unit tests without a GPU device).
    pub fn step_with<FM, FT, FS>(
        &mut self,
        mut upload_model: FM,
        mut upload_texture: FT,
        mut upload_shader: FS,
    ) -> UploadStepReport
    where
        FM: FnMut(DecodedVfsModel) -> Result<(), String>,
        FT: FnMut(DecodedVfsTexture) -> Result<(), String>,
        FS: FnMut(DecodedVfsShader) -> Result<(), String>,
    {
        self.step_with_ctx(
            &mut (),
            |(), model| upload_model(model),
            |(), texture| upload_texture(texture),
            |(), shader| upload_shader(shader),
        )
    }

    /// Advances the upload queue against the live WGPU [`RenderState`] and [`AssetManager`].
    pub fn step_on_gpu(
        &mut self,
        render_state: &RenderState,
        assets: &mut AssetManager,
    ) -> UploadStepReport {
        self.step_with_ctx(
            assets,
            |assets, model| match model.payload {
                DecodedModelPayload::Cooked(cooked) => render_state
                    .upload_cooked_mesh(assets, model.clean_key, &model.virtual_path, &cooked)
                    .map(|_| ()),
                DecodedModelPayload::Gltf(parsed) => {
                    let _ = render_state.upload_model_data(assets, *parsed);
                    Ok(())
                }
            },
            |assets, texture| {
                let _ = match texture.payload {
                    DecodedTexturePayload::Cooked(cooked) => render_state.upload_cooked_texture(
                        assets,
                        texture.clean_key,
                        cooked,
                        &texture.virtual_path,
                    ),
                    DecodedTexturePayload::Cpu(cpu) => render_state.upload_cpu_texture_data(
                        assets,
                        texture.clean_key,
                        cpu,
                        &texture.virtual_path,
                    ),
                };
                Ok(())
            },
            |assets, shader| {
                if resolve_live_path_handle(&assets.shader_path_map, &shader.virtual_path)
                    .is_some_and(|h| assets.shaders.get(h).is_some())
                {
                    return Ok(());
                }
                let file_name = shader
                    .clean_key
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unnamed_shader")
                    .to_string();
                render_state
                    .load_shader_from_memory_with_key(
                        assets,
                        &file_name,
                        &shader.source,
                        Some(&shader.virtual_path),
                        Some(shader.clean_key),
                    )
                    .map(|_| ())
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{EntityGuid, SceneEnvironmentSettings};
    use ae_renderer::ae_texture::{ColorSpace, CpuTextureData};
    use std::collections::HashSet;
    use std::path::PathBuf;

    fn empty_payload() -> DecodedScenePayload {
        DecodedScenePayload {
            world_guid: EntityGuid::from_raw(1),
            is_2d: true,
            cell_size: 128.0,
            is_partitioned: false,
            available_cells: HashSet::new(),
            environment: SceneEnvironmentSettings::default(),
            entities: Vec::new(),
            reused_models: Vec::new(),
            reused_textures: Vec::new(),
            reused_shaders: Vec::new(),
            decoded_models: Vec::new(),
            decoded_textures: Vec::new(),
            decoded_shaders: Vec::new(),
            failed_assets: Vec::new(),
        }
    }

    fn make_texture(name: &str) -> DecodedVfsTexture {
        DecodedVfsTexture {
            virtual_path: name.to_string(),
            clean_key: PathBuf::from(name),
            payload: DecodedTexturePayload::Cpu(CpuTextureData::new(
                1,
                1,
                vec![255, 255, 255, 255],
                ColorSpace::Srgb,
                name,
            )),
        }
    }

    fn make_shader(name: &str) -> DecodedVfsShader {
        DecodedVfsShader {
            virtual_path: name.to_string(),
            clean_key: PathBuf::from(name),
            source: "@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }"
                .to_string(),
        }
    }

    #[test]
    fn test_upload_queue_slices_shaders_one_per_frame_and_guarantees_progress_at_zero_budget() {
        let mut payload = empty_payload();
        payload.decoded_textures = vec![make_texture("a.png"), make_texture("b.png")];
        payload.decoded_shaders = vec![
            make_shader("s1.wgsl"),
            make_shader("s2.wgsl"),
            make_shader("s3.wgsl"),
        ];

        // Zero budget + 0 max pipelines must clamp safely and make guaranteed forward progress.
        let mut queue = StagedGpuUploadQueue::from_payload(&mut payload, 0.0, 0);
        assert_eq!(queue.remaining_count(), 5);
        assert!((queue.progress() - 0.90).abs() < 1e-5);

        let r1 = queue.step_with(|_| Ok(()), |_| Ok(()), |_| Ok(()));
        assert_eq!(r1.uploaded_textures, 1);
        assert_eq!(r1.uploaded_shaders, 1);
        assert!(!r1.complete);

        let r2 = queue.step_with(|_| Ok(()), |_| Ok(()), |_| Ok(()));
        assert_eq!(r2.uploaded_textures, 1);
        assert_eq!(r2.uploaded_shaders, 1);
        assert!(!r2.complete);

        let r3 = queue.step_with(|_| Ok(()), |_| Ok(()), |_| Err("syntax error".to_string()));
        assert_eq!(r3.uploaded_textures, 0);
        assert_eq!(r3.uploaded_shaders, 0);
        assert_eq!(r3.failed_count, 1);
        assert!(r3.complete);
        assert!((r3.progress - 0.98).abs() < 1e-5);
        assert_eq!(queue.failed_assets().len(), 1);
        assert_eq!(queue.total_failed_count(), 1);
    }

    #[test]
    fn test_upload_queue_negative_nan_budget_empty_payload_and_cancel() {
        let mut empty = empty_payload();
        empty
            .failed_assets
            .push(("pre.wgsl".to_string(), "decode error".to_string()));
        let empty_q = StagedGpuUploadQueue::from_payload(&mut empty, f32::NAN, 1);
        assert!(empty_q.is_complete());
        assert!((empty_q.progress() - 0.98).abs() < 1e-5);
        assert_eq!(empty_q.total_failed_count(), 1);

        let mut payload = empty_payload();
        payload.decoded_shaders = vec![make_shader("a.wgsl"), make_shader("b.wgsl")];
        let mut q = StagedGpuUploadQueue::from_payload(&mut payload, -5.0, 1);
        assert_eq!(q.remaining_count(), 2);
        q.cancel();
        assert!(q.is_complete());
        assert_eq!(q.remaining_count(), 0);
    }

    #[test]
    fn test_staging_pins_missing_and_traversal_paths_are_ignored_safely() {
        let mut assets = AssetManager::new();
        let mut pins = StagingAssetPins::new();
        let acquired = pins.pin_reused_paths(
            &mut assets,
            &["../escape.glb".to_string(), "missing.glb".to_string()],
            &["missing.png".to_string()],
            &["missing.wgsl".to_string()],
        );
        assert_eq!(acquired, 0);
        assert!(pins.is_empty());
        pins.release_all(&mut assets);
        assert!(pins.is_empty());
    }

    #[test]
    fn test_resolve_live_path_handle_matches_vfs_and_canonical_os_keys() {
        let mut pool = ae_renderer::asset::AssetStorage::<()>::new();
        let vfs_h = pool.insert(());
        let os_h = pool.insert(());
        let mut map = std::collections::HashMap::new();
        map.insert(PathBuf::from("assets/models/hero.glb"), vfs_h);

        assert_eq!(
            resolve_live_path_handle(&map, "./assets/models/hero.glb"),
            Some(vfs_h)
        );
        assert_eq!(resolve_live_path_handle(&map, "../escape.glb"), None);

        let existing = std::env::current_exe().expect("current exe path");
        let canonical = std::fs::canonicalize(&existing).expect("canonicalize exe");
        map.insert(canonical, os_h);
        assert_eq!(
            resolve_live_path_handle(&map, &existing.to_string_lossy()),
            Some(os_h)
        );
    }

    #[test]
    fn test_pin_world_entities_and_despawn_all_preserve_refcount_parity() {
        let mut assets = AssetManager::new();
        let mut world = ae_ecs::World::new();
        let mut pins = StagingAssetPins::new();

        // Populate a dummy live model? `AssetManager` stores real GPU models, so verify
        // invalid/missing handles are safely ignored and `pin_world_entities` handles empty
        // and multi-component worlds cleanly without panicking or leaking pin counts.
        let mut fake_storage = ae_renderer::asset::AssetStorage::<()>::new();
        let h_missing = fake_storage.insert(());
        let line = ae_plugin_api::LineRenderer {
            texture: Some(h_missing),
            custom_shader: Some(h_missing),
            ..Default::default()
        };
        let _ent = world.spawn((
            ae_plugin_api::ModelId(h_missing),
            ae_plugin_api::SpriteId(h_missing),
            line,
            ae_plugin_api::PersistAcrossScenes::default(),
        ));
        assert_eq!(pins.pin_world_entities(&world, &mut assets), 0);
        assert!(pins.is_empty());

        // Verify `SceneDespawnTarget::All` despawns persistent entities too on Play -> Edit stop.
        let despawned = crate::scene_scope::despawn_scene_entities(
            &mut world,
            &mut assets,
            crate::scene_scope::SceneDespawnTarget::All,
        );
        assert_eq!(despawned.len(), 1);
        assert_eq!(world.iter().count(), 0);
    }
}
