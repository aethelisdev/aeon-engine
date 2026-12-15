// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Binary/JSON `.aedata` shared script data codecs and zero-copy VFS-backed read cache.
//!
//! Stores immutable-on-read [`ScriptDataAsset`] instances as `Arc<ScriptDataAsset>` keyed by both
//! normalized virtual path and optional persistent [`AssetGuid`], allowing concurrent worker threads
//! (`std::thread::scope`) to share gameplay configuration tables without locks or heap copies.

use crate::error::{WorldIoError, WorldResult};
use crate::guid::AssetGuid;
use crate::header::{SCRIPT_DATA_MAGIC, decode_checksummed_envelope, encode_checksummed_envelope};
use crate::pak::normalize_pak_path;
use crate::project_layout::AssetMeta;
use crate::vfs::{VfsProvider, sanitize_virtual_path};
use std::collections::HashMap;
use std::sync::Arc;

pub use ae_plugin_api::{
    MAX_SCRIPT_DATA_LIST_DEPTH, SCRIPT_DATA_EXTENSION, SCRIPT_DATA_FORMAT_VERSION, ScriptDataAsset,
    ScriptDataValidationError, ScriptDataValue,
};

/// Encodes `asset` into a CRC32-checksummed [`SCRIPT_DATA_MAGIC`] binary `.aedata` buffer.
///
/// Validates schema invariants (`NaN` guards, non-empty schema/keys, bounded nesting) before
/// encoding `postcard` payload bytes.
///
/// # Errors
/// Returns [`WorldIoError::Serialization`] if validation or `postcard` encoding fails.
pub fn encode_script_data_binary(asset: &ScriptDataAsset) -> WorldResult<Vec<u8>> {
    asset
        .validate()
        .map_err(|e| WorldIoError::Serialization(e.to_string()))?;
    let payload =
        postcard::to_stdvec(asset).map_err(|e| WorldIoError::Serialization(e.to_string()))?;
    Ok(encode_checksummed_envelope(
        SCRIPT_DATA_MAGIC,
        SCRIPT_DATA_FORMAT_VERSION,
        0,
        &payload,
    ))
}

/// Validates and decodes a CRC32-checksummed binary [`SCRIPT_DATA_MAGIC`] `.aedata` payload.
///
/// # Errors
/// Returns [`WorldIoError`] on magic mismatch, unsupported version, checksum corruption,
/// trailing bytes, or schema validation failure.
pub fn decode_script_data_binary(bytes: &[u8]) -> WorldResult<ScriptDataAsset> {
    let env = decode_checksummed_envelope(bytes, SCRIPT_DATA_MAGIC, SCRIPT_DATA_FORMAT_VERSION)?;
    if bytes.len() != crate::header::ENVELOPE_HEADER_BYTES + env.payload.len() {
        return Err(WorldIoError::Serialization(
            "Trailing unframed bytes after .aedata binary envelope".to_string(),
        ));
    }
    let asset: ScriptDataAsset = postcard::from_bytes(env.payload)
        .map_err(|e| WorldIoError::Serialization(e.to_string()))?;
    asset
        .validate()
        .map_err(|e| WorldIoError::Serialization(e.to_string()))?;
    Ok(asset)
}

/// Encodes `asset` as pretty-printed UTF-8 JSON suitable for VCS-friendly `.aedata` authoring files.
///
/// # Errors
/// Returns [`WorldIoError::Serialization`] if validation or JSON formatting fails.
pub fn encode_script_data_json_pretty(asset: &ScriptDataAsset) -> WorldResult<Vec<u8>> {
    asset
        .validate()
        .map_err(|e| WorldIoError::Serialization(e.to_string()))?;
    serde_json::to_vec_pretty(asset).map_err(|e| WorldIoError::Serialization(e.to_string()))
}

