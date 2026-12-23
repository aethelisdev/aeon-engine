// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offline UI asset baking helpers: deterministic static RGBA8 sprite-atlas shelf packing,
//! Unicode font-subset codepoint extraction, and opt-in 1-bit CPU alpha hit-mask encoding.
//!
//! Zero GPU calls or runtime readbacks are performed here; all outputs serialize cleanly into
//! `.aepak` archives during `ae_export` cooking and load directly on CPU at runtime.

use ae_ui_core::alpha_mask::CpuAlphaHitMask;
use ae_ui_reactive::localization::UiLocaleAsset;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;

/// Raw RGBA8 UI sprite input fed into [`pack_static_ui_atlas`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiAtlasInput {
    /// Unique identifier for referencing this region inside [`UiAtlasManifest`].
    pub id: String,
    /// Sprite width in pixels (must be non-zero).
    pub width: u32,
    /// Sprite height in pixels (must be non-zero).
    pub height: u32,
    /// Tightly packed row-major `RGBA8` pixels (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// Packed pixel rectangle and normalized UV bounds for one sprite inside a static UI atlas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiAtlasRegion {
    /// Unique identifier matching [`UiAtlasInput::id`].
    pub id: String,
    /// Left pixel offset inside the atlas sheet.
    pub x: u32,
    /// Top pixel offset inside the atlas sheet.
    pub y: u32,
    /// Region width in pixels.
    pub width: u32,
    /// Region height in pixels.
    pub height: u32,
    /// Normalized `(u_min, v_min)` texture coordinates.
    pub uv_min: [f32; 2],
    /// Normalized `(u_max, v_max)` texture coordinates.
    pub uv_max: [f32; 2],
}

/// Pixel-free JSON manifest describing regions inside a cooked static UI atlas texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiAtlasManifest {
    /// Atlas sheet width in pixels.
    pub width: u32,
    /// Atlas sheet height in pixels.
    pub height: u32,
    /// Deterministically ordered sprite region records.
    pub regions: Vec<UiAtlasRegion>,
}

impl UiAtlasManifest {
    /// Looks up a region descriptor by identifier.
    #[must_use]
    pub fn find_region(&self, id: &str) -> Option<&UiAtlasRegion> {
        self.regions.iter().find(|r| r.id == id)
    }

    /// Serializes this atlas manifest into pretty JSON.
    pub fn to_pretty_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|err| err.to_string())
    }

    /// Parses a JSON payload back into a [`UiAtlasManifest`].
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let parsed: Self = serde_json::from_str(raw).map_err(|err| err.to_string())?;
        if parsed.width == 0 || parsed.height == 0 {
            return Err("UI atlas manifest dimensions must be non-zero".to_string());
        }
        Ok(parsed)
    }
}

/// Result of [`pack_static_ui_atlas`]: combined `RGBA8` pixels plus [`UiAtlasManifest`].
#[derive(Debug, Clone, PartialEq)]
pub struct PackedUiAtlas {
    /// Packed `RGBA8` sheet pixel buffer (`manifest.width * manifest.height * 4` bytes).
    pub rgba: Vec<u8>,
    /// Region metadata matching the packed buffer.
    pub manifest: UiAtlasManifest,
}

