// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data types, atomic progress tracking, and decoded CPU payloads for VFS-native background
//! scene preloading.

use ae_mesh::ParsedModelData;
use ae_plugin_api::{EntityGuid, SceneEnvironmentSettings};
use ae_texture::CpuTextureData;
use ae_world::{CookedMesh, CookedTexture, EntityRecord, SpatialCellCoord, VfsProvider};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::Receiver;

/// Maximum UTF-8 byte size permitted when preloading a custom WGSL shader from a VFS archive.
pub const MAX_PRELOAD_SHADER_BYTES: usize = 4 * 1024 * 1024;

/// High-level execution stage reported by [`ScenePreloadHandle::progress`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreloadPhase {
    /// Reading and validating the `.aeworld` manifest and any partition cells.
    ReadingWorld = 0,
    /// Extracting and classifying asset paths into `reused_*` versus decode queues.
    CollectingPaths = 1,
    /// Decoding missing models, textures, and shaders in parallel on `rayon`.
    DecodingAssets = 2,
    /// Decoded payload is ready to be consumed on the main thread (`progress == 0.90`).
    Ready = 3,
    /// Preload was cancelled via `cancel_flag` before completion.
    Cancelled = 4,
    /// Preload failed due to an unsafe path, missing world archive, or corrupt data.
    Failed = 5,
}

impl PreloadPhase {
    pub(crate) const fn from_u8(raw: u8) -> Self {
        match raw {
            0 => Self::ReadingWorld,
            1 => Self::CollectingPaths,
            2 => Self::DecodingAssets,
            3 => Self::Ready,
            4 => Self::Cancelled,
            _ => Self::Failed,
        }
    }
}

/// Lock-free progress snapshot returned by [`ScenePreloadHandle::progress`].
///
/// Fraction spans `0.00..=0.90` during background decode; main-thread GPU upload advances
/// `0.90..=0.98` and scene activation completes at `1.00`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreloadProgress {
    /// Current background worker stage.
    pub phase: PreloadPhase,
    /// Normalized background progress in `[0.0, 0.90]`.
    pub fraction: f32,
    /// Number of unique assets decoded so far (excluding reused assets).
    pub decoded_assets: u32,
    /// Total unique assets scheduled for CPU decode.
    pub total_assets: u32,
}

/// Shared atomic progress cell updated from `rayon` workers and polled lock-free per frame.
#[derive(Debug)]
pub(crate) struct AtomicPreloadProgress {
    phase: AtomicU8,
    fraction_bits: AtomicU32,
    decoded_assets: AtomicU32,
    total_assets: AtomicU32,
}

impl AtomicPreloadProgress {
    pub(crate) fn new() -> Self {
        Self {
            phase: AtomicU8::new(PreloadPhase::ReadingWorld as u8),
            fraction_bits: AtomicU32::new(0.0f32.to_bits()),
            decoded_assets: AtomicU32::new(0),
            total_assets: AtomicU32::new(0),
        }
    }

    pub(crate) fn set(&self, phase: PreloadPhase, fraction: f32) {
        let clamped = if fraction.is_finite() {
            fraction.clamp(0.0, 0.90)
        } else {
            0.0
        };
        self.phase.store(phase as u8, Ordering::Release);
        self.fraction_bits
            .store(clamped.to_bits(), Ordering::Release);
    }

    pub(crate) fn set_total_assets(&self, total: u32) {
        self.total_assets.store(total, Ordering::Release);
    }

    pub(crate) fn mark_asset_decoded(&self) {
        let done = self.decoded_assets.fetch_add(1, Ordering::AcqRel) + 1;
        let total = self.total_assets.load(Ordering::Acquire).max(1);
        let ratio = (done as f32 / total as f32).clamp(0.0, 1.0);
        let frac = 0.15 + 0.70 * ratio;
        let new_bits = frac.to_bits();
        // Monotonic CAS ensures parallel rayon completions can never regress reported progress.
        let mut current = self.fraction_bits.load(Ordering::Acquire);
        while new_bits > current {
            match self.fraction_bits.compare_exchange_weak(
                current,
                new_bits,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(observed) => current = observed,
            }
        }
    }

    pub(crate) fn snapshot(&self) -> PreloadProgress {
        let raw_frac = f32::from_bits(self.fraction_bits.load(Ordering::Acquire));
        PreloadProgress {
            phase: PreloadPhase::from_u8(self.phase.load(Ordering::Acquire)),
            fraction: if raw_frac.is_finite() {
                raw_frac.clamp(0.0, 0.90)
            } else {
                0.0
            },
            decoded_assets: self.decoded_assets.load(Ordering::Acquire),
            total_assets: self.total_assets.load(Ordering::Acquire),
        }
    }
}

/// Request descriptor submitted to [`crate::scene_preload::spawn_vfs_scene_preload`].
pub struct VfsScenePreloadRequest {
    /// Active virtual filesystem (`DiskVFS`, `.aepak`, or Android APK bundle).
    pub vfs: Arc<dyn VfsProvider>,
    /// VFS-relative path to the target `.aeworld` archive or manifest.
    pub world_virtual_path: String,
    /// Optional component registry hash allowlist passed to binary decoding.
    pub known_component_hashes: Option<HashSet<u64>>,
    /// Already-loaded model virtual paths (skipped from decode and recorded in `reused_models`).
    pub already_loaded_models: HashSet<String>,
    /// Already-loaded texture virtual paths (skipped from decode and recorded in `reused_textures`).
    pub already_loaded_textures: HashSet<String>,
    /// Already-loaded shader virtual paths (skipped from decode and recorded in `reused_shaders`).
    pub already_loaded_shaders: HashSet<String>,
    /// Cooperative cancellation flag polled before reading/decoding each asset.
    pub cancel_flag: Arc<AtomicBool>,
}