/// Automatically detects binary [`SCRIPT_DATA_MAGIC`] envelopes or UTF-8 JSON `.aedata` payloads,
/// returning a validated [`ScriptDataAsset`].
///
/// # Errors
/// Returns [`WorldIoError`] on corrupted envelopes, invalid JSON syntax, or validation failures.
pub fn decode_script_data_auto(bytes: &[u8]) -> WorldResult<ScriptDataAsset> {
    if bytes.starts_with(&SCRIPT_DATA_MAGIC) {
        return decode_script_data_binary(bytes);
    }
    let asset: ScriptDataAsset =
        serde_json::from_slice(bytes).map_err(|e| WorldIoError::Serialization(e.to_string()))?;
    asset
        .validate()
        .map_err(|e| WorldIoError::Serialization(e.to_string()))?;
    Ok(asset)
}

/// Normalizes a virtual `.aedata` path across platform separators while rejecting traversal escapes.
fn canonical_virtual_key(raw: &str) -> WorldResult<String> {
    let clean = sanitize_virtual_path(raw)?;
    Ok(normalize_pak_path(&clean.to_string_lossy()))
}

/// Zero-copy, lock-free-on-read shared cache of decoded [`ScriptDataAsset`] objects (`Arc`).
///
/// Populated via [`Self::load_from_vfs`] on the host thread before simulation/scripting dispatch;
/// worker threads read concurrently through immutable `&ScriptDataCache` borrows (`get`,
/// `get_shared`, `get_by_guid`, `get_field`) without locks or deep clones.
#[derive(Debug, Default, Clone)]
pub struct ScriptDataCache {
    by_path: HashMap<String, Arc<ScriptDataAsset>>,
    guid_to_path: HashMap<AssetGuid, String>,
}

