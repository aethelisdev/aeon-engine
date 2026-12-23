// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure safe binary PSD (version 1, `"8BPS"`) layer hierarchy importer mapping layer groups,
//! pixel layers, opacity, visibility, and layer masks into versioned `.aeuitree` assets.
//!
//! Uses strictly checked slice reads (zero `unsafe`, zero panics) and emits non-fatal warnings
//! whenever trailing layer records are truncated or malformed.

use crate::ui_assets::UiTreeAsset;
use crate::ui_design_import::stable_design_id;
use ae_plugin_api::{AssetGuid, EntityGuid};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::template::UiTemplateNodeSnapshot;
use std::path::Path;

const PSD_MAGIC: &[u8; 4] = b"8BPS";
const PSD_HEADER_BYTES: usize = 26;
const MAX_PSD_LAYERS: usize = 2048;

/// Result produced by [`import_psd_bytes`].
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedPsdTree {
    /// Canvas width in pixels from the PSD header.
    pub width: u32,
    /// Canvas height in pixels from the PSD header.
    pub height: u32,
    /// Reconstructed `.aeuitree` asset containing `UiElement`, `UiImage`, and `UiMask` snapshots.
    pub tree: UiTreeAsset,
    /// Number of imported non-divider layer records.
    pub layer_count: usize,
    /// Number of imported layer group folders.
    pub group_count: usize,
    /// Number of layers carrying a layer mask descriptor (`UiMask`).
    pub mask_count: usize,
    /// Non-fatal diagnostics for truncated or skipped records.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerDividerKind {
    None,
    GroupStart,
    GroupEnd,
}

#[derive(Debug, Clone)]
struct ParsedPsdLayer {
    name: String,
    rect: [i32; 4], // [left, top, right, bottom]
    opacity: f32,
    visible: bool,
    has_mask: bool,
    mask_rect: Option<[i32; 4]>,
    divider: LayerDividerKind,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn skip(&mut self, len: usize) -> Option<()> {
        let end = self.pos.checked_add(len)?;
        if end > self.bytes.len() {
            return None;
        }
        self.pos = end;
        Some(())
    }

