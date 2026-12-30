// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Parallel asset cooking (`CookedMesh`, `CookedTexture`, `CookedAudio`), platform-keyed
//! `Intermediate/<target>/` caching, and `16`-byte aligned `.aepak` archive construction.

use crate::budget::{BuildSizeBudget, BuildSizeReport, PakEntryBudgetRole};
use crate::dependency_graph::{DependencyGraph, DiscoveredAsset};
use crate::error::{ExportError, ExportResult};
use ae_audio::audio_manager::decode_audio_bytes_to_cooked;
use ae_mesh::{ParsedModelData, SubmeshAlphaMode, Vertex, parse_gltf_bytes};
use ae_texture::loader::{cpu_texture_to_cooked, parse_texture_bytes};
use ae_texture::{
    ColorSpace, CpuTextureData, encode_bc7_rgba8, find_astcenc_executable,
    try_encode_astc4x4_via_cli,
};
use ae_ui_core::alpha_mask::CpuAlphaHitMask;
use ae_ui_core::bake::bake_alpha_hit_mask_bytes;
use ae_ui_core::{UI_ATLAS_MANIFEST_EXTENSION, UiAtlasManifest};
use ae_world::{
    AlignedBuffer, AssetGuid, AssetKind, CookedAlphaMode, CookedMesh, CookedMipLevel,
    CookedSubmesh, CookedTexture, CookedTextureFormat, PakBuilder, PakCodec,
    ProjectWorkspaceLayout, TargetTextureProfile, asset_guid_from_virtual_path,
    compute_asset_content_hash, decode_script_data_auto, encode_script_data_binary,
    read_cached_cook_bytes, write_cached_cook_bytes,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Compression strategy applied to asset blocks inside `game.aepak`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CookCompressionProfile {
    /// `64 KiB` independent LZ4 blocks enabling fast random-access decompression.
    #[default]
    FastLz4,
    /// Raw uncompressed `16`-byte aligned storage for minimum CPU decode overhead.
    UncompressedRaw,
}

impl CookCompressionProfile {
    /// Converts this profile to the underlying [`PakCodec`] used by `PakBuilder`.
    #[must_use]
    pub const fn to_pak_codec(self) -> PakCodec {
        match self {
            Self::FastLz4 => PakCodec::Lz4Block,
            Self::UncompressedRaw => PakCodec::Raw,
        }
    }
}

/// Default normalized alpha threshold used when baking opt-in `.hitmask` blobs offline.
const DEFAULT_ALPHA_HIT_MASK_THRESHOLD: f32 = 0.5;

/// Quantitative metrics summarizing an incremental cook and pack execution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CookSummary {
    /// Total source assets processed from [`DependencyGraph`].
    pub total_assets: usize,
    /// Assets reused directly from `Intermediate/<target>/<hash>.cook`.
    pub cache_hits: usize,
    /// Assets decoded, cooked, and written into `Intermediate/` during this run.
    pub cooked_fresh: usize,
    /// Non-cooked assets (shaders, prefabs, world files) packed directly.
    pub raw_copied: usize,
    /// Number of opt-in 1-bit `.hitmask` companions baked or reused from cache.
    pub hit_masks_baked: usize,
    /// Number of eligible UI sprites packed automatically into `static_ui_atlas`.
    pub ui_atlas_sprites: usize,
    /// Number of unique Unicode codepoints baked into `baked_font_subset.json`.
    pub font_subset_glyphs: usize,
    /// Final written `game.aepak` archive size in bytes.
    pub pak_bytes: u64,
    /// Measured byte breakdown across budget categories.
    pub size_report: BuildSizeReport,
}

struct CookCounters {
    cache_hits: AtomicUsize,
    cooked_fresh: AtomicUsize,
    raw_copied: AtomicUsize,
    hit_masks_baked: AtomicUsize,
}

impl CookCounters {
    const fn new() -> Self {
        Self {
            cache_hits: AtomicUsize::new(0),
            cooked_fresh: AtomicUsize::new(0),
            raw_copied: AtomicUsize::new(0),
            hit_masks_baked: AtomicUsize::new(0),
        }
    }
}

