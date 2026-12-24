// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Automatic offline UI atlas packing and Unicode font-subset generation invoked during
//! `ae_export` project cooking.

use crate::budget::PakEntryBudgetRole;
use crate::dependency_graph::DiscoveredAsset;
use crate::error::{ExportError, ExportResult};
use ae_texture::{ColorSpace, parse_texture_bytes};
use ae_ui_core::UI_ATLAS_MANIFEST_EXTENSION;
use ae_ui_core::bake::{UiAtlasInput, collect_font_subset_from_texts, pack_static_ui_atlas};
use ae_world::{AssetKind, PakCodec, asset_guid_from_virtual_path};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Cursor;

/// Maximum sprite edge eligible for automatic static UI atlas packing during export.
pub const MAX_AUTO_ATLAS_SPRITE_DIM: u32 = 256;
/// Maximum packed atlas dimension emitted automatically during export.
pub const AUTO_ATLAS_MAX_DIM: u32 = 2048;
/// Texel gutter padding between adjacent packed UI atlas sprites.
pub const AUTO_ATLAS_PADDING: u32 = 2;
/// Virtual archive path for the automatically generated Unicode font-subset report.
pub const BAKED_FONT_SUBSET_VIRTUAL_PATH: &str = "Content/ui/baked_font_subset.json";
/// Virtual archive path for the automatically packed static UI sprite atlas PNG.
pub const BAKED_STATIC_ATLAS_PNG_PATH: &str = "Content/ui/static_ui_atlas.png";
/// Virtual archive path for the automatically generated static UI atlas manifest.
pub const BAKED_STATIC_ATLAS_MANIFEST_PATH: &str = "Content/ui/static_ui_atlas.uiatlas";

/// Serialized package entry produced by automatic offline UI baking.
pub(crate) struct BakedUiEntry {
    pub(crate) virtual_path: String,
    pub(crate) kind: AssetKind,
    pub(crate) role: PakEntryBudgetRole,
    pub(crate) codec: PakCodec,
    pub(crate) bytes: Vec<u8>,
}

/// Summary written to [`BAKED_FONT_SUBSET_VIRTUAL_PATH`] inside `game.aepak`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BakedFontSubsetArtifact {
    /// Total unique non-control Unicode codepoints extracted from `.aeuiloc` tables.
    pub glyph_count: usize,
    /// Compact Unicode range specification (`U+0020-007E,...`).
    pub unicode_ranges: String,
    /// Sorted unique Unicode scalar codepoints.
    pub codepoints: Vec<u32>,
}

#[derive(Debug, Deserialize)]
struct LocaleEntriesDoc {
    #[serde(default)]
    entries: BTreeMap<String, String>,
}

/// Scans `.aeuiloc` assets discovered in `assets` and emits [`BAKED_FONT_SUBSET_VIRTUAL_PATH`]
/// plus real binary subsetted `.ttf`/`.otf` font entries when font assets are present.
pub(crate) fn bake_font_subset_from_assets(
    assets: &[DiscoveredAsset],
    codec: PakCodec,
) -> ExportResult<Option<(Vec<BakedUiEntry>, usize)>> {
    let mut texts = Vec::new();
    let mut found_locale = false;
    for asset in assets {
        let is_loc = asset
            .disk_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("aeuiloc"));
        if !is_loc {
            continue;
        }
        let raw = std::fs::read_to_string(&asset.disk_path)?;
        let parsed: LocaleEntriesDoc =
            serde_json::from_str(&raw).map_err(|err| ExportError::AssetCookFailed {
                asset: asset.virtual_path.clone(),
                reason: format!("Invalid .aeuiloc JSON during font subset bake: {err}"),
            })?;
        found_locale = true;
        texts.extend(parsed.entries.into_values());
    }
    if !found_locale {
        return Ok(None);
    }

    let spec = collect_font_subset_from_texts(texts.iter().map(String::as_str), true);
    let glyph_count = spec.glyph_count();
    let artifact = BakedFontSubsetArtifact {
        glyph_count,
        unicode_ranges: spec.encode_unicode_ranges(),
        codepoints: spec.codepoints.clone(),
    };
    let bytes =
        serde_json::to_vec_pretty(&artifact).map_err(|err| ExportError::AssetCookFailed {
            asset: BAKED_FONT_SUBSET_VIRTUAL_PATH.to_owned(),
            reason: err.to_string(),
        })?;
    let mut out = vec![BakedUiEntry {
        virtual_path: BAKED_FONT_SUBSET_VIRTUAL_PATH.to_owned(),
        kind: AssetKind::Unknown,
        role: PakEntryBudgetRole::Standard,
        codec,
        bytes,
    }];
    for asset in assets {
        let Some(ext) = asset.disk_path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !(ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")) {
            continue;
        }
        let raw_font = std::fs::read(&asset.disk_path)?;
        let subset_bytes = crate::ui_font_subset::subset_font_bytes(&raw_font, &spec.codepoints)
            .map_err(|reason| ExportError::AssetCookFailed {
                asset: asset.virtual_path.clone(),
                reason,
            })?;
        let stem = asset
            .disk_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("font");
        out.push(BakedUiEntry {
            virtual_path: format!("Content/ui/fonts/{stem}.subset.{ext}"),
            kind: AssetKind::Unknown,
            role: PakEntryBudgetRole::Standard,
            codec,
            bytes: subset_bytes,
        });
    }
    Ok(Some((out, glyph_count)))
}