/// Packs raw `RGBA8` UI sprites into a deterministic power-of-two shelf atlas with optional
/// texel `padding` between adjacent sprites.
///
/// # Errors
/// Returns an error if `inputs` is empty, `max_dim == 0`, any sprite has zero dimensions,
/// empty/duplicate IDs, mismatched pixel buffer length, or exceeds `max_dim`.
pub fn pack_static_ui_atlas(
    inputs: &[UiAtlasInput],
    max_dim: u32,
    padding: u32,
) -> Result<PackedUiAtlas, String> {
    if inputs.is_empty() {
        return Err("Cannot pack an empty UI atlas".to_string());
    }
    if max_dim == 0 {
        return Err("Atlas max_dim must be non-zero".to_string());
    }

    let mut seen_ids = HashSet::with_capacity(inputs.len());
    for item in inputs {
        validate_atlas_input(item, max_dim, &mut seen_ids)?;
    }

    let mut order: Vec<usize> = (0..inputs.len()).collect();
    order.sort_by_key(|&idx| (Reverse(inputs[idx].height), inputs[idx].id.as_str()));

    let mut atlas_dim = 16u32.min(max_dim).max(1);
    let placements = loop {
        if let Some(placed) = try_shelf_pack(inputs, &order, atlas_dim, padding) {
            break placed;
        }
        if atlas_dim >= max_dim {
            return Err(format!(
                "UI sprites exceed maximum atlas dimension {max_dim}x{max_dim}"
            ));
        }
        atlas_dim = atlas_dim.saturating_mul(2).min(max_dim);
    };

    let atlas_bytes = (atlas_dim as usize)
        .checked_mul(atlas_dim as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Atlas RGBA buffer size overflow".to_string())?;
    let mut rgba = vec![0u8; atlas_bytes];
    let inv_dim = 1.0 / atlas_dim as f32;
    let mut regions = Vec::with_capacity(inputs.len());

    for (idx, x, y) in placements {
        let item = &inputs[idx];
        blit_rgba_region(&mut rgba, atlas_dim, item, x, y);
        regions.push(UiAtlasRegion {
            id: item.id.clone(),
            x,
            y,
            width: item.width,
            height: item.height,
            uv_min: [x as f32 * inv_dim, y as f32 * inv_dim],
            uv_max: [
                (x + item.width) as f32 * inv_dim,
                (y + item.height) as f32 * inv_dim,
            ],
        });
    }
    regions.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(PackedUiAtlas {
        rgba,
        manifest: UiAtlasManifest {
            width: atlas_dim,
            height: atlas_dim,
            regions,
        },
    })
}

fn validate_atlas_input<'a>(
    item: &'a UiAtlasInput,
    max_dim: u32,
    seen_ids: &mut HashSet<&'a str>,
) -> Result<(), String> {
    if item.id.trim().is_empty() {
        return Err("UI atlas sprite id cannot be empty".to_string());
    }
    if !seen_ids.insert(item.id.as_str()) {
        return Err(format!("Duplicate UI atlas sprite id '{}'", item.id));
    }
    if item.width == 0 || item.height == 0 {
        return Err(format!("UI atlas sprite '{}' has zero dimension", item.id));
    }
    if item.width > max_dim || item.height > max_dim {
        return Err(format!(
            "UI atlas sprite '{}' ({}x{}) exceeds max_dim {max_dim}",
            item.id, item.width, item.height
        ));
    }
    let expected = (item.width as usize)
        .checked_mul(item.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| format!("Pixel buffer overflow for sprite '{}'", item.id))?;
    if item.rgba.len() != expected {
        return Err(format!(
            "UI atlas sprite '{}' buffer length {} does not match expected {expected}",
            item.id,
            item.rgba.len()
        ));
    }
    Ok(())
}

fn try_shelf_pack(
    inputs: &[UiAtlasInput],
    order: &[usize],
    dim: u32,
    padding: u32,
) -> Option<Vec<(usize, u32, u32)>> {
    let mut cursor_x = padding;
    let mut cursor_y = padding;
    let mut shelf_h = 0u32;
    let mut placed = Vec::with_capacity(order.len());

    for &idx in order {
        let item = &inputs[idx];
        let needed_w = item.width.checked_add(padding)?;
        let needed_h = item.height.checked_add(padding)?;
        if cursor_x.checked_add(needed_w)? > dim {
            cursor_x = padding;
            cursor_y = cursor_y.checked_add(shelf_h)?.checked_add(padding)?;
            shelf_h = 0;
        }
        if cursor_x.checked_add(needed_w)? > dim || cursor_y.checked_add(needed_h)? > dim {
            return None;
        }
        placed.push((idx, cursor_x, cursor_y));
        cursor_x = cursor_x.checked_add(needed_w)?;
        shelf_h = shelf_h.max(item.height);
    }
    Some(placed)
}

