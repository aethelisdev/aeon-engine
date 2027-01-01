// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Recursive disk loader registering `.aeanimctrl` controllers and `.aeanim2d` sprite clips
//! from `<project_root>/Content/Animations/` into [`AnimatorAssetStore`].

#[cfg(feature = "2d")]
use ae_2d::animation::SpriteClip2D;
#[cfg(feature = "2d")]
use ae_2d::skeleton::{Bone2D, SkeletalClip2DAsset, Skeleton2D, SpriteMesh2D};
use ae_animator::{AnimatorControllerAsset, StableClipId};
use ae_plugin_api::AssetGuid;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::assets::AnimatorAssetStore;

/// On-disk JSON envelope for `.aeskel2d` 2D skeletal hierarchy assets.
///
/// Stores raw topological [`Bone2D`] records so inverse bind matrices and rest world
/// poses are deterministically recomputed via [`Skeleton2D::new`] on load.
#[cfg(feature = "2d")]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Skeleton2DFileAsset {
    /// Persistent 128-bit asset GUID matching `MeshSkin2D::skeleton_guid`.
    pub guid: u128,
    /// Topologically sorted bone hierarchy (`parent < self_idx`).
    pub bones: Vec<Bone2D>,
}

/// On-disk JSON envelope for `.aemesh2d` triangulated 2D deformable sprite mesh assets.
#[cfg(feature = "2d")]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SpriteMesh2DFileAsset {
    /// Persistent 128-bit asset GUID matching `MeshSkin2D::mesh_guid`.
    pub guid: u128,
    /// Rest-pose vertex buffer, normalized UVs, 4-bone weights, and triangle indices.
    pub mesh: SpriteMesh2D,
}

/// Summary counts produced by [`load_animations_from_dir`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnimationDirLoadReport {
    /// Number of `.aeanimctrl` controller files compiled and registered.
    pub controllers_loaded: usize,
    /// Number of `.aeanim2d` sprite clip files compiled and attached to controllers.
    pub clips_loaded: usize,
    /// Number of `.aeskel2d` 2D skeleton assets loaded and registered.
    pub skeletons_2d_loaded: usize,
    /// Number of `.aemesh2d` 2D sprite mesh assets loaded and registered.
    pub meshes_2d_loaded: usize,
    /// Number of `.aeskelanim2d` 2D skeletal animation clips attached to controllers.
    pub skeletal_clips_2d_loaded: usize,
    /// Number of animation files that failed to read or deserialize.
    pub failed: usize,
}