struct CookContext<'a> {
    intermediate_dir: &'a Path,
    profile: TargetTextureProfile,
    codec: PakCodec,
    counters: &'a CookCounters,
}
struct PreparedPakEntry {
    guid: AssetGuid,
    virtual_path: String,
    kind: AssetKind,
    role: PakEntryBudgetRole,
    codec: PakCodec,
    bytes: Vec<u8>,
}

/// Incrementally cooks all discovered assets in parallel via `rayon`, reusing valid
/// `Intermediate/<target>/` cache blobs, baking opt-in `.hitmask` companions for textures marked
/// with `generate_alpha_hit_mask`, enforcing optional [`BuildSizeBudget`] ceilings, and packing
/// everything into a `16`-byte aligned `game.aepak` archive at `pak_output_path`.
///
/// # Errors
/// Returns [`ExportError`] if any asset fails to read/decode, archive writing fails, or any
/// configured [`BuildSizeBudget`] limit is exceeded (without overwriting `pak_output_path`).
pub fn cook_and_pack_project(
    graph: &DependencyGraph,
    pak_output_path: &Path,
    profile: TargetTextureProfile,
    compression: CookCompressionProfile,
    budget: Option<&BuildSizeBudget>,
    progress: &mut dyn FnMut(f32, &str),
) -> ExportResult<CookSummary> {
    let layout = ProjectWorkspaceLayout::new(&graph.project_root);
    let intermediate_dir = layout.intermediate_dir();
    let counters = CookCounters::new();
    let codec = compression.to_pak_codec();
    let ctx = CookContext {
        intermediate_dir: &intermediate_dir,
        profile,
        codec,
        counters: &counters,
    };

    progress(0.15, "Cooking project assets in parallel...");

    let prepared_assets: Vec<PreparedPakEntry> = graph
        .assets
        .par_iter()
        .map(|asset| cook_single_asset(asset, &ctx))
        .collect::<ExportResult<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();

    progress(0.75, "Packing 16-byte aligned game.aepak...");

    let mut size_report = BuildSizeReport::default();
    let mut builder = PakBuilder::new();
    builder.add_asset(
        "aeon_project.json",
        AssetKind::Unknown,
        codec,
        graph.project_config_bytes.clone(),
    );

    for world in &graph.worlds {
        let world_bytes = std::fs::read(&world.disk_path)?;
        builder.add_asset(&world.virtual_path, AssetKind::Unknown, codec, world_bytes);
        for (chunk_virt, chunk_disk) in &world.chunk_files {
            let chunk_bytes = std::fs::read(chunk_disk)?;
            builder.add_asset(chunk_virt, AssetKind::Unknown, codec, chunk_bytes);
        }
    }

    for entry in prepared_assets {
        size_report.record_entry(entry.kind, entry.role, entry.bytes.len() as u64);
        builder.add_asset_with_guid(
            entry.guid,
            &entry.virtual_path,
            entry.kind,
            entry.codec,
            entry.bytes,
        );
    }

    let mut ui_atlas_sprites = 0usize;
    let mut font_subset_glyphs = 0usize;
    if let Some((font_entries, glyph_count)) =
        crate::ui_bake::bake_font_subset_from_assets(&graph.assets, codec)?
    {
        font_subset_glyphs = glyph_count;
        for font_entry in font_entries {
            size_report.record_entry(
                font_entry.kind,
                font_entry.role,
                font_entry.bytes.len() as u64,
            );
            builder.add_asset(
                &font_entry.virtual_path,
                font_entry.kind,
                font_entry.codec,
                font_entry.bytes,
            );
        }
    }
    if let Some((atlas_entries, sprite_count)) =
        crate::ui_bake::bake_static_ui_atlas_from_assets(&graph.assets, codec, profile)?
    {
        ui_atlas_sprites = sprite_count;
        for entry in atlas_entries {
            size_report.record_entry(entry.kind, entry.role, entry.bytes.len() as u64);
            builder.add_asset(&entry.virtual_path, entry.kind, entry.codec, entry.bytes);
        }
    }

    if let Some(parent) = pak_output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let tmp_pak = pak_output_path.with_extension("aepak.tmp");
    builder.write_to_file(&tmp_pak)?;
    let pak_bytes = std::fs::metadata(&tmp_pak)?.len();
    size_report.total_pak_bytes = pak_bytes;

    if let Some(policy) = budget
        && let Err(err) = policy.validate(&size_report)
    {
        let _ = std::fs::remove_file(&tmp_pak);
        return Err(err);
    }

    std::fs::rename(&tmp_pak, pak_output_path)?;
    progress(1.0, "Packed game.aepak successfully.");

    Ok(CookSummary {
        total_assets: graph.assets.len(),
        cache_hits: counters.cache_hits.load(Ordering::Relaxed),
        cooked_fresh: counters.cooked_fresh.load(Ordering::Relaxed),
        raw_copied: counters.raw_copied.load(Ordering::Relaxed),
        hit_masks_baked: counters.hit_masks_baked.load(Ordering::Relaxed),
        ui_atlas_sprites,
        font_subset_glyphs,
        pak_bytes,
        size_report,
    })
}