fn blit_rgba_region(dst: &mut [u8], dst_w: u32, src: &UiAtlasInput, ox: u32, oy: u32) {
    let row_bytes = (src.width as usize) * 4;
    let dst_stride = (dst_w as usize) * 4;
    for row in 0..src.height {
        let src_start = (row as usize) * row_bytes;
        let dst_start = ((oy + row) as usize) * dst_stride + (ox as usize) * 4;
        dst[dst_start..dst_start + row_bytes]
            .copy_from_slice(&src.rgba[src_start..src_start + row_bytes]);
    }
}

/// Deterministic sorted set of Unicode scalar values collected for offline font subsetting.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FontSubsetSpec {
    /// Sorted, deduplicated Unicode scalar codepoints required by baked UI text.
    pub codepoints: Vec<u32>,
}

impl FontSubsetSpec {
    /// Returns the number of unique glyphs in this subset specification.
    #[must_use]
    pub const fn glyph_count(&self) -> usize {
        self.codepoints.len()
    }

    /// Formats the subset into standard compact Unicode range notation
    /// (e.g. `"U+0020-007E,U+00C7,U+011E-011F"`).
    #[must_use]
    pub fn encode_unicode_ranges(&self) -> String {
        let mut out = String::new();
        let mut iter = self.codepoints.iter().copied();
        let Some(mut start) = iter.next() else {
            return out;
        };
        let mut end = start;
        for cp in iter {
            if cp == end.saturating_add(1) {
                end = cp;
            } else {
                push_unicode_range(&mut out, start, end);
                start = cp;
                end = cp;
            }
        }
        push_unicode_range(&mut out, start, end);
        out
    }
}

fn push_unicode_range(out: &mut String, start: u32, end: u32) {
    if !out.is_empty() {
        out.push(',');
    }
    if start == end {
        let _ = write!(out, "U+{start:04X}");
    } else {
        let _ = write!(out, "U+{start:04X}-{end:04X}");
    }
}

/// Collects sorted, deduplicated non-control Unicode codepoints across `texts`.
///
/// When `always_include_ascii` is `true`, printable ASCII (`U+0020..=U+007E`) is guaranteed in
/// the output subset for safe runtime fallback rendering.
#[must_use]
pub fn collect_font_subset_from_texts<'a>(
    texts: impl IntoIterator<Item = &'a str>,
    always_include_ascii: bool,
) -> FontSubsetSpec {
    let mut set = BTreeSet::new();
    if always_include_ascii {
        for cp in 0x20u32..=0x7Eu32 {
            set.insert(cp);
        }
    }
    for text in texts {
        for ch in text.chars() {
            if !ch.is_control() {
                set.insert(ch as u32);
            }
        }
    }
    FontSubsetSpec {
        codepoints: set.into_iter().collect(),
    }
}

/// Extracts a deterministic [`FontSubsetSpec`] spanning all translation values in `locales`.
#[must_use]
pub fn collect_font_subset_from_locales(
    locales: &[&UiLocaleAsset],
    always_include_ascii: bool,
) -> FontSubsetSpec {
    collect_font_subset_from_texts(
        locales
            .iter()
            .flat_map(|loc| loc.entries.values().map(String::as_str)),
        always_include_ascii,
    )
}

/// Encodes a CPU `RGBA8` image into the compact offline `.hitmask` binary format shared with
/// `ae_export` (reusing [`CpuAlphaHitMask`] with zero GPU readbacks).
pub fn bake_alpha_hit_mask_bytes(
    width: u32,
    height: u32,
    rgba: &[u8],
    threshold: f32,
) -> Result<Vec<u8>, String> {
    let mask = CpuAlphaHitMask::from_rgba8(width, height, rgba, threshold).ok_or_else(|| {
        "Invalid dimensions, buffer length, or threshold for alpha hit-mask bake".to_string()
    })?;
    Ok(mask.encode_binary())
}