fn walk_files_sorted(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|x| x.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            walk_files_sorted(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Discovers and registers `.aeanimctrl` controllers and `.aeanim2d` sprite clips located under
/// `dir` into `store`.
///
/// Each controller is registered under `AssetGuid::from_raw(u128::from(asset.guid))` so scene
/// `Animator::controller_guid` references match on-disk controller assets deterministically.
/// Clips are attached to every registered controller whose `clip_guid_map` references `clip.guid`.
/// Missing directories return an empty report without error.
pub fn load_animations_from_dir(
    store: &mut AnimatorAssetStore,
    dir: &Path,
) -> AnimationDirLoadReport {
    let mut report = AnimationDirLoadReport::default();
    if !dir.is_dir() {
        return report;
    }

    let mut files = Vec::new();
    walk_files_sorted(dir, &mut files);

    let mut clip_to_controllers: HashMap<StableClipId, Vec<AssetGuid>> = HashMap::new();
    let mut pending_clips: Vec<PathBuf> = Vec::new();
    let mut pending_skel_clips: Vec<PathBuf> = Vec::new();
    let mut pending_skeletons: Vec<PathBuf> = Vec::new();
    let mut pending_meshes: Vec<PathBuf> = Vec::new();

    for path in files {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if ext.eq_ignore_ascii_case("aeanimctrl") {
            let Ok(bytes) = std::fs::read(&path) else {
                report.failed += 1;
                continue;
            };
            let Ok(asset) = serde_json::from_slice::<AnimatorControllerAsset>(&bytes) else {
                log::warn!("Failed to parse animator controller {:?}", path);
                report.failed += 1;
                continue;
            };
            let guid = AssetGuid::from_raw(u128::from(asset.guid));
            for slot in &asset.clip_slots {
                clip_to_controllers.entry(slot.guid).or_default().push(guid);
            }
            let diags = store.compile_and_register_controller(guid, &asset);
            for d in diags {
                log::warn!("Animator controller {:?} diagnostic: {}", path, d.message);
            }
            report.controllers_loaded += 1;
        } else if ext.eq_ignore_ascii_case("aeanim2d") {
            pending_clips.push(path);
        } else if ext.eq_ignore_ascii_case("aeskel2d") {
            pending_skeletons.push(path);
        } else if ext.eq_ignore_ascii_case("aemesh2d") {
            pending_meshes.push(path);
        } else if ext.eq_ignore_ascii_case("aeskelanim2d") {
            pending_skel_clips.push(path);
        }
    }

    #[cfg(feature = "2d")]
    load_skeletal_2d_assets(
        store,
        &clip_to_controllers,
        &pending_skeletons,
        &pending_meshes,
        &pending_skel_clips,
        &mut report,
    );

    #[cfg(feature = "2d")]
    for clip_path in pending_clips {
        let Ok(bytes) = std::fs::read(&clip_path) else {
            report.failed += 1;
            continue;
        };
        let Ok(mut clip) = serde_json::from_slice::<SpriteClip2D>(&bytes) else {
            log::warn!("Failed to parse 2D sprite clip {:?}", clip_path);
            report.failed += 1;
            continue;
        };
        let Some(targets) = clip_to_controllers.get(&clip.guid) else {
            continue;
        };
        assign_and_queue_clip_textures(store, &mut clip);
        for &ctrl_guid in targets {
            let diags = store.upsert_sprite_clip(ctrl_guid, &clip);
            for d in diags {
                log::warn!("Sprite clip {:?} diagnostic: {}", clip_path, d.message);
            }
        }
        report.clips_loaded += 1;
    }

    #[cfg(not(feature = "2d"))]
    let _ = (
        clip_to_controllers,
        pending_clips,
        pending_skeletons,
        pending_meshes,
        pending_skel_clips,
    );

    report
}

#[cfg(feature = "2d")]
fn load_skeletal_2d_assets(
    store: &mut AnimatorAssetStore,
    clip_to_controllers: &HashMap<StableClipId, Vec<AssetGuid>>,
    skeleton_paths: &[PathBuf],
    mesh_paths: &[PathBuf],
    skel_clip_paths: &[PathBuf],
    report: &mut AnimationDirLoadReport,
) {
    for path in skeleton_paths {
        let Ok(bytes) = std::fs::read(path) else {
            report.failed += 1;
            continue;
        };
        let Ok(file) = serde_json::from_slice::<Skeleton2DFileAsset>(&bytes) else {
            log::warn!("Failed to parse 2D skeleton asset {:?}", path);
            report.failed += 1;
            continue;
        };
        store.register_skeleton_2d(file.guid, Skeleton2D::new(file.bones));
        report.skeletons_2d_loaded += 1;
    }

    for path in mesh_paths {
        let Ok(bytes) = std::fs::read(path) else {
            report.failed += 1;
            continue;
        };
        let Ok(file) = serde_json::from_slice::<SpriteMesh2DFileAsset>(&bytes) else {
            log::warn!("Failed to parse 2D sprite mesh asset {:?}", path);
            report.failed += 1;
            continue;
        };
        store.register_sprite_mesh_2d(file.guid, file.mesh);
        report.meshes_2d_loaded += 1;
    }

    let mut clips_by_ctrl: HashMap<AssetGuid, Vec<SkeletalClip2DAsset>> = HashMap::new();
    for path in skel_clip_paths {
        let Ok(bytes) = std::fs::read(path) else {
            report.failed += 1;
            continue;
        };
        let Ok(clip) = serde_json::from_slice::<SkeletalClip2DAsset>(&bytes) else {
            log::warn!("Failed to parse 2D skeletal clip {:?}", path);
            report.failed += 1;
            continue;
        };
        let Some(targets) = clip_to_controllers.get(&clip.guid) else {
            continue;
        };
        for &ctrl_guid in targets {
            clips_by_ctrl
                .entry(ctrl_guid)
                .or_default()
                .push(clip.clone());
        }
        report.skeletal_clips_2d_loaded += 1;
    }
    for (ctrl_guid, clips) in clips_by_ctrl {
        store.register_skeletal_clips_2d(ctrl_guid, &clips, Vec::new());
    }
}

/// Ensures every frame in `clip` referencing a `texture_path` has a deterministic
/// `texture_guid` (derived via [`ae_world::asset_guid_from_virtual_path`] when absent) and
/// queues the unique `(guid, path)` pair onto `store` for lazy GPU texture binding.
#[cfg(feature = "2d")]
fn assign_and_queue_clip_textures(store: &mut AnimatorAssetStore, clip: &mut SpriteClip2D) {
    for frame in &mut clip.frames {
        let Some(raw_path) = frame.texture_path.as_deref() else {
            continue;
        };
        let norm = raw_path.replace('\\', "/");
        if norm.trim().is_empty() {
            continue;
        }
        let guid = frame
            .texture_guid
            .unwrap_or_else(|| ae_world::asset_guid_from_virtual_path(&norm).as_u128());
        frame.texture_guid = Some(guid);
        store.queue_texture_path(guid, norm);
    }
}

/// Decoded background payload for a single 2D sprite clip texture sheet.
#[cfg(all(feature = "2d", feature = "rendering"))]
pub struct PredecodedAnimTexture {
    /// Deterministic 128-bit texture GUID matching `CompiledSpriteFrame2D::texture_guid`.
    pub guid: u128,
    /// Normalized virtual path used for `asset_manager.texture_path_map` deduplication.
    pub path: String,
    /// Decoded CPU texture data with mip chain pre-computed and clamped to GPU limits.
    pub data: Option<ae_renderer::ae_texture::CpuTextureData>,
}

/// Parallel background pre-decoder for 2D sprite animation sheets queued by [`load_animations_from_dir`].
///
/// Decoding and mip-clamping run off the main thread on `rayon` right after project load so
/// entering Play mode performs fast GPU uploads instead of stalling the UI thread for seconds.
#[cfg(all(feature = "2d", feature = "rendering"))]
pub struct AnimatorTexturePreloader {
    rx: std::sync::mpsc::Receiver<PredecodedAnimTexture>,
    pending_count: usize,
}

#[cfg(all(feature = "2d", feature = "rendering"))]
impl AnimatorTexturePreloader {
    /// Drains all currently queued animation texture paths from `store` and starts decoding them
    /// in parallel on a background worker pool. Returns `None` when nothing is queued.
    #[must_use]
    pub fn start(store: &mut AnimatorAssetStore) -> Option<Self> {
        if !store.has_pending_texture_paths() {
            return None;
        }
        let pending = store.drain_pending_texture_paths();
        let pending_count = pending.len();
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("ae-anim-tex-predecode".to_owned())
            .spawn(move || {
                use rayon::prelude::*;
                let max_dim = ae_renderer::render::resources::texture::MAX_UNCOOKED_TEXTURE_DIM;
                pending.into_par_iter().for_each(|(guid, path)| {
                    let data = std::path::Path::new(&path)
                        .is_file()
                        .then(|| {
                            ae_renderer::ae_texture::parse_texture_file(
                                &path,
                                ae_renderer::ae_texture::ColorSpace::Srgb,
                            )
                            .ok()
                        })
                        .flatten()
                        .map(|mut cpu| {
                            if cpu.mipmaps.is_empty() {
                                cpu.generate_mipmaps();
                            }
                            let start =
                                ae_renderer::render::resources::texture::select_upload_mip_start(
                                    &cpu.mipmaps,
                                    max_dim,
                                );
                            if start > 0 {
                                let clamped = cpu.mipmaps.split_off(start);
                                cpu.width = clamped[0].width;
                                cpu.height = clamped[0].height;
                                cpu.bytes = clamped[0].bytes.clone();
                                cpu.mipmaps = clamped;
                            }
                            cpu
                        });
                    let _ = tx.send(PredecodedAnimTexture { guid, path, data });
                });
            });
        Some(Self { rx, pending_count })
    }

    /// Returns `true` when decoded textures may still be in flight.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.pending_count > 0
    }

    /// Default upper bound of pre-decoded 2D animation textures uploaded to the GPU per frame.
    pub const DEFAULT_PRELOAD_MAX_UPLOADS_PER_FRAME: usize = 2;

    /// Default CPU wall-clock budget spent uploading pre-decoded 2D animation textures per frame.
    pub const DEFAULT_PRELOAD_BUDGET_PER_FRAME: std::time::Duration =
        std::time::Duration::from_millis(2);

    /// Returns `true` when the per-frame preload uploader may accept another decoded texture
    /// within the configured upload count and CPU duration budgets.
    ///
    /// Zero `max_uploads` or zero `max_duration` immediately rejects uploads so disabled or
    /// malformed budgets never stall a frame. When both budgets are positive, the first upload
    /// is always permitted even if prior frame work was already slow, ensuring forward progress.
    #[cfg(feature = "2d")]
    #[must_use]
    pub(crate) fn can_pump_more_predecoded(
        uploaded: usize,
        max_uploads: usize,
        elapsed: std::time::Duration,
        max_duration: std::time::Duration,
    ) -> bool {
        if max_uploads == 0 || max_duration.is_zero() || uploaded >= max_uploads {
            return false;
        }
        uploaded == 0 || elapsed < max_duration
    }

    /// Uploads finished background-decoded textures within `max_uploads` and `max_duration`
    /// budgets without blocking the main thread, returning how many handles were newly registered
    /// on `store`.
    ///
    /// Remaining decoded textures stay buffered in `self.rx` for subsequent frames; queued GPU
    /// `write_texture` commands are flushed by the frame's normal render submit without extra
    /// mid-frame empty submits.
    pub fn pump_ready(
        &mut self,
        store: &mut AnimatorAssetStore,
        render_state: &ae_renderer::render::RenderState,
        asset_manager: &mut ae_renderer::asset::AssetManager,
        max_uploads: usize,
        max_duration: std::time::Duration,
    ) -> usize {
        let started = std::time::Instant::now();
        let mut uploaded = 0_usize;
        while Self::can_pump_more_predecoded(uploaded, max_uploads, started.elapsed(), max_duration)
        {
            let Ok(item) = self.rx.try_recv() else {
                break;
            };
            self.pending_count = self.pending_count.saturating_sub(1);
            if upload_predecoded_item(item, store, render_state, asset_manager) {
                uploaded += 1;
            }
        }
        uploaded
    }

    /// Finishes waiting for remaining in-flight decodes and uploads them before 2D Play evaluation.
    pub fn flush_all(
        &mut self,
        store: &mut AnimatorAssetStore,
        render_state: &ae_renderer::render::RenderState,
        asset_manager: &mut ae_renderer::asset::AssetManager,
    ) -> usize {
        let mut uploaded = 0_usize;
        while self.pending_count > 0 {
            let Ok(item) = self.rx.recv() else {
                self.pending_count = 0;
                break;
            };
            self.pending_count = self.pending_count.saturating_sub(1);
            if upload_predecoded_item(item, store, render_state, asset_manager) {
                uploaded += 1;
                if uploaded.is_multiple_of(4) {
                    render_state.queue.submit(std::iter::empty());
                }
            }
        }
        if uploaded > 0 {
            render_state.queue.submit(std::iter::empty());
        }
        uploaded
    }
}

#[cfg(all(feature = "2d", feature = "rendering"))]
fn upload_predecoded_item(
    item: PredecodedAnimTexture,
    store: &mut AnimatorAssetStore,
    render_state: &ae_renderer::render::RenderState,
    asset_manager: &mut ae_renderer::asset::AssetManager,
) -> bool {
    let key =
        std::fs::canonicalize(&item.path).unwrap_or_else(|_| std::path::PathBuf::from(&item.path));
    if let Some(&existing) = asset_manager.texture_path_map.get(&key)
        && asset_manager.textures.get(existing).is_some()
    {
        asset_manager.retain_texture(existing);
        store.register_texture_handle(item.guid, existing);
        return true;
    }
    let Some(cpu) = item.data else {
        log::warn!(
            "Failed to pre-decode 2D animator clip texture '{}' (guid={:#x})",
            item.path,
            item.guid
        );
        return false;
    };
    let handle = render_state.upload_cpu_texture_data(asset_manager, key, cpu, &item.path);
    if asset_manager.textures.get(handle).is_some() {
        asset_manager.retain_texture(handle);
        store.register_texture_handle(item.guid, handle);
        return true;
    }
    false
}

/// Uploads and registers all pending 2D sprite clip textures queued on `store`, reusing
/// already-cached handles from `asset_manager` when present.
///
/// Returns the number of newly registered texture handles. Once drained, callers should guard
/// with [`AnimatorAssetStore::has_pending_texture_paths`] to keep per-frame cost O(1).
#[cfg(all(feature = "2d", feature = "rendering"))]
pub fn load_pending_animator_textures(
    store: &mut AnimatorAssetStore,
    render_state: &ae_renderer::render::RenderState,
    asset_manager: &mut ae_renderer::asset::AssetManager,
    vfs: Option<&dyn ae_world::VfsProvider>,
) -> usize {
    if !store.has_pending_texture_paths() {
        return 0;
    }
    let pending = store.drain_pending_texture_paths();
    let mut loaded = 0_usize;
    for (guid, path) in pending {
        let resolved = std::fs::canonicalize(&path)
            .ok()
            .and_then(|c| asset_manager.texture_path_map.get(&c).copied())
            .or_else(|| {
                ae_world::sanitize_virtual_path(&path)
                    .ok()
                    .and_then(|clean| asset_manager.texture_path_map.get(&clean).copied())
            })
            .or_else(|| {
                vfs.map(|provider| {
                    render_state.load_texture_from_vfs(asset_manager, provider, &path)
                })
                .filter(|&h| asset_manager.textures.get(h).is_some())
            })
            .or_else(|| {
                std::path::Path::new(&path)
                    .is_file()
                    .then(|| render_state.load_texture(asset_manager, &path))
                    .filter(|&h| asset_manager.textures.get(h).is_some())
            });
        if let Some(handle) = resolved {
            asset_manager.retain_texture(handle);
            store.register_texture_handle(guid, handle);
            loaded += 1;
            if loaded.is_multiple_of(4) {
                render_state.queue.submit(std::iter::empty());
            }
        } else {
            log::warn!(
                "Failed to resolve 2D animator clip texture '{}' (guid={guid:#x})",
                path
            );
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_animator::{
        ClipSlotAsset, LayerAsset, LayerBlendMode, RootMotionMode, StableLayerId, StableMachineId,
        StableNodeId, StateAsset, StateMachineAsset, StateMotionAsset,
    };

    #[test]
    fn test_load_animations_from_dir_handles_missing_and_invalid_and_valid() {
        let mut store = AnimatorAssetStore::new();
        let missing = std::env::temp_dir().join("ae_anim_missing_dir_does_not_exist");
        assert_eq!(
            load_animations_from_dir(&mut store, &missing),
            AnimationDirLoadReport::default()
        );

        let dir = std::env::temp_dir().join(format!("ae_anim_loader_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp anim dir");

        std::fs::write(dir.join("broken.aeanimctrl"), b"{not valid json").expect("write broken");

        let clip_guid = StableClipId(77);
        let state_guid = StableNodeId(10);
        let sm_guid = StableMachineId(20);
        let ctrl = AnimatorControllerAsset {
            guid: 12345,
            name: "TestCtrl".to_owned(),
            clip_slots: vec![ClipSlotAsset {
                guid: clip_guid,
                name: "Idle".to_owned(),
                default_clip_asset_guid: 77,
                duration_secs: 0.5,
            }],
            parameters: Vec::new(),
            state_machines: vec![StateMachineAsset {
                guid: sm_guid,
                name: "Base Layer".to_owned(),
                entry_state_guid: Some(state_guid),
                states: vec![StateAsset {
                    guid: state_guid,
                    name: "Idle".to_owned(),
                    motion: StateMotionAsset::Clip(clip_guid),
                    speed: 1.0,
                    speed_param_guid: None,
                    motion_time_param_guid: None,
                    cycle_offset: 0.0,
                    cycle_offset_param_guid: None,
                    mirror: false,
                    mirror_param_guid: None,
                    looping: true,
                    sync_group: None,
                    root_motion_mode: RootMotionMode::default(),
                    warp_target: None,
                    events: Vec::new(),
                    event_windows: Vec::new(),
                    curves: Vec::new(),
                    warp_windows: Vec::new(),
                    editor_pos: [0.0, 0.0],
                }],
                transitions: Vec::new(),
            }],
            layers: vec![LayerAsset {
                guid: StableLayerId(30),
                name: "Base Layer".to_owned(),
                root_machine_guid: sm_guid,
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            }],
            ..AnimatorControllerAsset::default()
        };
        std::fs::write(
            dir.join("hero.aeanimctrl"),
            serde_json::to_vec(&ctrl).expect("serialize ctrl"),
        )
        .expect("write ctrl");

        #[cfg(feature = "2d")]
        {
            let run_path = "Content/Sprites/Character/run.png";
            let expected_guid = ae_world::asset_guid_from_virtual_path(run_path).as_u128();
            let clip = SpriteClip2D {
                guid: clip_guid,
                name: "Idle".to_owned(),
                default_fps: 10.0,
                looping: true,
                frames: vec![
                    ae_2d::animation::SpriteFrame2D {
                        texture_path: Some("Content\\Sprites\\Character\\run.png".to_owned()),
                        texture_guid: None,
                        uv_rect: [0.0, 0.0, 0.2, 0.25],
                        ..Default::default()
                    },
                    ae_2d::animation::SpriteFrame2D {
                        texture_path: Some("   ".to_owned()),
                        texture_guid: None,
                        uv_rect: [0.2, 0.0, 0.4, 0.25],
                        ..Default::default()
                    },
                    ae_2d::animation::SpriteFrame2D {
                        texture_path: Some(run_path.to_owned()),
                        texture_guid: None,
                        uv_rect: [0.4, 0.0, 0.6, 0.25],
                        ..Default::default()
                    },
                ],
                ..SpriteClip2D::default()
            };
            std::fs::write(
                dir.join("idle.aeanim2d"),
                serde_json::to_vec(&clip).expect("serialize clip"),
            )
            .expect("write clip");

            let report = load_animations_from_dir(&mut store, &dir);
            assert_eq!(report.controllers_loaded, 1);
            assert_eq!(report.failed, 1);
            assert_eq!(report.clips_loaded, 1);
            assert!(store.controller(AssetGuid::from_raw(12345)).is_some());

            let lib = store
                .sprite_library(AssetGuid::from_raw(12345))
                .expect("sprite library registered");
            let compiled = lib.get(ae_animator::ClipSlotId(0)).expect("compiled clip");
            assert_eq!(compiled.frames[0].texture_guid, Some(expected_guid));
            assert_eq!(compiled.frames[1].texture_guid, None);
            assert_eq!(compiled.frames[2].texture_guid, Some(expected_guid));
            assert!(store.has_pending_texture_paths());
            let drained = store.drain_pending_texture_paths();
            assert_eq!(drained.len(), 1);
            assert_eq!(drained[0].0, expected_guid);
            assert_eq!(drained[0].1, run_path);
            assert!(!store.has_pending_texture_paths());

            let _ = std::fs::remove_dir_all(&dir);
        }

        #[cfg(not(feature = "2d"))]
        {
            let report = load_animations_from_dir(&mut store, &dir);
            assert_eq!(report.controllers_loaded, 1);
            assert_eq!(report.failed, 1);
            assert!(store.controller(AssetGuid::from_raw(12345)).is_some());

            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[cfg(feature = "2d")]
    #[test]
    fn test_preload_pump_budget_bounds_uploads_and_rejects_zero_budget() {
        use std::time::Duration;

        assert!(!AnimatorTexturePreloader::can_pump_more_predecoded(
            0,
            0,
            Duration::ZERO,
            Duration::from_millis(2),
        ));
        assert!(!AnimatorTexturePreloader::can_pump_more_predecoded(
            0,
            2,
            Duration::ZERO,
            Duration::ZERO,
        ));
        assert!(AnimatorTexturePreloader::can_pump_more_predecoded(
            0,
            2,
            Duration::from_millis(5),
            Duration::from_millis(2),
        ));
        assert!(AnimatorTexturePreloader::can_pump_more_predecoded(
            1,
            2,
            Duration::from_micros(1999),
            Duration::from_millis(2),
        ));
        assert!(!AnimatorTexturePreloader::can_pump_more_predecoded(
            1,
            2,
            Duration::from_millis(2),
            Duration::from_millis(2),
        ));
        assert!(!AnimatorTexturePreloader::can_pump_more_predecoded(
            2,
            2,
            Duration::ZERO,
            Duration::from_millis(2),
        ));
    }
}
