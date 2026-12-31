// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime loader connecting VFS / `.aepak` offline `.hitmask` companions directly to
//! [`CpuAlphaHitMaskRegistry`] with zero runtime GPU readbacks.
//!
//! Shared across standalone desktop/Android runtimes and editor Play hosts so every target reads
//! identical bit-packed alpha hit masks produced by `ae_export`.

use ae_plugin_api::AssetGuid;
use ae_ui_core::alpha_mask::{CpuAlphaHitMask, CpuAlphaHitMaskRegistry};
use ae_world::{VfsProvider, asset_guid_from_virtual_path};

/// Suffix identifying offline baked 1-bit alpha hit-mask companions inside VFS / `.aepak`.
const HIT_MASK_SUFFIX: &str = ".hitmask";

/// Telemetry returned by [`load_hit_masks_from_vfs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HitMaskLoadReport {
    /// Number of valid `.hitmask` entries decoded and inserted into the registry.
    pub loaded: usize,
    /// Number of `.hitmask` entries skipped due to I/O errors or corrupt `AEHM` payloads.
    pub failed: usize,
}

/// Scans `vfs` for offline baked companion `*.hitmask` entries and loads them into `registry`
/// keyed by the owning texture's authoritative [`AssetGuid`].
///
/// Prefers [`VfsProvider::entry_guid`] for the stripped texture virtual path so custom `.aemeta`
/// GUIDs inside `.aepak` archives remain exact, falling back to
/// [`asset_guid_from_virtual_path`] for unindexed disk providers. Corrupt entries are logged and
/// counted in [`HitMaskLoadReport::failed`] without aborting startup.
pub fn load_hit_masks_from_vfs(
    vfs: &dyn VfsProvider,
    registry: &mut CpuAlphaHitMaskRegistry,
) -> HitMaskLoadReport {
    let mut report = HitMaskLoadReport::default();
    for entry in vfs.list_entries() {
        let Some(tex_path) = entry.strip_suffix(HIT_MASK_SUFFIX) else {
            continue;
        };
        if tex_path.is_empty() {
            report.failed += 1;
            continue;
        }
        if load_mask_pair(vfs, tex_path, &entry, registry).is_some() {
            report.loaded += 1;
        } else {
            report.failed += 1;
        }
    }
    report
}

/// Loads a single texture's companion `<texture_virtual_path>.hitmask` from `vfs` into `registry`,
/// returning the owning texture [`AssetGuid`] when decoded successfully.
pub fn load_single_hit_mask_from_vfs(
    vfs: &dyn VfsProvider,
    texture_virtual_path: &str,
    registry: &mut CpuAlphaHitMaskRegistry,
) -> Option<AssetGuid> {
    if texture_virtual_path.trim().is_empty() {
        return None;
    }
    let mask_path = CpuAlphaHitMask::companion_virtual_path(texture_virtual_path);
    load_mask_pair(vfs, texture_virtual_path, &mask_path, registry)
}

#[cfg(feature = "rendering")]
fn texture_guid_for_path(path: &std::path::Path, vfs: Option<&dyn VfsProvider>) -> AssetGuid {
    let raw = path.to_string_lossy().replace('\\', "/");
    let norm = raw.strip_prefix("./").unwrap_or(&raw);
    vfs.and_then(|v| v.entry_guid(norm))
        .unwrap_or_else(|| asset_guid_from_virtual_path(norm))
}

#[cfg(feature = "rendering")]
fn texture_guids_for_asset(
    map_path: &std::path::Path,
    source_path: &str,
    vfs: Option<&dyn VfsProvider>,
) -> [Option<AssetGuid>; 2] {
    let primary = texture_guid_for_path(map_path, vfs);
    let secondary = (!source_path.trim().is_empty())
        .then(|| texture_guid_for_path(std::path::Path::new(source_path), vfs))
        .filter(|&g| g != primary);
    [Some(primary), secondary]
}

