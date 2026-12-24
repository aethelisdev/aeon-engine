// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Automatic offline UI atlas packing and Unicode font-subset generation invoked during
//! `ae_export` project cooking.

use crate::budget::PakEntryBudgetRole;
use crate::dependency_graph::DiscoveredAsset;
use crate::error::{ExportError, ExportResult};
use ae_texture::{ColorSpace, encode_bc7_rgba8, parse_texture_bytes, try_encode_astc4x4_via_cli};
use ae_ui_core::UI_ATLAS_MANIFEST_EXTENSION;
use ae_ui_core::bake::{UiAtlasInput, collect_font_subset_from_texts, pack_static_ui_atlas};
use ae_world::{AssetKind, PakCodec, TargetTextureProfile, asset_guid_from_virtual_path};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

/// Maximum sprite edge eligible for automatic static UI atlas packing during export.
pub const MAX_AUTO_ATLAS_SPRITE_DIM: u32 = 256;
/// Maximum packed atlas dimension emitted automatically during export.
pub const AUTO_ATLAS_MAX_DIM: u32 = 2048;
/// Texel gutter padding between adjacent packed UI atlas sprites.
pub const AUTO_ATLAS_PADDING: u32 = 2;
/// Virtual archive path for the automatically generated Unicode font-subset report.
pub const BAKED_FONT_SUBSET_VIRTUAL_PATH: &str = "Content/ui/baked_font_subset.json";
/// Virtual archive path for the automatically packed static UI sprite atlas PNG fallback.
pub const BAKED_STATIC_ATLAS_PNG_PATH: &str = "Content/ui/static_ui_atlas.png";
/// Virtual archive path for the desktop BC7-encoded static UI sprite atlas.
pub const BAKED_STATIC_ATLAS_BC7_PATH: &str = "Content/ui/static_ui_atlas.bc7";
/// Virtual archive path for the mobile ASTC 4x4 static UI sprite atlas (`astcenc`).
pub const BAKED_STATIC_ATLAS_ASTC_PATH: &str = "Content/ui/static_ui_atlas.astc";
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
    let referenced_fonts = collect_ui_referenced_font_tokens(assets);
    for asset in assets {
        let Some(ext) = asset.disk_path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !(ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")) {
            continue;
        }
        if !should_subset_font_asset(asset, &referenced_fonts) {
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

fn collect_ui_referenced_font_tokens(assets: &[DiscoveredAsset]) -> BTreeSet<String> {
    let mut tokens = BTreeSet::new();
    for asset in assets {
        let is_ui_doc = asset
            .disk_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "aeuitheme" | "aeuistyle" | "aeuitree" | "aeuitemplate" | "aeuiloc"
                )
            });
        if !is_ui_doc {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&asset.disk_path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        extract_font_refs_from_json(&json, &mut tokens);
    }
    tokens
}