fn cook_single_asset(
    asset: &DiscoveredAsset,
    ctx: &CookContext<'_>,
) -> ExportResult<Vec<PreparedPakEntry>> {
    let raw_bytes = std::fs::read(&asset.disk_path)?;
    let content_hash = compute_asset_content_hash(&raw_bytes);

    let hit_mask_bytes = if asset.kind == AssetKind::Texture && asset.generate_alpha_hit_mask {
        Some(load_or_bake_hit_mask(
            asset,
            &raw_bytes,
            content_hash,
            ctx.intermediate_dir,
            ctx.profile,
        )?)
    } else {
        None
    };

    let (final_bytes, entry_codec) = match cook_ext_for_kind(asset.kind) {
        Some(ext) => {
            let pak_codec = match asset.kind {
                // Binary ScriptData envelopes do not pre-compress sections; allow .aepak block LZ4.
                AssetKind::ScriptData => ctx.codec,
                // Mesh/texture/audio cooked blobs already use internal LZ4 compression.
                _ => PakCodec::Raw,
            };
            if let Some(cached) =
                read_cached_cook_bytes(ctx.intermediate_dir, ctx.profile, content_hash, ext)
            {
                ctx.counters.cache_hits.fetch_add(1, Ordering::Relaxed);
                (cached, pak_codec)
            } else {
                let cooked = encode_cooked_asset(asset, &raw_bytes, ctx.profile)?;
                let _ = write_cached_cook_bytes(
                    ctx.intermediate_dir,
                    ctx.profile,
                    content_hash,
                    ext,
                    &cooked,
                )?;
                ctx.counters.cooked_fresh.fetch_add(1, Ordering::Relaxed);
                (cooked, pak_codec)
            }
        }
        None => {
            ctx.counters.raw_copied.fetch_add(1, Ordering::Relaxed);
            (raw_bytes, ctx.codec)
        }
    };

    let role = if is_ui_atlas_manifest_path(&asset.disk_path) {
        let raw_text =
            std::str::from_utf8(&final_bytes).map_err(|e| ExportError::AssetCookFailed {
                asset: asset.virtual_path.clone(),
                reason: format!("Invalid UTF-8 in UI atlas manifest: {e}"),
            })?;
        UiAtlasManifest::from_json_str(raw_text).map_err(|reason| {
            ExportError::AssetCookFailed {
                asset: asset.virtual_path.clone(),
                reason,
            }
        })?;
        PakEntryBudgetRole::UiAtlas
    } else {
        PakEntryBudgetRole::Standard
    };

    let mut entries = vec![PreparedPakEntry {
        guid: asset.guid,
        virtual_path: asset.virtual_path.clone(),
        kind: asset.kind,
        role,
        codec: entry_codec,
        bytes: final_bytes,
    }];

    if let Some(mask_bytes) = hit_mask_bytes {
        ctx.counters.hit_masks_baked.fetch_add(1, Ordering::Relaxed);
        let mask_path = CpuAlphaHitMask::companion_virtual_path(&asset.virtual_path);
        entries.push(PreparedPakEntry {
            guid: asset_guid_from_virtual_path(&mask_path),
            virtual_path: mask_path,
            kind: AssetKind::Unknown,
            role: PakEntryBudgetRole::HitMask,
            codec: PakCodec::Lz4Block,
            bytes: mask_bytes,
        });
    }

    Ok(entries)
}