/// Resolves a sprite's GPU [`wgpu::TextureView`] and pixel extent `[width, height]` from
/// `asset_manager` using the same VFS GUID derivation as [`sync_ui_textures_and_sprite_guids`].
///
/// Matches both the `texture_path_map` key (canonical or VFS path) and `TextureAsset::source_path`
/// so `UiImage::sprite_id` values derived from project-relative virtual paths resolve reliably.
#[cfg(feature = "rendering")]
#[must_use]
pub fn resolve_sprite_texture_view_and_size<'a>(
    sprite_id: u64,
    asset_manager: &'a ae_renderer::asset::AssetManager,
    vfs: Option<&dyn VfsProvider>,
) -> Option<(&'a wgpu::TextureView, [f32; 2])> {
    for (path, &handle) in &asset_manager.texture_path_map {
        let Some(tex) = asset_manager.textures.get(handle) else {
            continue;
        };
        let guids = texture_guids_for_asset(path, &tex.source_path, vfs);
        if guids
            .into_iter()
            .flatten()
            .any(|g| g.as_u128() as u64 == sprite_id)
        {
            return Some((
                &tex.view,
                [tex.width.max(1) as f32, tex.height.max(1) as f32],
            ));
        }
    }
    None
}

/// Resolves live GPU texture dimensions `[width, height]` backing `sprite_id` inside
/// `asset_manager`, reusing [`texture_guid_for_path`] so IDs match
/// [`sync_ui_textures_and_sprite_guids`].
#[cfg(feature = "rendering")]
#[must_use]
pub fn resolve_sprite_texture_size(
    sprite_id: u64,
    asset_manager: &ae_renderer::asset::AssetManager,
    vfs: Option<&dyn VfsProvider>,
) -> Option<[f32; 2]> {
    resolve_sprite_texture_view_and_size(sprite_id, asset_manager, vfs).map(|(_, size)| size)
}

/// Default VFS path storing the cooked static UI sprite atlas manifest.
pub const STATIC_UI_ATLAS_MANIFEST_PATH: &str = "Content/ui/static_ui_atlas.uiatlas";

/// Loads and validates optional `Content/ui/static_ui_atlas.uiatlas` from `vfs`.
///
/// Returns `None` when the manifest is absent, non-UTF8, or fails validation.
pub fn load_static_ui_atlas_manifest_from_vfs(
    vfs: &dyn VfsProvider,
) -> Option<ae_ui_core::bake::UiAtlasManifest> {
    let raw = vfs.read_bytes(STATIC_UI_ATLAS_MANIFEST_PATH).ok()?;
    let text = match std::str::from_utf8(&raw) {
        Ok(s) => s,
        Err(_) => {
            log::warn!("Ignoring non-UTF8 {STATIC_UI_ATLAS_MANIFEST_PATH}");
            return None;
        }
    };
    match ae_ui_core::bake::UiAtlasManifest::from_json_str(text) {
        Ok(manifest) => Some(manifest),
        Err(err) => {
            log::warn!("Ignoring invalid {STATIC_UI_ATLAS_MANIFEST_PATH}: {err}");
            None
        }
    }
}

/// Loads optional declarative `Config/wasm_widgets.json` entries from `vfs` onto `runtime`
/// when `script-wasmi` is enabled, returning `(loaded, failed)`.
pub fn load_runtime_wasm_widgets_from_vfs(
    vfs: &dyn VfsProvider,
    world: &mut ae_ecs::World,
    runtime: &mut crate::simulation_host::ui::UiRuntimeState,
) -> (usize, usize) {
    #[cfg(feature = "script-wasmi")]
    {
        let mut ctx = crate::simulation_host::ui::WasmPatchContext {
            world,
            widget_registry: &runtime.widget_registry,
            dirty_tracker: Some(&mut runtime.dirty_tracker),
        };
        let report = crate::simulation_host::ui::load_wasm_widgets_from_vfs(
            vfs,
            &mut runtime.wasm_widgets,
            &mut ctx,
        );
        (report.loaded, report.failed)
    }
    #[cfg(not(feature = "script-wasmi"))]
    {
        let _ = (vfs, world, runtime);
        (0, 0)
    }
}

/// Default VFS path storing serialized BCP-47 [`LocaleAssetOverrideTable`] entries.
pub const LOCALE_OVERRIDES_VIRTUAL_PATH: &str = "Config/locale_overrides.json";

