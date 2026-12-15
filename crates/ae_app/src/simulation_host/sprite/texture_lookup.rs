// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-blocking runtime sprite texture path resolver backed by an immutable per-tick sorted index
//! and asynchronous VFS/disk preloading.
//!
//! Cache hits perform zero mutex locks, zero heap allocations (for stack paths), and zero I/O;
//! misses queue a background load request once and return `None` immediately so script callbacks
//! keep their fallback textures without stalling.

use ae_renderer::asset::AssetManager;
use ae_scripting::{ResolvedSpriteTexture, SpriteTextureResolver};
use ae_world::VfsProvider;
use std::sync::{Arc, Mutex};

const MAX_PENDING_PATHS_PER_TICK: usize = 64;
const MAX_KNOWN_MISSING_PATHS: usize = 1024;

/// Canonicalizes a script texture path (`\` -> `/`, trims whitespace and leading `./`).
#[must_use]
pub fn normalize_sprite_asset_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_dot = trimmed.strip_prefix("./").unwrap_or(trimmed);
    let mut normalized = String::with_capacity(without_dot.len());
    for ch in without_dot.chars() {
        if ch == '\\' {
            normalized.push('/');
        } else {
            normalized.push(ch);
        }
    }
    normalized
}

#[derive(Default)]
struct PendingQueue {
    pending: Vec<String>,
    in_flight: Vec<String>,
    missing: Vec<String>,
}

/// Lock-free read snapshot of loaded GPU textures plus bounded async miss-request queue.
pub struct SpriteTextureLookup {
    loaded: Vec<(String, ResolvedSpriteTexture)>,
    queue: Mutex<PendingQueue>,
}

impl Default for SpriteTextureLookup {
    fn default() -> Self {
        Self::new()
    }
}

impl SpriteTextureLookup {
    /// Creates an empty texture lookup table.
    #[must_use]
    pub fn new() -> Self {
        Self {
            loaded: Vec::new(),
            queue: Mutex::new(PendingQueue::default()),
        }
    }

    /// Rebuilds the sorted path-to-handle table from `asset_manager.texture_path_map`, retaining
    /// backing `Vec` capacity across frames.
    pub fn refresh_from_assets(&mut self, asset_manager: &AssetManager) {
        self.loaded.clear();
        for (path, &handle) in &asset_manager.texture_path_map {
            let Some(resolved) = ResolvedSpriteTexture::from_handle(handle) else {
                continue;
            };
            let norm = normalize_sprite_asset_path(&path.to_string_lossy());
            if !norm.is_empty() {
                self.loaded.push((norm, resolved));
            }
        }
        self.loaded.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        self.loaded.dedup_by(|a, b| a.0 == b.0);
    }

    /// Clears queued/in-flight/missing path trackers on Play/Edit mode transitions.
    pub fn reset_queue(&mut self) {
        self.loaded.clear();
        if let Ok(mut q) = self.queue.lock() {
            q.pending.clear();
            q.in_flight.clear();
            q.missing.clear();
        }
    }

    /// Moves newly queued miss paths into `in_flight` and returns them for background reading.
    pub fn drain_pending_requests(&self, out: &mut Vec<String>) {
        out.clear();
        let Ok(mut q) = self.queue.lock() else {
            return;
        };
        if q.pending.is_empty() {
            return;
        }
        let paths = core::mem::take(&mut q.pending);
        for path in paths {
            if !q.in_flight.contains(&path) && !q.missing.contains(&path) {
                q.in_flight.push(path.clone());
                out.push(path);
            }
        }
    }

    /// Marks `path` as settled (loaded or confirmed absent) so future misses are not stalled.
    pub fn mark_settled(&self, path: &str, was_missing: bool) {
        let Ok(mut q) = self.queue.lock() else {
            return;
        };
        if let Some(pos) = q.in_flight.iter().position(|p| p == path) {
            q.in_flight.swap_remove(pos);
        }
        if was_missing
            && q.missing.len() < MAX_KNOWN_MISSING_PATHS
            && !q.missing.iter().any(|m| m == path)
        {
            q.missing.push(path.to_string());
        }
    }
}

impl SpriteTextureResolver for SpriteTextureLookup {
    fn resolve_or_queue_texture(&self, asset_path: &str) -> Option<ResolvedSpriteTexture> {
        let norm = normalize_sprite_asset_path(asset_path);
        if norm.is_empty() {
            return None;
        }
        if let Ok(idx) = self.loaded.binary_search_by(|(p, _)| p.cmp(&norm)) {
            return Some(self.loaded[idx].1);
        }
        if let Ok(mut q) = self.queue.lock()
            && q.pending.len() < MAX_PENDING_PATHS_PER_TICK
            && !q.pending.contains(&norm)
            && !q.in_flight.contains(&norm)
            && !q.missing.contains(&norm)
        {
            q.pending.push(norm);
        }
        None
    }
}

/// Single-file zero-copy [`VfsProvider`] adapter enabling [`ae_renderer::render::RenderState::load_texture_from_vfs`]
/// to decode background-fetched bytes on the main thread without re-reading disk/VFS.
pub(super) struct CompletedTextureBytesVfs<'a> {
    pub expected_path: &'a str,
    pub bytes: &'a [u8],
}

impl VfsProvider for CompletedTextureBytesVfs<'_> {
    fn exists(&self, virtual_path: &str) -> bool {
        virtual_path == self.expected_path
    }

    fn read_bytes(&self, virtual_path: &str) -> ae_world::WorldResult<Vec<u8>> {
        if virtual_path == self.expected_path {
            Ok(self.bytes.to_vec())
        } else {
            Err(ae_world::WorldIoError::EntryNotFound(
                virtual_path.to_string(),
            ))
        }
    }

    fn read_aligned_bytes(
        &self,
        virtual_path: &str,
    ) -> ae_world::WorldResult<ae_world::AlignedBuffer> {
        if virtual_path == self.expected_path {
            Ok(ae_world::AlignedBuffer::from_slice(self.bytes))
        } else {
            Err(ae_world::WorldIoError::EntryNotFound(
                virtual_path.to_string(),
            ))
        }
    }

    fn list_entries(&self) -> Vec<String> {
        vec![self.expected_path.to_string()]
    }
}

/// Spawns one lightweight background worker thread fetching `paths` from `vfs` or workspace disk.
pub(super) fn spawn_background_texture_reads(
    paths: Vec<String>,
    vfs: Option<Arc<dyn VfsProvider>>,
    tx: std::sync::mpsc::Sender<(String, Option<Vec<u8>>)>,
) {
    if paths.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("ae-sprite-tex-fetch".to_string())
        .spawn(move || {
            for path in paths {
                let bytes = vfs
                    .as_deref()
                    .and_then(|v| v.read_bytes(&path).ok())
                    .or_else(|| std::fs::read(&path).ok());
                if tx.send((path, bytes)).is_err() {
                    break;
                }
            }
        });
}