fn extract_font_refs_from_json(value: &serde_json::Value, out: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::String(s) => {
            let norm = s.trim().to_ascii_lowercase().replace('\\', "/");
            if norm.ends_with(".ttf") || norm.ends_with(".otf") {
                out.insert(norm.clone());
                if let Some(leaf) = norm.rsplit('/').next() {
                    out.insert(leaf.to_owned());
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                extract_font_refs_from_json(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                extract_font_refs_from_json(v, out);
            }
        }
        _ => {}
    }
}

fn should_subset_font_asset(asset: &DiscoveredAsset, referenced: &BTreeSet<String>) -> bool {
    let virt_lower = asset.virtual_path.to_ascii_lowercase().replace('\\', "/");
    if !referenced.is_empty() {
        let leaf = virt_lower.rsplit('/').next().unwrap_or(&virt_lower);
        return referenced.contains(&virt_lower) || referenced.contains(leaf);
    }
    virt_lower.starts_with("content/ui/") || virt_lower.contains("/ui/")
}

/// Packs eligible small UI PNGs (`<= 256x256` under `Content/ui/` or `Content/UI/`) into a
/// static shelf atlas encoded as `BC7` (`Desktop`) or `ASTC` (`MobileAndroid`, falling back to
/// PNG with an explicit warning when `astcenc` is unavailable), plus a validated `.uiatlas` manifest.
pub(crate) fn bake_static_ui_atlas_from_assets(
    assets: &[DiscoveredAsset],
    codec: PakCodec,
    profile: TargetTextureProfile,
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

    let (atlas_path, atlas_bytes) = encode_packed_atlas_for_profile(
        packed.manifest.width,
        packed.manifest.height,
        &packed.rgba,
        profile,
    )?;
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
                virtual_path: atlas_path.to_owned(),
                kind: AssetKind::Texture,
                role: PakEntryBudgetRole::UiAtlas,
                codec: PakCodec::Raw,
                bytes: atlas_bytes,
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

fn encode_packed_atlas_for_profile(
    width: u32,
    height: u32,
    rgba: &[u8],
    profile: TargetTextureProfile,
) -> ExportResult<(&'static str, Vec<u8>)> {
    match profile {
        TargetTextureProfile::Desktop => {
            if let Ok(bc7) = encode_bc7_rgba8(width, height, rgba) {
                return Ok((BAKED_STATIC_ATLAS_BC7_PATH, bc7));
            }
            log::warn!("BC7 atlas encoding failed; falling back to PNG for static UI atlas");
        }
        TargetTextureProfile::MobileAndroid => {
            match try_encode_astc4x4_via_cli(width, height, rgba, true) {
                Some(Ok(astc)) => return Ok((BAKED_STATIC_ATLAS_ASTC_PATH, astc)),
                Some(Err(err)) => {
                    log::warn!("astcenc failed ({err}); falling back to PNG for static UI atlas");
                }
                None => {
                    log::warn!(
                        "astcenc executable not found on host; falling back to PNG for static UI atlas"
                    );
                }
            }
        }
    }
    let mut png_bytes = Vec::new();
    let img = image::RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or_else(|| {
        ExportError::AssetCookFailed {
            asset: BAKED_STATIC_ATLAS_PNG_PATH.to_owned(),
            reason: "Packed atlas pixel buffer size mismatch".to_owned(),
        }
    })?;
    img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .map_err(|err| ExportError::AssetCookFailed {
            asset: BAKED_STATIC_ATLAS_PNG_PATH.to_owned(),
            reason: err.to_string(),
        })?;
    Ok((BAKED_STATIC_ATLAS_PNG_PATH, png_bytes))
}

fn is_ui_atlas_candidate(virtual_path: &str) -> bool {
    let lower = virtual_path.to_ascii_lowercase().replace('\\', "/");
    (lower.starts_with("content/ui/") || lower.contains("/ui/"))
        && !lower.ends_with("static_ui_atlas.png")
        && !lower.ends_with("static_ui_atlas.bc7")
        && !lower.ends_with("static_ui_atlas.astc")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_world::AssetGuid;

    #[test]
    fn selective_font_subsetting_filters_to_ui_referenced_fonts() {
        let dir = std::env::temp_dir().join("aeon_selective_font_subset_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let font_bytes: &[u8] =
            include_bytes!("../../irisui/irisui-text/assets/fonts/NotoSans-Regular.ttf");
        let ui_font = dir.join("HudFont.ttf");
        let unused_font = dir.join("UnusedWorldFont.ttf");
        std::fs::write(&ui_font, font_bytes).expect("write ui font");
        std::fs::write(&unused_font, font_bytes).expect("write unused font");
        let loc_path = dir.join("en.aeuiloc");
        std::fs::write(&loc_path, r#"{"entries":{"title":"Merhaba"}}"#).expect("write loc");
        let theme_path = dir.join("main.aeuitheme");
        std::fs::write(&theme_path, r#"{"font_path":"Content/fonts/HudFont.ttf"}"#)
            .expect("write theme");

        let assets = vec![
            DiscoveredAsset {
                virtual_path: "Content/ui/en.aeuiloc".to_owned(),
                disk_path: loc_path,
                kind: AssetKind::Unknown,
                guid: AssetGuid(1),
                generate_alpha_hit_mask: false,
            },
            DiscoveredAsset {
                virtual_path: "Content/ui/main.aeuitheme".to_owned(),
                disk_path: theme_path,
                kind: AssetKind::Unknown,
                guid: AssetGuid(2),
                generate_alpha_hit_mask: false,
            },
            DiscoveredAsset {
                virtual_path: "Content/fonts/HudFont.ttf".to_owned(),
                disk_path: ui_font,
                kind: AssetKind::Unknown,
                guid: AssetGuid(3),
                generate_alpha_hit_mask: false,
            },
            DiscoveredAsset {
                virtual_path: "Content/fonts/UnusedWorldFont.ttf".to_owned(),
                disk_path: unused_font,
                kind: AssetKind::Unknown,
                guid: AssetGuid(4),
                generate_alpha_hit_mask: false,
            },
        ];

        let (entries, _) = bake_font_subset_from_assets(&assets, PakCodec::Raw)
            .expect("bake ok")
            .expect("some entries");
        let paths: Vec<&str> = entries.iter().map(|e| e.virtual_path.as_str()).collect();
        assert!(paths.contains(&"Content/ui/fonts/HudFont.subset.ttf"));
        assert!(!paths.iter().any(|p| p.contains("UnusedWorldFont")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn desktop_atlas_bake_emits_bc7_and_mobile_falls_back_cleanly() {
        let dir = std::env::temp_dir().join("aeon_ui_atlas_bc7_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let png_path = dir.join("btn.png");
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([40, 120, 200, 255]));
        img.save(&png_path).expect("save png");
        let assets = vec![DiscoveredAsset {
            virtual_path: "Content/ui/btn.png".to_owned(),
            disk_path: png_path,
            kind: AssetKind::Texture,
            guid: AssetGuid(10),
            generate_alpha_hit_mask: false,
        }];

        let (desktop_entries, count) =
            bake_static_ui_atlas_from_assets(&assets, PakCodec::Raw, TargetTextureProfile::Desktop)
                .expect("desktop bake")
                .expect("atlas emitted");
        assert_eq!(count, 1);
        let bc7_entry = desktop_entries
            .iter()
            .find(|e| e.virtual_path == BAKED_STATIC_ATLAS_BC7_PATH)
            .expect("bc7 atlas");
        assert!(!bc7_entry.bytes.is_empty());
        assert_eq!(bc7_entry.bytes.len() % 16, 0);

        let (mobile_entries, _) = bake_static_ui_atlas_from_assets(
            &assets,
            PakCodec::Raw,
            TargetTextureProfile::MobileAndroid,
        )
        .expect("mobile bake")
        .expect("mobile atlas emitted");
        let mobile_has_valid_output = mobile_entries.iter().any(|e| {
            e.virtual_path == BAKED_STATIC_ATLAS_ASTC_PATH
                || e.virtual_path == BAKED_STATIC_ATLAS_PNG_PATH
        });
        assert!(mobile_has_valid_output);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