/// Loads optional `Config/locale_overrides.json` from `vfs` into `table`.
///
/// Returns the number of loaded override entries (`0` when absent or malformed).
pub fn load_locale_asset_overrides_from_vfs(
    vfs: &dyn VfsProvider,
    table: &mut ae_ui::reactive::localization::LocaleAssetOverrideTable,
) -> usize {
    let Ok(raw) = vfs.read_bytes(LOCALE_OVERRIDES_VIRTUAL_PATH) else {
        return 0;
    };
    let Ok(text) = std::str::from_utf8(&raw) else {
        log::warn!("Ignoring non-UTF8 {LOCALE_OVERRIDES_VIRTUAL_PATH}");
        return 0;
    };
    match ae_ui::reactive::localization::LocaleAssetOverrideTable::from_json_str(text) {
        Ok(loaded) => {
            let count = loaded.overrides.len();
            *table = loaded;
            count
        }
        Err(err) => {
            log::warn!("Ignoring invalid {LOCALE_OVERRIDES_VIRTUAL_PATH}: {err}");
            0
        }
    }
}

/// Resolves the localized sprite ID matching `base_sprite_id` under `localization`'s active locale.
#[cfg(feature = "rendering")]
#[must_use]
pub fn resolve_localized_sprite_id(
    base_sprite_id: u64,
    asset_manager: &ae_renderer::asset::AssetManager,
    vfs: Option<&dyn VfsProvider>,
    localization: &ae_ui::reactive::UiLocalizationManager,
) -> u64 {
    if localization.asset_overrides().is_empty() {
        return base_sprite_id;
    }
    for path in asset_manager.texture_path_map.keys() {
        let base_guid = texture_guid_for_path(path, vfs);
        if base_guid.as_u128() as u64 == base_sprite_id {
            let resolved = localization.resolve_localized_asset_guid(base_guid);
            return resolved.as_u128() as u64;
        }
    }
    base_sprite_id
}

/// Computes a deterministic, allocation-free digest over all live `AssetManager` texture handles
/// and upload revisions so [`sync_ui_textures_and_sprite_guids`] skips string path hashing on
/// steady-state frames.
#[cfg(feature = "rendering")]
fn texture_registry_sync_digest(asset_manager: &ae_renderer::asset::AssetManager) -> u64 {
    let mut count = 0_u64;
    let mut sum = 0_u64;
    let mut xor = 0_u64;
    for &handle in asset_manager.texture_path_map.values() {
        let Some(tex) = asset_manager.textures.get(handle) else {
            continue;
        };
        let key_bits = handle.as_ffi_u64();
        let mut h = key_bits ^ tex.revision.rotate_left(17);
        h = h.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        sum = sum.wrapping_add(h);
        xor ^= h.rotate_left(23);
        count = count.wrapping_add(1);
    }
    count.wrapping_mul(0xbf58_476d_1ce4_e5b9).wrapping_add(sum) ^ xor
}

/// Registers loaded `AssetManager` textures onto `ui_pass` (`register_texture_view` +
/// `register_sprite_asset_guid`) so `UiImage::sprite_id` values derived from texture [`AssetGuid`]
/// render directly and match preloaded offline `.hitmask` blobs.
///
/// Uses an allocation-free handle/revision digest so steady-state Play frames perform zero path
/// string conversions when no texture was added, removed, or reloaded.
#[cfg(feature = "rendering")]
pub fn sync_ui_textures_and_sprite_guids(
    device: &wgpu::Device,
    asset_manager: &ae_renderer::asset::AssetManager,
    vfs: Option<&dyn VfsProvider>,
    ui_pass: &mut ae_ui::UnifiedRuntimeUiPass,
) -> usize {
    let digest = texture_registry_sync_digest(asset_manager);
    if !ui_pass.mark_texture_revision_if_changed(u64::MAX, digest) {
        return 0;
    }
    let mut registered = 0_usize;
    for (path, &handle) in &asset_manager.texture_path_map {
        let Some(tex) = asset_manager.textures.get(handle) else {
            continue;
        };
        for guid in texture_guids_for_asset(path, &tex.source_path, vfs)
            .into_iter()
            .flatten()
        {
            let sprite_id = guid.as_u128() as u64;
            if !ui_pass.mark_texture_revision_if_changed(sprite_id, tex.revision) {
                continue;
            }
            let _ = ui_pass.renderer_mut().register_texture_view(
                device,
                sprite_id,
                &tex.view,
                [tex.width, tex.height],
            );
            ui_pass.register_sprite_asset_guid(sprite_id, guid);
            registered += 1;
        }
    }
    registered
}