fn load_or_bake_hit_mask(
    asset: &DiscoveredAsset,
    raw_bytes: &[u8],
    content_hash: u64,
    intermediate_dir: &Path,
    profile: TargetTextureProfile,
) -> ExportResult<Vec<u8>> {
    if let Some(cached) = read_cached_cook_bytes(intermediate_dir, profile, content_hash, "hitmask")
    {
        return Ok(cached);
    }
    let cpu = parse_texture_bytes(raw_bytes, &asset.virtual_path, ColorSpace::Srgb).map_err(
        |reason| ExportError::AssetCookFailed {
            asset: asset.virtual_path.clone(),
            reason,
        },
    )?;
    let encoded = bake_alpha_hit_mask_bytes(
        cpu.width,
        cpu.height,
        &cpu.bytes,
        DEFAULT_ALPHA_HIT_MASK_THRESHOLD,
    )
    .map_err(|reason| ExportError::AssetCookFailed {
        asset: asset.virtual_path.clone(),
        reason,
    })?;
    let _ = write_cached_cook_bytes(intermediate_dir, profile, content_hash, "hitmask", &encoded)?;
    Ok(encoded)
}

fn is_ui_atlas_manifest_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(UI_ATLAS_MANIFEST_EXTENSION))
}

const fn cook_ext_for_kind(kind: AssetKind) -> Option<&'static str> {
    match kind {
        AssetKind::Model => Some("ckmesh"),
        AssetKind::Texture => Some("cktex"),
        AssetKind::Audio => Some("ckaud"),
        AssetKind::ScriptData => Some("ckdata"),
        _ => None,
    }
}

fn encode_cooked_asset(
    asset: &DiscoveredAsset,
    raw_bytes: &[u8],
    profile: TargetTextureProfile,
) -> ExportResult<Vec<u8>> {
    match asset.kind {
        AssetKind::Texture => {
            let cpu =
                parse_texture_bytes(raw_bytes, &asset.virtual_path, ae_texture::ColorSpace::Srgb)
                    .map_err(|reason| ExportError::AssetCookFailed {
                    asset: asset.virtual_path.clone(),
                    reason,
                })?;
            let cooked = cook_texture_for_target(&cpu, profile);
            Ok(cooked.encode()?)
        }
        AssetKind::Model => {
            let parsed = parse_gltf_bytes(
                raw_bytes,
                asset.disk_path.clone(),
                &asset.virtual_path,
                asset.virtual_path.clone(),
            )
            .map_err(|reason| ExportError::AssetCookFailed {
                asset: asset.virtual_path.clone(),
                reason,
            })?;
            let cooked = parsed_model_to_cooked(&parsed);
            Ok(cooked.encode()?)
        }
        AssetKind::Audio => {
            let cooked = decode_audio_bytes_to_cooked(raw_bytes).map_err(|reason| {
                ExportError::AssetCookFailed {
                    asset: asset.virtual_path.clone(),
                    reason,
                }
            })?;
            Ok(cooked.encode()?)
        }
        AssetKind::ScriptData => {
            let parsed =
                decode_script_data_auto(raw_bytes).map_err(|err| ExportError::AssetCookFailed {
                    asset: asset.virtual_path.clone(),
                    reason: err.to_string(),
                })?;
            encode_script_data_binary(&parsed).map_err(|err| ExportError::AssetCookFailed {
                asset: asset.virtual_path.clone(),
                reason: err.to_string(),
            })
        }
        _ => Ok(raw_bytes.to_vec()),
    }
}

