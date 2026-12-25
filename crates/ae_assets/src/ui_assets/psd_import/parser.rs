// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Binary PSD version-1 layer record parser extracting masks, clipping, blend modes, blending
//! ranges, and decoded RGBA/mask pixel bitmaps into [`ImportedPsdTree`].

use super::super::design_import::stable_design_id;
use super::super::io::UiTreeAsset;
use super::pixel_decode::{assemble_rgba8, decode_channel_plane};
use ae_plugin_api::{AssetGuid, EntityGuid};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::template::UiTemplateNodeSnapshot;
use std::collections::BTreeMap;
use std::path::Path;

pub(super) const PSD_MAGIC: &[u8; 4] = b"8BPS";
const PSD_HEADER_BYTES: usize = 26;
const MAX_PSD_LAYERS: usize = 2048;

/// Decoded RGBA8 pixel buffer attached to an imported PSD layer node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsdLayerPixels {
    /// Layer pixel width.
    pub width: u32,
    /// Layer pixel height.
    pub height: u32,
    /// Tightly packed row-major RGBA8 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

/// Decoded 8-bit grayscale alpha bitmap extracted from a PSD layer mask channel (`-2`/`-3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsdMaskBitmap {
    /// Mask bitmap width in pixels.
    pub width: u32,
    /// Mask bitmap height in pixels.
    pub height: u32,
    /// Row-major mask opacity bytes (`width * height`).
    pub alpha: Vec<u8>,
    /// True when the mask flag marks the mask as inverted during compositing.
    pub inverted: bool,
    /// True when the mask flag marks the mask as disabled.
    pub disabled: bool,
}

/// Decoded composite blending-range thresholds from a PSD layer record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PsdBlendRanges {
    /// Composite gray source black/white split points (`[black_in, black_out, white_in, white_out]`).
    pub composite_src: [u8; 4],
    /// Composite gray destination black/white split points.
    pub composite_dst: [u8; 4],
    /// Number of additional per-channel blend range pairs recorded after composite gray.
    pub channel_range_count: usize,
}

/// Decoded PSD layer mask descriptor from layer extra data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PsdMaskData {
    /// Mask bounds `[left, top, right, bottom]` in canvas pixels.
    pub rect: [i32; 4],
    /// Default color (`0` or `255`) outside the mask rectangle.
    pub default_color: u8,
    /// Raw PSD mask flags byte (`0x01` relative, `0x02` disabled, `0x04` invert).
    pub flags: u8,
}

impl PsdMaskData {
    /// Returns `true` when the mask coordinates are relative to the owning layer.
    #[must_use]
    pub const fn relative_to_layer(self) -> bool {
        (self.flags & 0x01) != 0
    }

    /// Returns `true` when the mask is disabled.
    #[must_use]
    pub const fn disabled(self) -> bool {
        (self.flags & 0x02) != 0
    }

    /// Returns `true` when the mask is inverted.
    #[must_use]
    pub const fn inverted(self) -> bool {
        (self.flags & 0x04) != 0
    }
}

/// Blending and clipping metadata preserved per imported PSD layer node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsdLayerMeta {
    /// 4-byte ASCII PSD blend mode key (e.g. `"norm"`, `"mul "`, `"scrn"`).
    pub blend_mode: [u8; 4],
    /// `true` when the layer is clipped onto the underlying base layer.
    pub clipping: bool,
    /// Optional composite blending ranges parsed from layer extra data.
    pub blend_ranges: Option<PsdBlendRanges>,
    /// Optional layer mask descriptor parsed from layer extra data.
    pub mask: Option<PsdMaskData>,
}

/// Result produced by [`import_psd_bytes`] and [`import_psd_file`].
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
    /// Per-layer blending, clipping, and mask metadata keyed by node [`EntityGuid`].
    pub layer_meta: BTreeMap<EntityGuid, PsdLayerMeta>,
    /// Decoded RGBA8 layer pixel buffers keyed by node [`EntityGuid`].
    pub layer_pixels: BTreeMap<EntityGuid, PsdLayerPixels>,
    /// Decoded grayscale mask alpha bitmaps keyed by node [`EntityGuid`].
    pub mask_bitmaps: BTreeMap<EntityGuid, PsdMaskBitmap>,
    /// Non-fatal diagnostics for truncated, unsupported, or skipped records.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerDividerKind {
    None,
    GroupStart,
    GroupEnd,
}

#[derive(Debug, Clone, Copy)]
struct PsdChannelRef {
    id: i16,
    data_len: usize,
}