fn load_mask_pair(
    vfs: &dyn VfsProvider,
    texture_virtual_path: &str,
    mask_virtual_path: &str,
    registry: &mut CpuAlphaHitMaskRegistry,
) -> Option<AssetGuid> {
    let bytes = match vfs.read_bytes(mask_virtual_path) {
        Ok(b) => b,
        Err(err) => {
            log::warn!("Failed to read hit mask '{mask_virtual_path}': {err}");
            return None;
        }
    };
    let Some(mask) = CpuAlphaHitMask::decode_binary(&bytes) else {
        log::warn!("Ignoring corrupt hit mask payload '{mask_virtual_path}'");
        return None;
    };
    let guid = vfs
        .entry_guid(texture_virtual_path)
        .unwrap_or_else(|| asset_guid_from_virtual_path(texture_virtual_path));
    registry.insert(guid, mask);
    Some(guid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_world::{AssetKind, PakBuilder, PakCodec, PakMemoryVfsProvider};

    #[cfg(feature = "rendering")]
    #[test]
    fn texture_guids_match_canonical_and_virtual_source_paths() {
        let abs = std::path::Path::new("/tmp/project/Content/Sprites/Button/left.png");
        let src = "./Content\\Sprites\\Button\\left.png";
        let expected = asset_guid_from_virtual_path("Content/Sprites/Button/left.png");
        let guids = texture_guids_for_asset(abs, src, None);
        assert_eq!(
            guids[0],
            Some(asset_guid_from_virtual_path(abs.to_str().unwrap()))
        );
        assert_eq!(guids[1], Some(expected));

        // Identical normalized paths must deduplicate to a single entry.
        let same = texture_guids_for_asset(
            std::path::Path::new("Content/Sprites/Button/left.png"),
            src,
            None,
        );
        assert_eq!(same[0], Some(expected));
        assert_eq!(same[1], None);

        // Blank source paths must not produce a bogus secondary GUID.
        let blank = texture_guids_for_asset(abs, "   ", None);
        assert_eq!(blank[1], None);
    }

    #[test]
    fn loads_hit_masks_preserving_custom_pak_guid_and_rejecting_corrupt_entries() {
        let tex_path = "Content/UI/badge.png";
        let custom_guid = AssetGuid::from_raw(0xCAFE_BABE_1234_5678);
        let rgba = [
            0, 0, 0, 0, // (0,0) transparent
            255, 0, 0, 255, // (1,0) opaque
            0, 255, 0, 255, // (0,1) opaque
            0, 0, 255, 16, // (1,1) transparent
        ];
        let valid_mask = CpuAlphaHitMask::from_rgba8(2, 2, &rgba, 0.5).expect("valid mask");
        let mask_path = CpuAlphaHitMask::companion_virtual_path(tex_path);

        let mut builder = PakBuilder::new();
        builder.add_asset_with_guid(
            custom_guid,
            tex_path,
            AssetKind::Texture,
            PakCodec::Raw,
            rgba.to_vec(),
        );
        builder.add_asset(
            &mask_path,
            AssetKind::Unknown,
            PakCodec::Lz4Block,
            valid_mask.encode_binary(),
        );
        builder.add_asset(
            "Content/UI/corrupt.png.hitmask",
            AssetKind::Unknown,
            PakCodec::Raw,
            b"BAD!".to_vec(),
        );
        let pak_bytes = builder.build_to_vec().expect("build pak");
        let vfs = PakMemoryVfsProvider::from_bytes(pak_bytes).expect("mount pak");

        let mut registry = CpuAlphaHitMaskRegistry::new();
        let report = load_hit_masks_from_vfs(&vfs, &mut registry);
        assert_eq!(
            report,
            HitMaskLoadReport {
                loaded: 1,
                failed: 1,
            }
        );
        assert!(!registry.test_hit_or_default(custom_guid, 0.25, 0.25));
        assert!(registry.test_hit_or_default(custom_guid, 0.75, 0.25));
        assert!(registry.test_hit_or_default(custom_guid, 0.25, 0.75));
        assert!(!registry.test_hit_or_default(custom_guid, 0.75, 0.75));

        assert_eq!(load_single_hit_mask_from_vfs(&vfs, "", &mut registry), None);
        assert_eq!(
            load_single_hit_mask_from_vfs(&vfs, "Content/UI/missing.png", &mut registry),
            None
        );
    }

    #[test]
    fn loads_locale_asset_overrides_from_vfs_and_rejects_corrupt_json() {
        let base = AssetGuid::from_raw(0x1111);
        let tr = AssetGuid::from_raw(0x2222);
        let mut src = ae_ui::reactive::localization::LocaleAssetOverrideTable::new();
        assert!(src.insert(base, "tr-TR", tr));
        let json = src.to_pretty_json().expect("serialize overrides");

        let mut builder = PakBuilder::new();
        builder.add_asset(
            LOCALE_OVERRIDES_VIRTUAL_PATH,
            AssetKind::Unknown,
            PakCodec::Raw,
            json.into_bytes(),
        );
        let vfs =
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
        let mut mgr = ae_ui::reactive::UiLocalizationManager::new("tr-TR");
        assert_eq!(
            load_locale_asset_overrides_from_vfs(&vfs, mgr.asset_overrides_mut()),
            1
        );
        assert_eq!(mgr.resolve_localized_asset_guid(base), tr);
        mgr.set_active_locale("en-US").expect("locale");
        assert_eq!(mgr.resolve_localized_asset_guid(base), base);

        // Negative case: invalid JSON leaves existing override table untouched.
        let mut bad_builder = PakBuilder::new();
        bad_builder.add_asset(
            LOCALE_OVERRIDES_VIRTUAL_PATH,
            AssetKind::Unknown,
            PakCodec::Raw,
            b"{invalid".to_vec(),
        );
        let bad_vfs =
            PakMemoryVfsProvider::from_bytes(bad_builder.build_to_vec().expect("bad pak"))
                .expect("bad vfs");
        assert_eq!(
            load_locale_asset_overrides_from_vfs(&bad_vfs, mgr.asset_overrides_mut()),
            0
        );
        assert_eq!(mgr.asset_overrides().overrides.len(), 1);
    }

    #[test]
    fn loads_static_ui_atlas_manifest_from_vfs_and_rejects_invalid_payloads() {
        let manifest_json = br#"{
            "width": 128,
            "height": 64,
            "regions": [{
                "id": "btn",
                "x": 0,
                "y": 0,
                "width": 32,
                "height": 16,
                "uv_min": [0.0, 0.0],
                "uv_max": [0.25, 0.25]
            }]
        }"#;
        let mut builder = PakBuilder::new();
        builder.add_asset(
            STATIC_UI_ATLAS_MANIFEST_PATH,
            AssetKind::Unknown,
            PakCodec::Raw,
            manifest_json.to_vec(),
        );
        let vfs =
            PakMemoryVfsProvider::from_bytes(builder.build_to_vec().expect("pak")).expect("vfs");
        let loaded = load_static_ui_atlas_manifest_from_vfs(&vfs).expect("valid manifest");
        assert_eq!(loaded.width, 128);
        assert_eq!(loaded.height, 64);
        assert!(loaded.find_region("btn").is_some());

        let mut bad_builder = PakBuilder::new();
        bad_builder.add_asset(
            STATIC_UI_ATLAS_MANIFEST_PATH,
            AssetKind::Unknown,
            PakCodec::Raw,
            br#"{"width": 0, "height": 0, "regions": []}"#.to_vec(),
        );
        let bad_vfs = PakMemoryVfsProvider::from_bytes(bad_builder.build_to_vec().expect("pak"))
            .expect("vfs");
        assert!(load_static_ui_atlas_manifest_from_vfs(&bad_vfs).is_none());
    }
}