fn cook_texture_for_target(cpu: &CpuTextureData, profile: TargetTextureProfile) -> CookedTexture {
    let aligned_4x4 = cpu.width >= 4
        && cpu.height >= 4
        && cpu.width.is_multiple_of(4)
        && cpu.height.is_multiple_of(4);
    if profile == TargetTextureProfile::Desktop
        && aligned_4x4
        && let Some(bc7_tex) = try_cook_bc7(cpu, profile)
    {
        return bc7_tex;
    }
    if profile == TargetTextureProfile::MobileAndroid
        && aligned_4x4
        && find_astcenc_executable().is_some()
        && let Some(astc_tex) = try_cook_astc4x4(cpu, profile)
    {
        return astc_tex;
    }
    cpu_texture_to_cooked(cpu, profile)
}

fn try_cook_bc7(cpu: &CpuTextureData, profile: TargetTextureProfile) -> Option<CookedTexture> {
    let is_srgb = cpu.color_space == ColorSpace::Srgb;
    let mipmaps = if cpu.mipmaps.is_empty() {
        let blocks = encode_bc7_rgba8(cpu.width, cpu.height, &cpu.bytes).ok()?;
        vec![CookedMipLevel {
            width: cpu.width,
            height: cpu.height,
            data: AlignedBuffer::from_slice(&blocks),
        }]
    } else {
        let mut levels = Vec::with_capacity(cpu.mipmaps.len());
        for mip in &cpu.mipmaps {
            let blocks = encode_bc7_rgba8(mip.width, mip.height, &mip.bytes).ok()?;
            levels.push(CookedMipLevel {
                width: mip.width,
                height: mip.height,
                data: AlignedBuffer::from_slice(&blocks),
            });
        }
        levels
    };
    Some(CookedTexture {
        width: cpu.width,
        height: cpu.height,
        format: CookedTextureFormat::Bc7,
        profile,
        is_srgb,
        mipmaps,
    })
}

fn try_cook_astc4x4(cpu: &CpuTextureData, profile: TargetTextureProfile) -> Option<CookedTexture> {
    let is_srgb = cpu.color_space == ColorSpace::Srgb;
    let mipmaps = if cpu.mipmaps.is_empty() {
        let blocks =
            try_encode_astc4x4_via_cli(cpu.width, cpu.height, &cpu.bytes, is_srgb)?.ok()?;
        vec![CookedMipLevel {
            width: cpu.width,
            height: cpu.height,
            data: AlignedBuffer::from_slice(&blocks),
        }]
    } else {
        let mut levels = Vec::with_capacity(cpu.mipmaps.len());
        for mip in &cpu.mipmaps {
            let blocks =
                try_encode_astc4x4_via_cli(mip.width, mip.height, &mip.bytes, is_srgb)?.ok()?;
            levels.push(CookedMipLevel {
                width: mip.width,
                height: mip.height,
                data: AlignedBuffer::from_slice(&blocks),
            });
        }
        levels
    };

    Some(CookedTexture {
        width: cpu.width,
        height: cpu.height,
        format: CookedTextureFormat::Astc4x4,
        profile,
        is_srgb,
        mipmaps,
    })
}