    fn read_u16_be(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_i16_be(&mut self) -> Option<i16> {
        let b = self.take(2)?;
        Some(i16::from_be_bytes([b[0], b[1]]))
    }

    fn read_u32_be(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32_be(&mut self) -> Option<i32> {
        let b = self.take(4)?;
        Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
}

/// Parses a binary PSD version-1 document into an [`ImportedPsdTree`].
///
/// Validates the 26-byte `"8BPS"` header strictly and degrades gracefully (recording warnings
/// rather than panicking) if optional or trailing layer records are truncated.
pub fn import_psd_bytes(name: &str, bytes: &[u8]) -> Result<ImportedPsdTree, String> {
    if bytes.len() < PSD_HEADER_BYTES {
        return Err("PSD buffer shorter than 26-byte header".to_string());
    }
    let mut cursor = Cursor::new(bytes);
    let magic = cursor
        .take(4)
        .ok_or_else(|| "Truncated PSD magic".to_string())?;
    if magic != PSD_MAGIC {
        return Err("Invalid PSD signature (expected 8BPS)".to_string());
    }
    let version = cursor
        .read_u16_be()
        .ok_or_else(|| "Truncated PSD version".to_string())?;
    if version != 1 {
        return Err(format!("Unsupported PSD version {version} (expected 1)"));
    }
    cursor
        .skip(6)
        .ok_or_else(|| "Truncated PSD reserved".to_string())?;
    let _channels = cursor
        .read_u16_be()
        .ok_or_else(|| "Truncated PSD channel count".to_string())?;
    let height = cursor
        .read_u32_be()
        .ok_or_else(|| "Truncated PSD height".to_string())?;
    let width = cursor
        .read_u32_be()
        .ok_or_else(|| "Truncated PSD width".to_string())?;
    cursor
        .skip(4)
        .ok_or_else(|| "Truncated PSD depth/mode".to_string())?;

    let mut warnings = Vec::new();
    let parsed_layers = parse_sections_for_layers(&mut cursor, &mut warnings);

    let root_guid = EntityGuid(u128::from(stable_design_id("psd_root", name)));
    let asset_guid = AssetGuid(u128::from(stable_design_id("psd_tree", name)));
    let mut root_snap = UiTemplateNodeSnapshot::new(root_guid, None, name);
    root_snap.set_component_prop(
        "UiElement",
        "size_delta",
        UiPropertyValue::Vec2([width as f32, height as f32]),
    );
    let mut nodes = vec![root_snap];
    let mut group_stack = vec![root_guid];
    let mut layer_count = 0_usize;
    let mut group_count = 0_usize;
    let mut mask_count = 0_usize;

    // PSD stores layers bottom-to-top; iterating in reverse restores natural top-down group order.
    for (idx, layer) in parsed_layers.into_iter().rev().enumerate() {
        match layer.divider {
            LayerDividerKind::GroupStart => {
                let parent = *group_stack.last().unwrap_or(&root_guid);
                let guid = EntityGuid(u128::from(stable_design_id(
                    "psd_group",
                    &format!("{name}:{idx}:{}", layer.name),
                )));
                nodes.push(build_layer_snapshot(guid, parent, &layer, false));
                group_stack.push(guid);
                group_count += 1;
            }
            LayerDividerKind::GroupEnd => {
                if group_stack.len() > 1 {
                    group_stack.pop();
                } else {
                    warnings.push("Ignored unmatched PSD group closing divider".to_string());
                }
            }
            LayerDividerKind::None => {
                let parent = *group_stack.last().unwrap_or(&root_guid);
                let guid = EntityGuid(u128::from(stable_design_id(
                    "psd_layer",
                    &format!("{name}:{idx}:{}", layer.name),
                )));
                if layer.has_mask {
                    mask_count += 1;
                }
                nodes.push(build_layer_snapshot(guid, parent, &layer, true));
                layer_count += 1;
            }
        }
    }

    let tree = UiTreeAsset::new(asset_guid, name, root_guid, nodes);
    tree.validate()?;
    Ok(ImportedPsdTree {
        width,
        height,
        tree,
        layer_count,
        group_count,
        mask_count,
        warnings,
    })
}

/// Reads a binary PSD file from disk and converts its layer hierarchy into [`ImportedPsdTree`].
pub fn import_psd_file(path: &Path) -> Result<ImportedPsdTree, String> {
    let bytes = std::fs::read(path)
        .map_err(|err| format!("Failed reading PSD '{}': {err}", path.display()))?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported_psd");
    import_psd_bytes(stem, &bytes)
}

fn parse_sections_for_layers(
    cursor: &mut Cursor<'_>,
    warnings: &mut Vec<String>,
) -> Vec<ParsedPsdLayer> {
    // Skip Color Mode Data section.
    let Some(color_len) = cursor.read_u32_be() else {
        warnings.push("Missing PSD Color Mode Data section".to_string());
        return Vec::new();
    };
    if cursor.skip(color_len as usize).is_none() {
        warnings.push("Truncated PSD Color Mode Data section".to_string());
        return Vec::new();
    }
    // Skip Image Resources section.
    let Some(res_len) = cursor.read_u32_be() else {
        warnings.push("Missing PSD Image Resources section".to_string());
        return Vec::new();
    };
    if cursor.skip(res_len as usize).is_none() {
        warnings.push("Truncated PSD Image Resources section".to_string());
        return Vec::new();
    }
    // Layer and Mask Information section.
    let Some(lm_len) = cursor.read_u32_be() else {
        return Vec::new();
    };
    if lm_len == 0 {
        return Vec::new();
    }
    let Some(lm_slice) = cursor.take(lm_len as usize) else {
        warnings.push("Truncated PSD Layer and Mask Information section".to_string());
        return Vec::new();
    };
    let mut lm_cur = Cursor::new(lm_slice);
    let Some(layer_info_len) = lm_cur.read_u32_be() else {
        warnings.push("Missing PSD Layer Info length".to_string());
        return Vec::new();
    };
    if layer_info_len == 0 {
        return Vec::new();
    }
    let Some(li_slice) = lm_cur.take(layer_info_len as usize) else {
        warnings.push("Truncated PSD Layer Info section".to_string());
        return Vec::new();
    };
    parse_layer_info(li_slice, warnings)
}

fn parse_layer_info(slice: &[u8], warnings: &mut Vec<String>) -> Vec<ParsedPsdLayer> {
    let mut cur = Cursor::new(slice);
    let Some(raw_count) = cur.read_i16_be() else {
        warnings.push("Missing PSD layer count".to_string());
        return Vec::new();
    };
    let count = usize::from(raw_count.unsigned_abs()).min(MAX_PSD_LAYERS);
    if usize::from(raw_count.unsigned_abs()) > MAX_PSD_LAYERS {
        warnings.push(format!("Clamped PSD layer count to {MAX_PSD_LAYERS}"));
    }
    let mut layers = Vec::with_capacity(count);
    for idx in 0..count {
        match parse_single_layer_record(&mut cur) {
            Some(layer) => layers.push(layer),
            None => {
                warnings.push(format!("Truncated PSD layer record at index {idx}"));
                break;
            }
        }
    }
    layers
}

fn parse_single_layer_record(cur: &mut Cursor<'_>) -> Option<ParsedPsdLayer> {
    let top = cur.read_i32_be()?;
    let left = cur.read_i32_be()?;
    let bottom = cur.read_i32_be()?;
    let right = cur.read_i32_be()?;
    let channel_count = usize::from(cur.read_u16_be()?);
    // Each channel record is 2-byte id + 4-byte length.
    cur.skip(channel_count.checked_mul(6)?)?;
    // Blend mode signature ("8BIM") + 4-byte key.
    let sig = cur.take(4)?;
    if sig != b"8BIM" {
        return None;
    }
    cur.skip(4)?;
    let opacity_byte = cur.read_u8()?;
    let _clipping = cur.read_u8()?;
    let flags = cur.read_u8()?;
    let _filler = cur.read_u8()?;
    let extra_len = cur.read_u32_be()? as usize;
    let extra_bytes = cur.take(extra_len)?;

    let (has_mask, mask_rect, name, divider) = parse_layer_extra_data(extra_bytes)?;
    Some(ParsedPsdLayer {
        name,
        rect: [left, top, right, bottom],
        opacity: f32::from(opacity_byte) / 255.0,
        visible: (flags & 0x02) == 0,
        has_mask,
        mask_rect,
        divider,
    })
}

fn parse_layer_extra_data(
    extra: &[u8],
) -> Option<(bool, Option<[i32; 4]>, String, LayerDividerKind)> {
    let mut cur = Cursor::new(extra);
    // Mask data.
    let mask_len = cur.read_u32_be()? as usize;
    let mask_bytes = cur.take(mask_len)?;
    let (has_mask, mask_rect) = if mask_len >= 16 {
        let mut mc = Cursor::new(mask_bytes);
        let mt = mc.read_i32_be()?;
        let ml = mc.read_i32_be()?;
        let mb = mc.read_i32_be()?;
        let mr = mc.read_i32_be()?;
        (true, Some([ml, mt, mr, mb]))
    } else {
        (false, None)
    };
    // Blending ranges.
    let blend_ranges_len = cur.read_u32_be()? as usize;
    cur.skip(blend_ranges_len)?;
    // Pascal string layer name padded to 4-byte multiple.
    let name_len = usize::from(cur.read_u8()?);
    let name_bytes = cur.take(name_len)?;
    let name = String::from_utf8_lossy(name_bytes).into_owned();
    let padded_total = (1 + name_len).div_ceil(4) * 4;
    cur.skip(padded_total.saturating_sub(1 + name_len))?;

    let mut divider = LayerDividerKind::None;
    while cur.pos + 12 <= extra.len() {
        let Some(sig) = cur.take(4) else { break };
        if sig != b"8BIM" && sig != b"8B64" {
            break;
        }
        let Some(key) = cur.take(4) else { break };
        let Some(block_len) = cur.read_u32_be() else {
            break;
        };
        let aligned_len = (block_len as usize).div_ceil(2) * 2;
        let Some(block) = cur.take(aligned_len) else {
            break;
        };
        if (key == b"lsct" || key == b"lsdk") && block.len() >= 4 {
            let kind_val = u32::from_be_bytes([block[0], block[1], block[2], block[3]]);
            divider = match kind_val {
                1 | 2 => LayerDividerKind::GroupStart,
                3 => LayerDividerKind::GroupEnd,
                _ => LayerDividerKind::None,
            };
        }
    }
    Some((has_mask, mask_rect, name, divider))
}

fn build_layer_snapshot(
    guid: EntityGuid,
    parent_guid: EntityGuid,
    layer: &ParsedPsdLayer,
    is_image_layer: bool,
) -> UiTemplateNodeSnapshot {
    let mut snap = UiTemplateNodeSnapshot::new(guid, Some(parent_guid), layer.name.clone());
    let w = (layer.rect[2].saturating_sub(layer.rect[0])).max(0) as f32;
    let h = (layer.rect[3].saturating_sub(layer.rect[1])).max(0) as f32;
    snap.set_component_prop(
        "UiElement",
        "anchored_position",
        UiPropertyValue::Vec2([layer.rect[0] as f32, layer.rect[1] as f32]),
    );
    snap.set_component_prop("UiElement", "size_delta", UiPropertyValue::Vec2([w, h]));
    snap.set_component_prop("UiElement", "visible", UiPropertyValue::Bool(layer.visible));
    if is_image_layer {
        snap.set_component_prop(
            "UiImage",
            "tint",
            UiPropertyValue::Color([1.0, 1.0, 1.0, layer.opacity]),
        );
    }
    if layer.has_mask {
        snap.set_component_prop("UiMask", "shape", UiPropertyValue::Text("Rect".to_string()));
        if let Some([ml, mt, mr, mb]) = layer.mask_rect {
            snap.set_component_prop(
                "UiMask",
                "size",
                UiPropertyValue::Vec2([
                    mr.saturating_sub(ml).max(0) as f32,
                    mb.saturating_sub(mt).max(0) as f32,
                ]),
            );
        }
    }
    snap
}