/// CPU-decoded model payload ready for time-sliced main-thread GPU buffer creation.
pub enum DecodedModelPayload {
    /// Pre-cooked engine binary mesh (`AECKM001`).
    Cooked(CookedMesh),
    /// Parsed glTF/GLB geometry, skinning, and material metadata.
    Gltf(Box<ParsedModelData>),
}

/// Preloaded model paired with its virtual and sanitized deduplication key paths.
pub struct DecodedVfsModel {
    /// Original virtual path from `SceneAssetBinding`.
    pub virtual_path: String,
    /// Sanitized canonical key used in `AssetManager::model_path_map`.
    pub clean_key: PathBuf,
    /// Decoded CPU mesh payload.
    pub payload: DecodedModelPayload,
}

/// CPU-decoded texture payload ready for time-sliced main-thread GPU upload.
pub enum DecodedTexturePayload {
    /// Pre-cooked engine texture blob (`AECKT001`), preserving block compression when present.
    Cooked(CookedTexture),
    /// Uncompressed sRGB RGBA8 image bytes with mipmap generation flag.
    Cpu(CpuTextureData),
}

/// Preloaded texture paired with its virtual and sanitized deduplication key paths.
pub struct DecodedVfsTexture {
    /// Original virtual path from `SceneAssetBinding`.
    pub virtual_path: String,
    /// Sanitized canonical key used in `AssetManager::texture_path_map`.
    pub clean_key: PathBuf,
    /// Decoded CPU texture payload.
    pub payload: DecodedTexturePayload,
}

/// Preloaded WGSL shader source ready for sliced main-thread pipeline compilation.
pub struct DecodedVfsShader {
    /// Original virtual path from `SceneAssetBinding`.
    pub virtual_path: String,
    /// Sanitized canonical key used in `AssetManager::shader_path_map`.
    pub clean_key: PathBuf,
    /// Validated UTF-8 WGSL source code.
    pub source: String,
}

/// Complete CPU-side result produced by [`crate::scene_preload::spawn_vfs_scene_preload`].
pub struct DecodedScenePayload {
    /// Persistent [`EntityGuid`] from the `.aeworld` header.
    pub world_guid: EntityGuid,
    /// Target scene domain (`true` = 2D, `false` = 3D).
    pub is_2d: bool,
    /// Cubic spatial partition cell size in world units.
    pub cell_size: f32,
    /// `true` when loaded from a partitioned multi-chunk world archive.
    pub is_partitioned: bool,
    /// All cell coordinates declared in the loaded world document.
    pub available_cells: HashSet<SpatialCellCoord>,
    /// Scene atmosphere, lighting, and gravity snapshot (defaults until world-level overrides exist).
    pub environment: SceneEnvironmentSettings,
    /// All decoded entity records (persistent + partitioned cells).
    pub entities: Vec<EntityRecord>,
    /// Model virtual paths already resident in `AssetManager` (must be staging-pinned).
    pub reused_models: Vec<String>,
    /// Texture virtual paths already resident in `AssetManager` (must be staging-pinned).
    pub reused_textures: Vec<String>,
    /// Shader virtual paths already resident in `AssetManager` (must be staging-pinned).
    pub reused_shaders: Vec<String>,
    /// Newly decoded model payloads awaiting GPU upload.
    pub decoded_models: Vec<DecodedVfsModel>,
    /// Newly decoded texture payloads awaiting GPU upload.
    pub decoded_textures: Vec<DecodedVfsTexture>,
    /// Newly decoded WGSL shader sources awaiting sliced GPU compilation.
    pub decoded_shaders: Vec<DecodedVfsShader>,
    /// Individual non-fatal asset decode failures `(virtual_path, error_message)`.
    pub failed_assets: Vec<(String, String)>,
}

/// Non-blocking handle returned by [`crate::scene_preload::spawn_vfs_scene_preload`].
pub struct ScenePreloadHandle {
    progress: Arc<AtomicPreloadProgress>,
    result_rx: Receiver<Result<DecodedScenePayload, String>>,
    cancel_flag: Arc<AtomicBool>,
}

impl ScenePreloadHandle {
    pub(crate) fn new(
        progress: Arc<AtomicPreloadProgress>,
        result_rx: Receiver<Result<DecodedScenePayload, String>>,
        cancel_flag: Arc<AtomicBool>,
    ) -> Self {
        Self {
            progress,
            result_rx,
            cancel_flag,
        }
    }

    /// Reads the latest lock-free background decode progress without heap allocation.
    #[must_use]
    pub fn progress(&self) -> PreloadProgress {
        self.progress.snapshot()
    }

    /// Signals the background worker to abort before its next read/decode step.
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Release);
    }

    /// Returns `true` if cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::Acquire)
    }

    /// Polls for completion without blocking the main frame loop.
    ///
    /// Returns `Some(Err(...))` if the background worker disconnects/panics without sending a
    /// payload so callers never spin indefinitely or leak an `AssetManager` preload guard.
    pub fn try_take_result(&self) -> Option<Result<DecodedScenePayload, String>> {
        match self.result_rx.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if self.is_cancelled() {
                    Some(Err("Preload cancelled".to_string()))
                } else {
                    Some(Err("Preload worker disconnected unexpectedly".to_string()))
                }
            }
        }
    }
}

impl Drop for ScenePreloadHandle {
    fn drop(&mut self) {
        // Signal early cancellation so abandoned workers stop before decoding remaining assets.
        self.cancel_flag.store(true, Ordering::Release);
    }
}