fn parsed_model_to_cooked(parsed: &ParsedModelData) -> CookedMesh {
    let submeshes = parsed
        .submeshes
        .iter()
        .map(|s| CookedSubmesh {
            start_index: s.start_index,
            index_count: s.index_count,
            texture_index: s.texture_index.and_then(|i| u32::try_from(i).ok()),
            normal_texture_index: s.normal_texture_index.and_then(|i| u32::try_from(i).ok()),
            normal_scale: s.normal_scale,
            metallic_roughness_texture_index: s
                .metallic_roughness_texture_index
                .and_then(|i| u32::try_from(i).ok()),
            occlusion_texture_index: s
                .occlusion_texture_index
                .and_then(|i| u32::try_from(i).ok()),
            occlusion_strength: s.occlusion_strength,
            emissive_texture_index: s.emissive_texture_index.and_then(|i| u32::try_from(i).ok()),
            emissive_factor: s.emissive_factor,
            base_color: s.base_color,
            alpha_mode: match s.alpha_mode {
                SubmeshAlphaMode::Opaque => CookedAlphaMode::Opaque,
                SubmeshAlphaMode::Mask => CookedAlphaMode::Mask,
                SubmeshAlphaMode::Blend => CookedAlphaMode::Blend,
            },
            alpha_cutoff: s.alpha_cutoff,
            metallic_factor: s.metallic_factor,
            roughness_factor: s.roughness_factor,
            reflectance: s.reflectance,
            double_sided: s.double_sided,
            uv_scale: s.uv_scale,
            uv1_mask: s.uv1_mask,
        })
        .collect();

    CookedMesh {
        min: parsed.min,
        max: parsed.max,
        vertex_stride: std::mem::size_of::<Vertex>() as u32,
        vertex_count: parsed.all_vertices.len() as u32,
        index_count: parsed.all_indices.len() as u32,
        submeshes,
        vertices: AlignedBuffer::from_slice(bytemuck::cast_slice(&parsed.all_vertices)),
        indices: AlignedBuffer::from_slice(bytemuck::cast_slice(&parsed.all_indices)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_world::{
        CookedTexture, EntityRecord, GuidGenerator, SCENE_ASSET_BINDING_TYPE, SceneAssetBinding,
        WorldDocument, open_pak_file,
    };

    #[test]
    fn test_cook_and_pack_project_caches_in_intermediate_and_builds_aligned_pak() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("ae_export_cook_{nanos}"));
        let layout = ProjectWorkspaceLayout::new(&root);
        layout.ensure_directories().expect("ensure dirs");

        std::fs::write(
            root.join("aeon_project.json"),
            br#"{"name":"CookTest","entry_scene":"Worlds/MainWorld/world.aeworld","is_2d":false}"#,
        )
        .expect("write project json");

        // Build a valid 2x2 RGBA PNG via image crate (re-exported through ae_texture or raw PNG)
        let tex_rel = "Content/textures/test.png";
        let tex_path = root.join(tex_rel);
        std::fs::create_dir_all(tex_path.parent().expect("parent")).expect("mkdir");
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]));
        img.save(&tex_path).expect("save png");

        let mut ids = GuidGenerator::from_seed(77);
        let mut doc = WorldDocument::new(ids.next_entity_guid(), false, 128.0);
        let mut ent = EntityRecord::new(ids.next_entity_guid(), None);
        ent.components.push(
            ae_world::ComponentRecord::from_value(
                SCENE_ASSET_BINDING_TYPE,
                1,
                &SceneAssetBinding {
                    model_path: None,
                    sprite_path: Some(tex_rel.to_string()),
                    line_texture_path: None,
                    line_uv1_texture_path: None,
                    line_shader_path: None,
                    lod_group: None,
                },
            )
            .expect("binding"),
        );
        doc.insert_entity_at([0.0, 0.0, 0.0], ent);
        doc.save_partitioned_dir(&layout.worlds_dir().join("MainWorld"), None)
            .expect("save world");

        let graph = crate::collect_project_dependencies(&root, &[]).expect("collect deps");
        let pak_path = root.join("dist/game.aepak");

        let summary_1 = cook_and_pack_project(
            &graph,
            &pak_path,
            TargetTextureProfile::Desktop,
            CookCompressionProfile::FastLz4,
            None,
            &mut |_, _| {},
        )
        .expect("first cook");
        assert_eq!(summary_1.cooked_fresh, 1);
        assert_eq!(summary_1.cache_hits, 0);
        assert!(pak_path.is_file());

        // Second run must hit Intermediate/desktop/ cache cleanly
        let summary_2 = cook_and_pack_project(
            &graph,
            &pak_path,
            TargetTextureProfile::Desktop,
            CookCompressionProfile::FastLz4,
            None,
            &mut |_, _| {},
        )
        .expect("second cook");
        assert_eq!(summary_2.cooked_fresh, 0);
        assert_eq!(summary_2.cache_hits, 1);

        let mut reader = open_pak_file(&pak_path).expect("open game.aepak");
        let tex_bytes = reader.read_asset_by_path(tex_rel).expect("read cooked tex");
        let decoded = CookedTexture::decode(&tex_bytes).expect("decode cooked tex");
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);

        let aligned_cpu = CpuTextureData::new(
            4,
            4,
            vec![128u8; 4 * 4 * 4],
            ColorSpace::Srgb,
            "aligned_4x4",
        );
        let bc7_cooked = cook_texture_for_target(&aligned_cpu, TargetTextureProfile::Desktop);
        assert_eq!(bc7_cooked.format, CookedTextureFormat::Bc7);
        assert_eq!(bc7_cooked.mipmaps[0].data.as_bytes().len(), 16);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_cook_and_pack_project_bakes_font_subset_and_static_ui_atlas() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("ae_export_ui_bake_{nanos}"));
        let layout = ProjectWorkspaceLayout::new(&root);
        layout.ensure_directories().expect("ensure dirs");

        std::fs::write(
            root.join("aeon_project.json"),
            br#"{"name":"UiBakeTest","entry_scene":"Worlds/MainWorld/world.aeworld","is_2d":true}"#,
        )
        .expect("write project json");

        let ui_dir = layout.content_dir().join("ui");
        std::fs::create_dir_all(&ui_dir).expect("mkdir ui");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 255, 0, 255]))
            .save(ui_dir.join("icon_ok.png"))
            .expect("save icon ok");
        image::RgbaImage::from_pixel(12, 12, image::Rgba([255, 255, 0, 255]))
            .save(ui_dir.join("icon_warn.png"))
            .expect("save icon warn");
        std::fs::write(
            ui_dir.join("tr.aeuiloc"),
            r#"{"locale":"tr-TR","entries":{"btn.play":"Başla","btn.quit":"Çıkış"}}"#,
        )
        .expect("write aeuiloc");

        let mut ids = GuidGenerator::from_seed(91);
        let doc = WorldDocument::new(ids.next_entity_guid(), true, 128.0);
        doc.save_partitioned_dir(&layout.worlds_dir().join("MainWorld"), None)
            .expect("save world");

        let graph = crate::collect_project_dependencies(&root, &[]).expect("collect deps");
        let pak_path = root.join("dist/game.aepak");
        let summary = cook_and_pack_project(
            &graph,
            &pak_path,
            TargetTextureProfile::Desktop,
            CookCompressionProfile::FastLz4,
            None,
            &mut |_, _| {},
        )
        .expect("cook ui bake");

        assert_eq!(summary.ui_atlas_sprites, 2);
        assert!(summary.font_subset_glyphs >= 95);

        let mut reader = open_pak_file(&pak_path).expect("open pak");
        let subset_bytes = reader
            .read_asset_by_path(crate::ui_bake::BAKED_FONT_SUBSET_VIRTUAL_PATH)
            .expect("read baked font subset");
        let subset: crate::ui_bake::BakedFontSubsetArtifact =
            serde_json::from_slice(&subset_bytes).expect("parse subset json");
        assert!(subset.codepoints.contains(&('ş' as u32)));
        assert!(subset.codepoints.contains(&('Ç' as u32)));

        let manifest_bytes = reader
            .read_asset_by_path(crate::ui_bake::BAKED_STATIC_ATLAS_MANIFEST_PATH)
            .expect("read baked atlas manifest");
        let manifest = UiAtlasManifest::from_json_str(
            std::str::from_utf8(&manifest_bytes).expect("utf8 manifest"),
        )
        .expect("valid manifest");
        assert_eq!(manifest.regions.len(), 2);
        let bc7_bytes = reader
            .read_asset_by_path(crate::ui_bake::BAKED_STATIC_ATLAS_BC7_PATH)
            .expect("read desktop BC7 static UI atlas");
        assert!(!bc7_bytes.is_empty());
        assert_eq!(bc7_bytes.len() % 16, 0);

        let _ = std::fs::remove_dir_all(&root);
    }
}