impl ScriptDataCache {
    /// Creates an empty shared `.aedata` cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of cached unique `.aedata` virtual paths.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_path.len()
    }

    /// Returns `true` when no `.aedata` assets are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// Returns `true` if `virtual_path` is already loaded in memory.
    #[must_use]
    pub fn contains(&self, virtual_path: &str) -> bool {
        canonical_virtual_key(virtual_path)
            .ok()
            .is_some_and(|norm| self.by_path.contains_key(&norm))
    }

    /// Returns a zero-copy borrow of a cached [`ScriptDataAsset`] by virtual path.
    ///
    /// Invalid or uncached paths return `None`.
    #[must_use]
    pub fn get(&self, virtual_path: &str) -> Option<&ScriptDataAsset> {
        let norm = canonical_virtual_key(virtual_path).ok()?;
        self.by_path.get(&norm).map(Arc::as_ref)
    }

    /// Returns a shared `Arc<ScriptDataAsset>` handle (refcount bump only, zero deep copy).
    #[must_use]
    pub fn get_shared(&self, virtual_path: &str) -> Option<Arc<ScriptDataAsset>> {
        let norm = canonical_virtual_key(virtual_path).ok()?;
        self.by_path.get(&norm).map(Arc::clone)
    }

    /// Resolves a cached [`ScriptDataAsset`] directly from its persistent [`AssetGuid`].
    #[must_use]
    pub fn get_by_guid(&self, guid: AssetGuid) -> Option<&ScriptDataAsset> {
        if guid.is_nil() {
            return None;
        }
        let path = self.guid_to_path.get(&guid)?;
        self.by_path.get(path).map(Arc::as_ref)
    }

    /// Returns a shared `Arc<ScriptDataAsset>` handle indexed by [`AssetGuid`].
    #[must_use]
    pub fn get_shared_by_guid(&self, guid: AssetGuid) -> Option<Arc<ScriptDataAsset>> {
        if guid.is_nil() {
            return None;
        }
        let path = self.guid_to_path.get(&guid)?;
        self.by_path.get(path).map(Arc::clone)
    }

    /// Looks up a single field inside a cached `.aedata` asset without cloning the asset or map.
    #[must_use]
    pub fn get_field(&self, virtual_path: &str, field_key: &str) -> Option<&ScriptDataValue> {
        self.get(virtual_path)?.get(field_key)
    }

    /// Inserts or replaces a validated `Arc<ScriptDataAsset>` at `virtual_path` with an optional [`AssetGuid`].
    ///
    /// # Errors
    /// Returns [`WorldIoError`] if `virtual_path` fails [`sanitize_virtual_path`] or `asset.validate()` fails.
    pub fn insert_shared(
        &mut self,
        virtual_path: &str,
        guid: Option<AssetGuid>,
        asset: Arc<ScriptDataAsset>,
    ) -> WorldResult<()> {
        let norm = canonical_virtual_key(virtual_path)?;
        asset
            .validate()
            .map_err(|e| WorldIoError::Serialization(e.to_string()))?;
        self.by_path.insert(norm.clone(), asset);
        if let Some(asset_guid) = guid
            && !asset_guid.is_nil()
        {
            self.guid_to_path.insert(asset_guid, norm);
        }
        Ok(())
    }

    /// Returns the cached `Arc<ScriptDataAsset>` for `virtual_path`, or reads, validates, and caches
    /// it once from `vfs` (`read_bytes` + `decode_script_data_auto`).
    ///
    /// Also inspects an adjacent `.aemeta` companion entry in `vfs` when present so [`Self::get_by_guid`]
    /// resolves immediately without requiring separate metadata scanning.
    ///
    /// # Errors
    /// Returns [`WorldIoError`] on invalid paths, missing VFS resources, corrupt payloads, or schema violations.
    pub fn load_from_vfs(
        &mut self,
        vfs: &dyn VfsProvider,
        virtual_path: &str,
    ) -> WorldResult<Arc<ScriptDataAsset>> {
        let norm = canonical_virtual_key(virtual_path)?;
        if let Some(existing) = self.by_path.get(&norm) {
            return Ok(Arc::clone(existing));
        }
        self.decode_and_store_from_vfs(vfs, &norm)
    }

    /// Forces fresh VFS decoding and swaps the cached `Arc<ScriptDataAsset>` (for hot-reload updates).
    ///
    /// # Errors
    /// Returns [`WorldIoError`] if VFS reading or decoding fails; previous cached data stays intact on error.
    pub fn reload_from_vfs(
        &mut self,
        vfs: &dyn VfsProvider,
        virtual_path: &str,
    ) -> WorldResult<Arc<ScriptDataAsset>> {
        let norm = canonical_virtual_key(virtual_path)?;
        self.decode_and_store_from_vfs(vfs, &norm)
    }

    /// Loads (or returns cached) shared asset directly from `guid` via `vfs.read_by_guid(guid)`.
    ///
    /// # Errors
    /// Returns [`WorldIoError`] if `guid` is nil, unresolved by `vfs`, or invalid `.aedata` content.
    pub fn load_by_guid_from_vfs(
        &mut self,
        vfs: &dyn VfsProvider,
        guid: AssetGuid,
    ) -> WorldResult<Arc<ScriptDataAsset>> {
        if guid.is_nil() {
            return Err(WorldIoError::InvalidLayout(
                "AssetGuid::NIL cannot resolve a .aedata asset".to_string(),
            ));
        }
        if let Some(existing) = self.get_shared_by_guid(guid) {
            return Ok(existing);
        }
        let raw = vfs.read_by_guid(guid)?;
        let decoded = decode_script_data_auto(&raw)?;
        let synthetic_path = normalize_pak_path(&format!("__guid/{guid}.aedata"));
        let shared = Arc::new(decoded);
        self.by_path
            .insert(synthetic_path.clone(), Arc::clone(&shared));
        self.guid_to_path.insert(guid, synthetic_path);
        Ok(shared)
    }

    /// Evicts `virtual_path` and any associated GUID alias from the cache.
    ///
    /// Returns `true` if an entry was removed.
    pub fn invalidate(&mut self, virtual_path: &str) -> bool {
        let Ok(norm) = canonical_virtual_key(virtual_path) else {
            return false;
        };
        let removed = self.by_path.remove(&norm).is_some();
        if removed {
            self.guid_to_path.retain(|_, path| path != &norm);
        }
        removed
    }

    /// Clears all cached `.aedata` entries and GUID mappings.
    pub fn clear(&mut self) {
        self.by_path.clear();
        self.guid_to_path.clear();
    }

    fn decode_and_store_from_vfs(
        &mut self,
        vfs: &dyn VfsProvider,
        normalized_path: &str,
    ) -> WorldResult<Arc<ScriptDataAsset>> {
        let raw = vfs.read_bytes(normalized_path)?;
        let asset = decode_script_data_auto(&raw)?;
        let shared = Arc::new(asset);

        let companion_meta_path = format!("{normalized_path}.aemeta");
        let companion_guid = vfs
            .read_bytes(&companion_meta_path)
            .ok()
            .and_then(|bytes| AssetMeta::decode(&bytes).ok())
            .map(|meta| meta.guid);

        self.by_path
            .insert(normalized_path.to_string(), Arc::clone(&shared));
        if let Some(guid) = companion_guid
            && !guid.is_nil()
        {
            self.guid_to_path.insert(guid, normalized_path.to_string());
        }
        Ok(shared)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pak::{PakBuilder, PakCodec};
    use crate::vfs::PakMemoryVfsProvider;
    use crate::world_archive::AssetKind;

    #[test]
    fn test_script_data_binary_and_json_roundtrip_and_auto_decode() {
        let sample = ScriptDataAsset::new("EnemyConfig")
            .with_field("max_hp", ScriptDataValue::Int(250))
            .with_field("move_speed", ScriptDataValue::Float(6.5))
            .with_field(
                "patrol_tint",
                ScriptDataValue::ColorRgba([0.2, 0.9, 0.3, 1.0]),
            )
            .with_field("patrol_axis", ScriptDataValue::Vec3([1.0, 0.0, 0.0]))
            .with_field(
                "loot_table",
                ScriptDataValue::AssetPath("Content/Data/loot.aedata".to_string()),
            );

        let bin = encode_script_data_binary(&sample).expect("encode binary");
        assert!(bin.starts_with(&SCRIPT_DATA_MAGIC));
        assert_eq!(
            decode_script_data_auto(&bin).expect("decode binary"),
            sample
        );

        let json = encode_script_data_json_pretty(&sample).expect("encode json");
        assert_eq!(decode_script_data_auto(&json).expect("decode json"), sample);

        // Bit-flip corruption must fail CRC32 check.
        let mut corrupted = bin.clone();
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0x5A;
        assert!(matches!(
            decode_script_data_binary(&corrupted),
            Err(WorldIoError::ChecksumMismatch { .. })
        ));

        // Trailing bytes beyond envelope payload must fail cleanly.
        let mut with_trailing = bin;
        with_trailing.extend_from_slice(&[0xDE, 0xAD]);
        assert!(decode_script_data_binary(&with_trailing).is_err());

        // Malformed empty/invalid JSON must fail cleanly.
        assert!(decode_script_data_auto(b"{broken json").is_err());
        assert!(decode_script_data_auto(&[]).is_err());
    }

    #[test]
    fn test_script_data_cache_shares_arc_zero_copy_across_parallel_threads() {
        let weapon = ScriptDataAsset::new("WeaponStats")
            .with_field("damage", ScriptDataValue::Float(75.0))
            .with_field("fire_rate", ScriptDataValue::Float(12.0));
        let weapon_bytes = encode_script_data_json_pretty(&weapon).expect("serialize weapon");

        let meta_guid = crate::guid::asset_guid_from_virtual_path("Content/Data/rifle.aedata");
        let meta = AssetMeta {
            guid: meta_guid,
            kind: AssetKind::ScriptData,
            source_size: weapon_bytes.len() as u64,
            source_crc32: crate::header::compute_crc32(&weapon_bytes),
        };

        let mut pak = PakBuilder::new();
        pak.add_asset(
            "Content/Data/rifle.aedata",
            AssetKind::ScriptData,
            PakCodec::Lz4Block,
            weapon_bytes,
        );
        pak.add_asset(
            "Content/Data/rifle.aedata.aemeta",
            AssetKind::Unknown,
            PakCodec::Lz4Block,
            meta.encode().expect("encode meta"),
        );
        let vfs = PakMemoryVfsProvider::from_bytes(pak.build_to_vec().expect("build pak"))
            .expect("mount pak vfs");

        let mut cache = ScriptDataCache::new();
        let first = cache
            .load_from_vfs(&vfs, "/Content/Data/rifle.aedata")
            .expect("load rifle.aedata");
        let second = cache
            .load_from_vfs(&vfs, "Content\\Data\\rifle.aedata")
            .expect("cache hit");

        // Mathematical proof of zero-copy pointer sharing: identical allocation address.
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(cache.len(), 1);
        assert_eq!(
            cache
                .get_by_guid(meta_guid)
                .and_then(|a| a.get_f32("damage")),
            Some(75.0)
        );
        assert_eq!(
            cache
                .get_field("Content/Data/rifle.aedata", "fire_rate")
                .and_then(ScriptDataValue::as_f32),
            Some(12.0)
        );

        // Concurrent immutable worker reads share the exact same Arc allocation with zero locks.
        let cache_ref = &cache;
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..6)
                .map(|_| {
                    s.spawn(|| {
                        let shared = cache_ref
                            .get_shared("Content/Data/rifle.aedata")
                            .expect("worker cache read");
                        assert_eq!(shared.get_f32("damage"), Some(75.0));
                        shared
                    })
                })
                .collect();
            for h in handles {
                let worker_arc = h.join().expect("join worker");
                assert!(Arc::ptr_eq(&first, &worker_arc));
            }
        });

        // Traversal and invalid paths/GUIDs must be rejected safely.
        assert!(cache.load_from_vfs(&vfs, "../secret.aedata").is_err());
        assert!(cache.load_by_guid_from_vfs(&vfs, AssetGuid::NIL).is_err());

        // Eviction unlinks both path and GUID mapping; GUID-first load resolves cleanly from VFS.
        assert!(cache.invalidate("Content/Data/rifle.aedata"));
        assert!(cache.is_empty());
        assert!(cache.get_by_guid(meta_guid).is_none());

        let reloaded = cache
            .reload_from_vfs(&vfs, "Content/Data/rifle.aedata")
            .expect("reload by path");
        assert!(!Arc::ptr_eq(&first, &reloaded));
        assert_eq!(reloaded.get_f32("damage"), Some(75.0));

        cache.clear();
        let pak_guid = crate::guid::AssetGuid::from_raw(0xFEED_1234_5678_9ABC);
        let mut pak2 = PakBuilder::new();
        let direct_guid = pak2.add_asset(
            "Content/Data/armour.aedata",
            AssetKind::ScriptData,
            PakCodec::Lz4Block,
            encode_script_data_binary(
                &ScriptDataAsset::new("ArmourStats")
                    .with_field("defense", ScriptDataValue::Int(40)),
            )
            .expect("encode binary armour"),
        );
        let vfs2 = PakMemoryVfsProvider::from_bytes(pak2.build_to_vec().expect("build pak2"))
            .expect("mount pak2");
        assert!(cache.load_by_guid_from_vfs(&vfs2, pak_guid).is_err());
        let loaded_by_guid = cache
            .load_by_guid_from_vfs(&vfs2, direct_guid)
            .expect("load by guid");
        assert_eq!(loaded_by_guid.get_i64("defense"), Some(40));
    }
}