#[derive(Debug, Clone)]
struct ParsedPsdLayer {
    name: String,
    rect: [i32; 4],
    opacity: f32,
    visible: bool,
    blend_mode: [u8; 4],
    clipping: bool,
    blend_ranges: Option<PsdBlendRanges>,
    mask: Option<PsdMaskData>,
    channels: Vec<PsdChannelRef>,
    divider: LayerDividerKind,
    pixels: Option<PsdLayerPixels>,
    mask_bitmap: Option<PsdMaskBitmap>,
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

struct PsdHeader<'a> {
    width: u32,
    height: u32,
    depth: u16,
    mode: u16,
    cursor: Cursor<'a>,
}

/// Parses a binary PSD version-1 document into an [`ImportedPsdTree`].
pub fn import_psd_bytes(name: &str, bytes: &[u8]) -> Result<ImportedPsdTree, String> {
    let PsdHeader {
        width,
        height,
        depth,
        mode,
        mut cursor,
    } = read_psd_header(bytes)?;
    let mut warnings = Vec::new();
    if mode != 3 {
        warnings.push(format!(
            "PSD color mode {mode} is not RGB (3); channel decode assumes RGB/RGBA layout"
        ));
    }
    if depth != 8 {
        warnings.push(format!(
            "PSD bit depth {depth} is not 8-bit; pixel plane decoding skips non-8-bit layers"
        ));
    }
    let parsed_layers = parse_sections_for_layers(&mut cursor, depth, &mut warnings);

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
    let mut layer_meta = BTreeMap::new();
    let mut layer_pixels = BTreeMap::new();
    let mut mask_bitmaps = BTreeMap::new();
    let mut layer_count = 0usize;
    let mut group_count = 0usize;
    let mut mask_count = 0usize;

    // PSD stores layers bottom-to-top; reversing restores natural top-down group order.
    for (idx, layer) in parsed_layers.into_iter().rev().enumerate() {
        match layer.divider {
            LayerDividerKind::GroupStart => {
                let parent = *group_stack.last().unwrap_or(&root_guid);
                let guid = EntityGuid(u128::from(stable_design_id(
                    "psd_group",
                    &format!("{name}:{idx}:{}", layer.name),
                )));
                nodes.push(build_layer_snapshot(guid, parent, &layer, false));
                layer_meta.insert(guid, extract_meta(&layer));
                group_stack.push(guid);
                group_count += 1;
            }
            LayerDividerKind::GroupEnd => {
                if group_stack.len() > 1 {
                    group_stack.pop();
                } else {
                    warnings.push("Ignored unmatched PSD group closing divider".to_owned());
                }
            }
            LayerDividerKind::None => {
                let parent = *group_stack.last().unwrap_or(&root_guid);
                let guid = EntityGuid(u128::from(stable_design_id(
                    "psd_layer",
                    &format!("{name}:{idx}:{}", layer.name),
                )));
                if layer.mask.is_some() {
                    mask_count += 1;
                }
                nodes.push(build_layer_snapshot(guid, parent, &layer, true));
                layer_meta.insert(guid, extract_meta(&layer));
                if let Some(px) = layer.pixels {
                    layer_pixels.insert(guid, px);
                }
                if let Some(mb) = layer.mask_bitmap {
                    mask_bitmaps.insert(guid, mb);
                }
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
        layer_meta,
        layer_pixels,
        mask_bitmaps,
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

fn read_psd_header(bytes: &[u8]) -> Result<PsdHeader<'_>, String> {
    if bytes.len() < PSD_HEADER_BYTES {
        return Err("PSD buffer shorter than 26-byte header".to_owned());
    }
    let mut cursor = Cursor::new(bytes);
    if cursor.take(4) != Some(PSD_MAGIC) {
        return Err("Invalid PSD signature (expected 8BPS)".to_owned());
    }
    let version = cursor
        .read_u16_be()
        .ok_or_else(|| "Truncated PSD version".to_owned())?;
    if version != 1 {
        return Err(format!("Unsupported PSD version {version} (expected 1)"));
    }
    cursor
        .skip(6)
        .ok_or_else(|| "Truncated PSD reserved".to_owned())?;
    let _channels = cursor
        .read_u16_be()
        .ok_or_else(|| "Truncated PSD channel count".to_owned())?;
    let height = cursor
        .read_u32_be()
        .ok_or_else(|| "Truncated PSD height".to_owned())?;
    let width = cursor
        .read_u32_be()
        .ok_or_else(|| "Truncated PSD width".to_owned())?;
    let depth = cursor
        .read_u16_be()
        .ok_or_else(|| "Truncated PSD bit depth".to_owned())?;
    if !matches!(depth, 1 | 8 | 16 | 32) {
        return Err(format!("Unsupported PSD bit depth {depth}"));
    }
    let mode = cursor
        .read_u16_be()
        .ok_or_else(|| "Truncated PSD color mode".to_owned())?;
    Ok(PsdHeader {
        width,
        height,
        depth,
        mode,
        cursor,
    })
}

fn extract_meta(layer: &ParsedPsdLayer) -> PsdLayerMeta {
    PsdLayerMeta {
        blend_mode: layer.blend_mode,
        clipping: layer.clipping,
        blend_ranges: layer.blend_ranges,
        mask: layer.mask,
    }
}

fn parse_sections_for_layers(
    cursor: &mut Cursor<'_>,
    bit_depth: u16,
    warnings: &mut Vec<String>,
) -> Vec<ParsedPsdLayer> {
    let Some(color_len) = cursor.read_u32_be() else {
        warnings.push("Missing PSD Color Mode Data section".to_owned());
        return Vec::new();
    };
    if cursor.skip(color_len as usize).is_none() {
        warnings.push("Truncated PSD Color Mode Data section".to_owned());
        return Vec::new();
    }
    let Some(res_len) = cursor.read_u32_be() else {
        warnings.push("Missing PSD Image Resources section".to_owned());
        return Vec::new();
    };
    if cursor.skip(res_len as usize).is_none() {
        warnings.push("Truncated PSD Image Resources section".to_owned());
        return Vec::new();
    }
    let Some(lm_len) = cursor.read_u32_be() else {
        return Vec::new();
    };
    if lm_len == 0 {
        return Vec::new();
    }
    let Some(lm_slice) = cursor.take(lm_len as usize) else {
        warnings.push("Truncated PSD Layer and Mask Information section".to_owned());
        return Vec::new();
    };
    let mut lm_cur = Cursor::new(lm_slice);
    let Some(layer_info_len) = lm_cur.read_u32_be() else {
        warnings.push("Missing PSD Layer Info length".to_owned());
        return Vec::new();
    };
    if layer_info_len == 0 {
        return Vec::new();
    }
    let Some(li_slice) = lm_cur.take(layer_info_len as usize) else {
        warnings.push("Truncated PSD Layer Info section".to_owned());
        return Vec::new();
    };
    parse_layer_info(li_slice, bit_depth, warnings)
}

fn parse_layer_info(
    slice: &[u8],
    bit_depth: u16,
    warnings: &mut Vec<String>,
) -> Vec<ParsedPsdLayer> {
    let mut cur = Cursor::new(slice);
    let Some(raw_count) = cur.read_i16_be() else {
        warnings.push("Missing PSD layer count".to_owned());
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
                return layers;
            }
        }
    }
    decode_all_layer_channels(&mut cur, &mut layers, bit_depth, warnings);
    layers
}

fn parse_single_layer_record(cur: &mut Cursor<'_>) -> Option<ParsedPsdLayer> {
    let top = cur.read_i32_be()?;
    let left = cur.read_i32_be()?;
    let bottom = cur.read_i32_be()?;
    let right = cur.read_i32_be()?;
    let channel_count = usize::from(cur.read_u16_be()?);
    let mut channels = Vec::with_capacity(channel_count.min(16));
    for _ in 0..channel_count {
        let id = cur.read_i16_be()?;
        let data_len = cur.read_u32_be()? as usize;
        channels.push(PsdChannelRef { id, data_len });
    }
    if cur.take(4)? != b"8BIM" {
        return None;
    }
    let bm = cur.take(4)?;
    let blend_mode = [bm[0], bm[1], bm[2], bm[3]];
    let opacity_byte = cur.read_u8()?;
    let clipping = cur.read_u8()? != 0;
    let flags = cur.read_u8()?;
    let _filler = cur.read_u8()?;
    let extra_len = cur.read_u32_be()? as usize;
    let extra_bytes = cur.take(extra_len)?;

    let (mask, blend_ranges, name, divider) = parse_layer_extra_data(extra_bytes)?;
    Some(ParsedPsdLayer {
        name,
        rect: [left, top, right, bottom],
        opacity: f32::from(opacity_byte) / 255.0,
        visible: (flags & 0x02) == 0,
        blend_mode,
        clipping,
        blend_ranges,
        mask,
        channels,
        divider,
        pixels: None,
        mask_bitmap: None,
    })
}

fn decode_all_layer_channels(
    cur: &mut Cursor<'_>,
    layers: &mut [ParsedPsdLayer],
    bit_depth: u16,
    warnings: &mut Vec<String>,
) {
    for layer in layers.iter_mut() {
        let w = layer.rect[2].saturating_sub(layer.rect[0]).max(0) as u32;
        let h = layer.rect[3].saturating_sub(layer.rect[1]).max(0) as u32;
        let mut color_planes: BTreeMap<i16, Vec<u8>> = BTreeMap::new();
        for ch in &layer.channels {
            let Some(raw) = cur.take(ch.data_len) else {
                if ch.data_len > 0 {
                    warnings.push(format!(
                        "Truncated PSD channel {} data for layer '{}'",
                        ch.id, layer.name
                    ));
                }
                return;
            };
            if ch.data_len == 0 {
                continue;
            }
            if ch.id == -2 || ch.id == -3 {
                if let Some(mask) = layer.mask {
                    let mw = mask.rect[2].saturating_sub(mask.rect[0]).max(0) as u32;
                    let mh = mask.rect[3].saturating_sub(mask.rect[1]).max(0) as u32;
                    match decode_channel_plane(raw, mw, mh, bit_depth) {
                        Ok(alpha) if !alpha.is_empty() => {
                            if ch.id == -3 || layer.mask_bitmap.is_none() {
                                layer.mask_bitmap = Some(PsdMaskBitmap {
                                    width: mw,
                                    height: mh,
                                    alpha,
                                    inverted: mask.inverted(),
                                    disabled: mask.disabled(),
                                });
                            }
                        }
                        Ok(_) => {}
                        Err(err) => warnings.push(format!(
                            "PSD mask decode failed on layer '{}': {err}",
                            layer.name
                        )),
                    }
                }
            } else if matches!(ch.id, -1..=2) {
                match decode_channel_plane(raw, w, h, bit_depth) {
                    Ok(plane) => {
                        color_planes.insert(ch.id, plane);
                    }
                    Err(err) => warnings.push(format!(
                        "PSD channel {} decode failed on layer '{}': {err}",
                        ch.id, layer.name
                    )),
                }
            }
        }
        if let Some(rgba) = assemble_rgba8(&color_planes, w, h) {
            layer.pixels = Some(PsdLayerPixels {
                width: w,
                height: h,
                rgba,
            });
        }
    }
}

fn parse_layer_extra_data(
    extra: &[u8],
) -> Option<(
    Option<PsdMaskData>,
    Option<PsdBlendRanges>,
    String,
    LayerDividerKind,
)> {
    let mut cur = Cursor::new(extra);
    let mask_len = cur.read_u32_be()? as usize;
    let mask_bytes = cur.take(mask_len)?;
    let mask = if mask_len >= 16 {
        let mut mc = Cursor::new(mask_bytes);
        let mt = mc.read_i32_be()?;
        let ml = mc.read_i32_be()?;
        let mb = mc.read_i32_be()?;
        let mr = mc.read_i32_be()?;
        let default_color = mc.read_u8().unwrap_or(0);
        let flags = mc.read_u8().unwrap_or(0);
        Some(PsdMaskData {
            rect: [ml, mt, mr, mb],
            default_color,
            flags,
        })
    } else {
        None
    };

    let blend_ranges_len = cur.read_u32_be()? as usize;
    let br_bytes = cur.take(blend_ranges_len)?;
    let blend_ranges = if br_bytes.len() >= 8 {
        Some(PsdBlendRanges {
            composite_src: [br_bytes[0], br_bytes[1], br_bytes[2], br_bytes[3]],
            composite_dst: [br_bytes[4], br_bytes[5], br_bytes[6], br_bytes[7]],
            channel_range_count: (br_bytes.len() - 8) / 8,
        })
    } else {
        None
    };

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
    Some((mask, blend_ranges, name, divider))
}

fn build_layer_snapshot(
    guid: EntityGuid,
    parent_guid: EntityGuid,
    layer: &ParsedPsdLayer,
    is_image_layer: bool,
) -> UiTemplateNodeSnapshot {
    let mut snap = UiTemplateNodeSnapshot::new(guid, Some(parent_guid), layer.name.clone());
    let w = layer.rect[2].saturating_sub(layer.rect[0]).max(0) as f32;
    let h = layer.rect[3].saturating_sub(layer.rect[1]).max(0) as f32;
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
    if layer.mask.is_some() {
        snap.set_component_prop(
            "UiMask",
            "shape",
            UiPropertyValue::Enum {
                index: 0,
                name: "Rect".to_owned(),
            },
        );
    }
    snap
}