/// Packs eligible small UI PNGs (`<= 256x256` under `Content/ui/` or `Content/UI/`) into a
/// static shelf atlas plus validated `.uiatlas` manifest.
pub(crate) fn bake_static_ui_atlas_from_assets(
    assets: &[DiscoveredAsset],
    codec: PakCodec,
) -> ExportResult<Option<(Vec<BakedUiEntry>, usize)>> {
    let mut inputs = Vec::new();
    for asset in assets {
        if asset.kind != AssetKind::Texture || !is_ui_atlas_candidate(&asset.virtual_path) {
            continue;
        }
        let raw = std::fs::read(&asset.disk_path)?;
        let Ok(cpu) = parse_texture_bytes(&raw, &asset.virtual_path, ColorSpace::Srgb) else {
            continue;
        };
        if cpu.width == 0
            || cpu.height == 0
            || cpu.width > MAX_AUTO_ATLAS_SPRITE_DIM
            || cpu.height > MAX_AUTO_ATLAS_SPRITE_DIM
        {
            continue;
        }
        inputs.push(UiAtlasInput {
            id: asset.virtual_path.clone(),
            width: cpu.width,
            height: cpu.height,
            rgba: cpu.bytes,
        });
    }
    if inputs.is_empty() {
        return Ok(None);
    }

    let sprite_count = inputs.len();
    let packed = pack_static_ui_atlas(&inputs, AUTO_ATLAS_MAX_DIM, AUTO_ATLAS_PADDING).map_err(
        |reason| ExportError::AssetCookFailed {
            asset: BAKED_STATIC_ATLAS_MANIFEST_PATH.to_owned(),
            reason,
        },
    )?;

    let mut png_bytes = Vec::new();
    let img =
        image::RgbaImage::from_raw(packed.manifest.width, packed.manifest.height, packed.rgba)
            .ok_or_else(|| ExportError::AssetCookFailed {
                asset: BAKED_STATIC_ATLAS_PNG_PATH.to_owned(),
                reason: "Packed atlas pixel buffer size mismatch".to_owned(),
            })?;
    img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .map_err(|err| ExportError::AssetCookFailed {
            asset: BAKED_STATIC_ATLAS_PNG_PATH.to_owned(),
            reason: err.to_string(),
        })?;
    let manifest_json =
        packed
            .manifest
            .to_pretty_json()
            .map_err(|reason| ExportError::AssetCookFailed {
                asset: BAKED_STATIC_ATLAS_MANIFEST_PATH.to_owned(),
                reason,
            })?;

    debug_assert!(BAKED_STATIC_ATLAS_MANIFEST_PATH.ends_with(UI_ATLAS_MANIFEST_EXTENSION));
    let _ = asset_guid_from_virtual_path(BAKED_STATIC_ATLAS_MANIFEST_PATH);
    Ok(Some((
        vec![
            BakedUiEntry {
                virtual_path: BAKED_STATIC_ATLAS_PNG_PATH.to_owned(),
                kind: AssetKind::Texture,
                role: PakEntryBudgetRole::UiAtlas,
                codec: PakCodec::Raw,
                bytes: png_bytes,
            },
            BakedUiEntry {
                virtual_path: BAKED_STATIC_ATLAS_MANIFEST_PATH.to_owned(),
                kind: AssetKind::Unknown,
                role: PakEntryBudgetRole::UiAtlas,
                codec,
                bytes: manifest_json.into_bytes(),
            },
        ],
        sprite_count,
    )))
}

fn is_ui_atlas_candidate(virtual_path: &str) -> bool {
    let lower = virtual_path.to_ascii_lowercase().replace('\\', "/");
    (lower.starts_with("content/ui/") || lower.contains("/ui/"))
        && !lower.ends_with("static_ui_atlas.png")
}
