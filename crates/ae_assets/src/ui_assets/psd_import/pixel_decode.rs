// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe planar channel decompression (Raw and PackBits RLE) for PSD version-1 layer records.

use std::collections::BTreeMap;

/// Upper bound on pixels decoded per PSD layer plane (`4096 * 4096`) to cap memory growth.
pub(crate) const MAX_PSD_LAYER_PIXELS: usize = 4096 * 4096;

/// Decodes a single PackBits RLE byte stream into at most `expected_len` output bytes.
///
/// Returns `Err` when the compressed stream truncates mid-run or expands past `expected_len`.
pub fn decode_packbits_rle(src: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(expected_len.min(MAX_PSD_LAYER_PIXELS));
    let mut idx = 0usize;
    while idx < src.len() && out.len() < expected_len {
        let ctrl = src[idx] as i8;
        idx += 1;
        if ctrl >= 0 {
            let count = usize::from(ctrl as u8) + 1;
            let end = idx
                .checked_add(count)
                .ok_or_else(|| "PackBits literal index overflow".to_owned())?;
            let chunk = src
                .get(idx..end)
                .ok_or_else(|| "Truncated PackBits literal run".to_owned())?;
            if out.len().saturating_add(count) > expected_len {
                return Err("PackBits literal run exceeds row/plane capacity".to_owned());
            }
            out.extend_from_slice(chunk);
            idx = end;
        } else if ctrl > -128 {
            let count = usize::from((-ctrl) as u8) + 1;
            let byte = *src
                .get(idx)
                .ok_or_else(|| "Truncated PackBits repeat byte".to_owned())?;
            idx += 1;
            if out.len().saturating_add(count) > expected_len {
                return Err("PackBits repeat run exceeds row/plane capacity".to_owned());
            }
            out.resize(out.len() + count, byte);
        }
    }
    if out.len() != expected_len {
        return Err(format!(
            "PackBits output length {} does not match expected {expected_len}",
            out.len()
        ));
    }
    Ok(out)
}

/// Decodes one PSD channel image-data payload (2-byte compression header + planar bytes).
pub(crate) fn decode_channel_plane(
    data: &[u8],
    width: u32,
    height: u32,
    bit_depth: u16,
) -> Result<Vec<u8>, String> {
    let w = width as usize;
    let h = height as usize;
    let expected = w
        .checked_mul(h)
        .ok_or_else(|| "PSD channel dimensions overflow usize".to_owned())?;
    if expected == 0 {
        return Ok(Vec::new());
    }
    if expected > MAX_PSD_LAYER_PIXELS {
        return Err(format!(
            "PSD layer plane {width}x{height} exceeds {MAX_PSD_LAYER_PIXELS} pixel limit"
        ));
    }
    if data.len() < 2 {
        return Err("Truncated PSD channel compression header".to_owned());
    }
    let compression = u16::from_be_bytes([data[0], data[1]]);
    let body = &data[2..];
    match compression {
        0 => {
            if body.len() < expected {
                return Err(format!(
                    "Truncated raw PSD channel plane ({} < {expected})",
                    body.len()
                ));
            }
            Ok(body[..expected].to_vec())
        }
        1 => decode_packbits_planar(body, w, h),
        2 => super::zlib::decode_zlib_stream(body, expected),
        3 => {
            if bit_depth != 8 {
                return Err(format!(
                    "PSD compression 3 requires 8-bit channels (got {bit_depth}-bit)"
                ));
            }
            let mut decoded = super::zlib::decode_zlib_stream(body, expected)?;
            for row in decoded.chunks_exact_mut(w) {
                for x in 1..w {
                    row[x] = row[x].wrapping_add(row[x - 1]);
                }
            }
            Ok(decoded)
        }
        other => Err(format!("Unsupported PSD channel compression {other}")),
    }
}

fn decode_packbits_planar(body: &[u8], width: usize, height: usize) -> Result<Vec<u8>, String> {
    let table_len = height
        .checked_mul(2)
        .ok_or_else(|| "PSD PackBits row table overflows usize".to_owned())?;
    if body.len() < table_len {
        return Err("Truncated PSD PackBits row byte-count table".to_owned());
    }
    let mut offset = table_len;
    let mut plane = Vec::with_capacity(width.saturating_mul(height));
    for row in 0..height {
        let len_off = row * 2;
        let row_bytes = usize::from(u16::from_be_bytes([body[len_off], body[len_off + 1]]));
        let end = offset
            .checked_add(row_bytes)
            .ok_or_else(|| "PSD PackBits row offset overflow".to_owned())?;
        let slice = body
            .get(offset..end)
            .ok_or_else(|| format!("Truncated PSD PackBits row {row}"))?;
        let decoded = decode_packbits_rle(slice, width)?;
        plane.extend_from_slice(&decoded);
        offset = end;
    }
    Ok(plane)
}

/// Packs decoded planar `R (0)`, `G (1)`, `B (2)`, and optional `A (-1)` channels into RGBA8.
pub(crate) fn assemble_rgba8(
    planes: &BTreeMap<i16, Vec<u8>>,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    let pixel_count = (width as usize).checked_mul(height as usize)?;
    if pixel_count == 0 {
        return None;
    }
    let red = planes.get(&0);
    let green = planes.get(&1);
    let blue = planes.get(&2);
    let alpha = planes.get(&-1);
    if red.is_none() && green.is_none() && blue.is_none() && alpha.is_none() {
        return None;
    }
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    for idx in 0..pixel_count {
        let r = red.and_then(|p| p.get(idx)).copied().unwrap_or(0);
        let g = green.and_then(|p| p.get(idx)).copied().unwrap_or(r);
        let b = blue.and_then(|p| p.get(idx)).copied().unwrap_or(r);
        let a = alpha.and_then(|p| p.get(idx)).copied().unwrap_or(255);
        rgba.extend_from_slice(&[r, g, b, a]);
    }
    Some(rgba)
}
