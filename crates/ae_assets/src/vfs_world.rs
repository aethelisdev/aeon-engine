// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! VFS-native binary `.aeworld` archive decoding and size/entity guardrails shared across
//! synchronous loaders, background preload workers, and standalone/mobile runtimes.

use ae_world::{
    PartitionCell, VfsProvider, WorldDocument, WorldIoError, WorldResult, sanitize_virtual_path,
};
use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Maximum binary world archive manifest size accepted when opening a scene (256 MiB).
pub const MAX_SCENE_FILE_SIZE: u64 = 256 * 1024 * 1024;

/// Maximum total entity count permitted inside a single decoded `.aeworld` scene.
pub const MAX_SCENE_ENTITIES: usize = 500_000;

/// Decodes a [`WorldDocument`] and all referenced spatial cells directly from `vfs` while
/// polling an optional cooperative `cancel_flag` before reading each partition cell.
///
/// Enforces [`sanitize_virtual_path`], [`MAX_SCENE_FILE_SIZE`], and [`MAX_SCENE_ENTITIES`].
///
/// # Errors
/// Returns [`WorldIoError`] on unsafe paths, cancellation, missing entries, oversized
/// manifests/scenes, corrupted headers, or CRC32 mismatches.
pub fn decode_world_document_from_vfs_cancellable(
    vfs: &dyn VfsProvider,
    world_virtual_path: &str,
    known_hashes: Option<&HashSet<u64>>,
    cancel_flag: Option<&AtomicBool>,
) -> WorldResult<(WorldDocument, bool)> {
    if cancel_flag.is_some_and(|f| f.load(Ordering::Acquire)) {
        return Err(WorldIoError::InvalidLayout("Cancelled".to_string()));
    }
    let clean = sanitize_virtual_path(world_virtual_path)?;
    let normalized = clean.to_string_lossy().replace('\\', "/");
    let manifest_bytes = vfs.read_bytes(&normalized)?;
    if manifest_bytes.len() as u64 > MAX_SCENE_FILE_SIZE {
        return Err(WorldIoError::InvalidLayout(format!(
            "World archive too large ({} bytes, max {MAX_SCENE_FILE_SIZE} bytes)",
            manifest_bytes.len()
        )));
    }
    let mut cursor = Cursor::new(manifest_bytes.as_slice());
    let (index, is_partitioned) = WorldDocument::read_index_with_flags(&mut cursor, known_hashes)?;

    let (doc, partitioned) = if !is_partitioned {
        (
            WorldDocument::decode_full(&manifest_bytes, known_hashes)?,
            false,
        )
    } else {
        let world_parent = Path::new(&normalized)
            .parent()
            .map_or_else(String::new, |p| p.to_string_lossy().replace('\\', "/"));

        let mut cells = BTreeMap::new();
        for part in &index.partitions {
            if cancel_flag.is_some_and(|f| f.load(Ordering::Acquire)) {
                return Err(WorldIoError::InvalidLayout("Cancelled".to_string()));
            }
            let rel = part.coord.relative_chunk_path();
            let full_rel = if world_parent.is_empty() {
                rel
            } else {
                format!("{world_parent}/{rel}")
            };
            let chunk_bytes = vfs.read_bytes(&full_rel)?;
            let cell = PartitionCell::decode_chunk(&chunk_bytes, known_hashes)?;
            cells.insert(part.coord, cell);
        }

        (WorldDocument::from_index_and_cells(index, cells)?, true)
    };

    let total_entities = doc.total_entity_count();
    if total_entities > MAX_SCENE_ENTITIES {
        return Err(WorldIoError::InvalidLayout(format!(
            "World has too many entities ({total_entities}, max {MAX_SCENE_ENTITIES})"
        )));
    }

    Ok((doc, partitioned))
}

/// Decodes a [`WorldDocument`] and all referenced spatial cells directly from `vfs` without OS
/// filesystem directory assumptions.
///
/// # Errors
/// Returns [`WorldIoError`] on unsafe paths, missing entries, oversized manifests/scenes,
/// corrupted headers, or CRC32 mismatches.
pub fn decode_world_document_from_vfs(
    vfs: &dyn VfsProvider,
    world_virtual_path: &str,
    known_hashes: Option<&HashSet<u64>>,
) -> WorldResult<(WorldDocument, bool)> {
    decode_world_document_from_vfs_cancellable(vfs, world_virtual_path, known_hashes, None)
}
