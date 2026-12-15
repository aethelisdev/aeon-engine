// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure Safe Rust ETC2 EAC-RGBA8 block compression for mobile GPU targets (`TargetTextureProfile::MobileAndroid`),
//! plus optional external `astcenc` CLI detection and ASTC 4x4 payload extraction.
//!
//! Each 4x4 texel block encodes to 16 bytes (128 bits): 8 bytes EAC unsigned 8-bit alpha followed by
//! 8 bytes ETC1/ETC2 RGB8 in big-endian bit order, matching `wgpu::TextureFormat::Etc2Rgba8Unorm`
//! and `wgpu::TextureFormat::Etc2Rgba8UnormSrgb`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// EAC 8-bit alpha modifier tables defined by OpenGL ES 3.0 / Khronos Data Format Specification.
const EAC_ALPHA_MODIFIERS: [[i16; 8]; 16] = [
    [-3, -6, -9, -15, 2, 5, 8, 14],
    [-3, -7, -10, -13, 2, 6, 9, 12],
    [-2, -5, -8, -13, 1, 4, 7, 12],
    [-2, -4, -6, -13, 1, 3, 5, 12],
    [-3, -6, -8, -12, 2, 5, 7, 11],
    [-3, -7, -9, -11, 2, 6, 8, 10],
    [-4, -7, -8, -11, 3, 6, 7, 10],
    [-3, -5, -8, -11, 2, 4, 7, 10],
    [-2, -6, -8, -10, 1, 5, 7, 9],
    [-2, -5, -8, -10, 1, 4, 7, 9],
    [-2, -4, -8, -10, 1, 3, 7, 9],
    [-2, -5, -7, -10, 1, 4, 6, 9],
    [-3, -4, -7, -10, 2, 3, 6, 9],
    [-1, -2, -3, -10, 0, 1, 2, 9],
    [-4, -6, -8, -9, 3, 5, 7, 8],
    [-3, -5, -7, -9, 2, 4, 6, 8],
];

/// ETC1/ETC2 RGB8 subblock intensity modifier tables (`[small, large]`, paired with sign `+/-`).
const ETC_RGB_MODIFIERS: [[i32; 2]; 8] = [
    [2, 8],
    [5, 17],
    [9, 29],
    [13, 42],
    [18, 60],
    [24, 80],
    [33, 106],
    [47, 183],
];

/// Binary header magic for `.astc` container files emitted by `astcenc`.
const ASTC_FILE_MAGIC: [u8; 4] = [0x13, 0xAB, 0xA1, 0x5C];

/// Compresses tightly packed RGBA8 pixels (`width * height * 4` bytes) into `Etc2Rgba8` 4x4 blocks
/// (16 bytes per 4x4 block).
///
/// Works for any non-zero `(width, height)` by clamping boundary texels inside edge blocks; callers
/// targeting Vulkan/WGPU mip 0 swap-in must ensure `(width, height)` meets GPU block-alignment rules
/// (`width % 4 == 0 && height % 4 == 0`).
///
/// # Errors
/// Returns an error description if `width` or `height` is zero, dimensions overflow output byte count,
/// or `rgba.len()` is smaller than `width * height * 4`.
pub fn encode_etc2_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("Cannot ETC2-encode a zero-sized texture".to_string());
    }
    let expected_pixels = (width as usize)
        .checked_mul(height as usize)
        .and_then(|p| p.checked_mul(4))
        .ok_or_else(|| "Texture byte size overflow during ETC2 compression".to_string())?;
    if rgba.len() < expected_pixels {
        return Err(format!(
            "RGBA input too small for {width}x{height} ETC2 encode: got {} bytes, expected {expected_pixels}",
            rgba.len()
        ));
    }

    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);
    let out_len = (blocks_x as usize)
        .checked_mul(blocks_y as usize)
        .and_then(|b| b.checked_mul(16))
        .ok_or_else(|| "ETC2 output buffer size overflow".to_string())?;
    let mut output = vec![0u8; out_len];

    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let block_rgb_alpha = extract_block_4x4(width, height, rgba, bx * 4, by * 4);
            let dst_offset = ((by * blocks_x + bx) as usize) * 16;
            let eac = encode_eac_alpha_block(&block_rgb_alpha.alpha_col_major);
            let rgb = encode_etc_rgb_block(&block_rgb_alpha.rgb_col_major);
            output[dst_offset..dst_offset + 8].copy_from_slice(&eac);
            output[dst_offset + 8..dst_offset + 16].copy_from_slice(&rgb);
        }
    }

    Ok(output)
}

/// Decodes a single 16-byte `Etc2Rgba8` block (individual or differential ETC2 RGB8 + EAC 8-bit alpha)
/// into row-major 4x4 RGBA8 pixels (`64` bytes).
///
/// Intended primarily for deterministic verification, diagnostics, and offline tooling.
#[must_use]
pub fn decode_etc2_rgba8_block(block: &[u8; 16]) -> [u8; 64] {
    let mut out = [0u8; 64];
    let alphas = decode_eac_alpha_block(&block[0..8]);
    let rgbs = decode_etc_rgb_block(&block[8..16]);

    // Convert column-major (`x * 4 + y`) block samples to row-major RGBA8 (`y * 4 + x`).
    for y in 0..4 {
        for x in 0..4 {
            let col_idx = x * 4 + y;
            let dst = (y * 4 + x) * 4;
            out[dst] = rgbs[col_idx][0];
            out[dst + 1] = rgbs[col_idx][1];
            out[dst + 2] = rgbs[col_idx][2];
            out[dst + 3] = alphas[col_idx];
        }
    }
    out
}

/// Searches standard `PATH` locations for the optional Khronos `astcenc` executable.
///
/// Returns `None` if `astcenc` is not installed on the host.
#[must_use]
pub fn find_astcenc_executable() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let candidates: &[&str] = if cfg!(windows) {
        &["astcenc.exe", "astcenc-avx2.exe", "astcenc-sse4.1.exe"]
    } else {
        &["astcenc", "astcenc-avx2", "astcenc-sse4.1", "astcenc-neon"]
    };
    for dir in std::env::split_paths(&path_var) {
        for bin in candidates {
            let full = dir.join(bin);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

/// Attempts ASTC 4x4 block compression using an external `astcenc` executable when available.
///
/// Writes temporary RGBA PNG and parses the resulting 16-byte `.astc` container payload cleanly.
/// Returns `None` if `astcenc` cannot be found on `PATH`, or `Some(Err(...))` if invocation fails.
#[must_use]
pub fn try_encode_astc4x4_via_cli(
    width: u32,
    height: u32,
    rgba: &[u8],
    is_srgb: bool,
) -> Option<Result<Vec<u8>, String>> {
    let astcenc_bin = find_astcenc_executable()?;
    Some(run_astcenc_cli(&astcenc_bin, width, height, rgba, is_srgb))
}

fn run_astcenc_cli(
    bin: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    is_srgb: bool,
) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|p| p.checked_mul(4))
        .ok_or_else(|| "Texture dimensions overflow for ASTC encode".to_string())?;
    if width == 0 || height == 0 || rgba.len() < expected {
        return Err(format!(
            "Invalid RGBA input for {width}x{height} ASTC compression"
        ));
    }

    let img = image::RgbaImage::from_raw(width, height, rgba[..expected].to_vec())
        .ok_or_else(|| "Failed to construct RGBA buffer for ASTC CLI input".to_string())?;

    let unique = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp_dir = std::env::temp_dir().join(format!("ae_astc_{unique}_{nanos}"));
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("Failed to create temporary ASTC directory: {e}"))?;

    let in_png = tmp_dir.join("input.png");
    let out_astc = tmp_dir.join("output.astc");
    let result = (|| -> Result<Vec<u8>, String> {
        img.save(&in_png)
            .map_err(|e| format!("Failed to write temporary ASTC input PNG: {e}"))?;
        let profile_flag = if is_srgb { "-cs" } else { "-cl" };
        let output = Command::new(bin)
            .arg(profile_flag)
            .arg(&in_png)
            .arg(&out_astc)
            .arg("4x4")
            .arg("-medium")
            .arg("-silent")
            .output()
            .map_err(|e| format!("Failed to execute astcenc: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("astcenc exited with error: {stderr}"));
        }
        let container = std::fs::read(&out_astc)
            .map_err(|e| format!("Failed to read astcenc output file: {e}"))?;
        parse_astc_container_blocks(&container)
    })();

    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

/// Strips and validates the 16-byte `.astc` file header, returning raw 16-byte GPU block payloads.
fn parse_astc_container_blocks(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() < 16 {
        return Err("ASTC container shorter than 16-byte header".to_string());
    }
    if bytes[0..4] != ASTC_FILE_MAGIC {
        return Err("Invalid ASTC container magic signature".to_string());
    }
    if bytes[4] != 4 || bytes[5] != 4 || bytes[6] != 1 {
        return Err(format!(
            "Unsupported ASTC block footprint {}x{}x{} (expected 4x4x1)",
            bytes[4], bytes[5], bytes[6]
        ));
    }
    Ok(bytes[16..].to_vec())
}

struct BlockSamples {
    rgb_col_major: [[u8; 3]; 16],
    alpha_col_major: [u8; 16],
}

fn extract_block_4x4(width: u32, height: u32, rgba: &[u8], x0: u32, y0: u32) -> BlockSamples {
    let mut rgb_col_major = [[0u8; 3]; 16];
    let mut alpha_col_major = [255u8; 16];

    for x in 0..4u32 {
        let sx = (x0 + x).min(width - 1);
        for y in 0..4u32 {
            let sy = (y0 + y).min(height - 1);
            let src = ((sy * width + sx) as usize) * 4;
            let dst_idx = (x * 4 + y) as usize;
            rgb_col_major[dst_idx] = [rgba[src], rgba[src + 1], rgba[src + 2]];
            alpha_col_major[dst_idx] = rgba[src + 3];
        }
    }

    BlockSamples {
        rgb_col_major,
        alpha_col_major,
    }
}

fn encode_eac_alpha_block(alphas: &[u8; 16]) -> [u8; 8] {
    let min_a = alphas.iter().copied().min().unwrap_or(255);
    let max_a = alphas.iter().copied().max().unwrap_or(255);

    // Exact constant-alpha shortcut (e.g. opaque 255).
    if min_a == max_a {
        return [min_a, 0, 0, 0, 0, 0, 0, 0];
    }

    let base_center = ((i32::from(min_a) + i32::from(max_a) + 1) / 2) as u8;
    let half_span = (i32::from(max_a) - i32::from(min_a)).max(1);

    let mut best_err = u32::MAX;
    let mut best_base = base_center;
    let mut best_mul = 1u8;
    let mut best_tbl = 0u8;
    let mut best_indices = [0u8; 16];

    for (tbl_idx, table) in EAC_ALPHA_MODIFIERS.iter().enumerate() {
        let span = i32::from(table[7]) - i32::from(table[3]);
        let est_mul = ((half_span * 2 + span - 1) / (span * 2)).clamp(1, 15) as u8;
        let candidates = [
            est_mul.saturating_sub(1).max(1),
            est_mul,
            (est_mul + 1).min(15),
        ];

        for mul in candidates {
            let mul_i = i32::from(mul);
            let mut block_err = 0u32;
            let mut indices = [0u8; 16];

            for (px_idx, &src_a) in alphas.iter().enumerate() {
                let mut best_px_err = u32::MAX;
                let mut best_code = 0u8;
                for (code_idx, &mod_val) in table.iter().enumerate() {
                    let pred = (i32::from(base_center) + i32::from(mod_val) * mul_i).clamp(0, 255);
                    let diff = pred - i32::from(src_a);
                    let err = (diff * diff) as u32;
                    if err < best_px_err {
                        best_px_err = err;
                        best_code = code_idx as u8;
                    }
                }
                block_err = block_err.saturating_add(best_px_err);
                indices[px_idx] = best_code;
                if block_err >= best_err {
                    break;
                }
            }

            if block_err < best_err {
                best_err = block_err;
                best_base = base_center;
                best_mul = mul;
                best_tbl = tbl_idx as u8;
                best_indices = indices;
            }
        }
    }

    let mut packed_indices = 0u64;
    for (i, &code) in best_indices.iter().enumerate() {
        let shift = (15 - i) * 3;
        packed_indices |= u64::from(code & 0x07) << shift;
    }

    let tail = packed_indices.to_be_bytes();
    [
        best_base,
        (best_mul << 4) | (best_tbl & 0x0F),
        tail[2],
        tail[3],
        tail[4],
        tail[5],
        tail[6],
        tail[7],
    ]
}

fn decode_eac_alpha_block(bytes: &[u8]) -> [u8; 16] {
    let base = i32::from(bytes[0]);
    let mul = i32::from(bytes[1] >> 4);
    let table_idx = usize::from(bytes[1] & 0x0F);
    let table = &EAC_ALPHA_MODIFIERS[table_idx];

    let packed = u64::from_be_bytes([
        0, 0, bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]);
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        let shift = (15 - i) * 3;
        let idx = ((packed >> shift) & 0x07) as usize;
        *slot = (base + i32::from(table[idx]) * mul).clamp(0, 255) as u8;
    }
    out
}

#[derive(Clone, Copy)]
struct SubblockFit {
    cw: u8,
    err: u32,
    selectors: [u8; 8],
}

fn encode_etc_rgb_block(rgbs: &[[u8; 3]; 16]) -> [u8; 8] {
    let mut best_err = u32::MAX;
    let mut best_word = 0u64;

    for flip in [false, true] {
        let (sub_a_indices, sub_b_indices) = subblock_pixel_indices(flip);
        let mean_a = mean_rgb_subblock(rgbs, &sub_a_indices);
        let mean_b = mean_rgb_subblock(rgbs, &sub_b_indices);

        // Candidate 1: Differential 555 + signed 3-bit delta mode (when delta & range stay valid).
        let r1_5 = quantize_5(mean_a[0]);
        let g1_5 = quantize_5(mean_a[1]);
        let b1_5 = quantize_5(mean_a[2]);
        let r2_5 = quantize_5(mean_b[0]);
        let g2_5 = quantize_5(mean_b[1]);
        let b2_5 = quantize_5(mean_b[2]);
        let dr = i32::from(r2_5) - i32::from(r1_5);
        let dg = i32::from(g2_5) - i32::from(g1_5);
        let db = i32::from(b2_5) - i32::from(b1_5);

        if (-4..=3).contains(&dr) && (-4..=3).contains(&dg) && (-4..=3).contains(&db) {
            let base_a = [expand_5(r1_5), expand_5(g1_5), expand_5(b1_5)];
            let base_b = [expand_5(r2_5), expand_5(g2_5), expand_5(b2_5)];
            let fit_a = fit_subblock_rgb(rgbs, &sub_a_indices, base_a);
            let fit_b = fit_subblock_rgb(rgbs, &sub_b_indices, base_b);
            let total_err = fit_a.err.saturating_add(fit_b.err);
            if total_err < best_err {
                best_err = total_err;
                best_word = pack_etc_differential_word(
                    [r1_5, g1_5, b1_5],
                    [dr, dg, db],
                    fit_a,
                    fit_b,
                    flip,
                    &sub_a_indices,
                    &sub_b_indices,
                );
            }
        }

        // Candidate 2: Individual 444 + 444 mode (covers arbitrarily distinct subblocks).
        let base_a4 = [
            quantize_4(mean_a[0]),
            quantize_4(mean_a[1]),
            quantize_4(mean_a[2]),
        ];
        let base_b4 = [
            quantize_4(mean_b[0]),
            quantize_4(mean_b[1]),
            quantize_4(mean_b[2]),
        ];
        let fit_a = fit_subblock_rgb(
            rgbs,
            &sub_a_indices,
            [base_a4[0] * 17, base_a4[1] * 17, base_a4[2] * 17],
        );
        let fit_b = fit_subblock_rgb(
            rgbs,
            &sub_b_indices,
            [base_b4[0] * 17, base_b4[1] * 17, base_b4[2] * 17],
        );
        let total_err = fit_a.err.saturating_add(fit_b.err);
        if total_err < best_err {
            best_err = total_err;
            best_word = pack_etc_individual_word(
                base_a4,
                base_b4,
                fit_a,
                fit_b,
                flip,
                &sub_a_indices,
                &sub_b_indices,
            );
        }
    }

    best_word.to_be_bytes()
}

fn subblock_pixel_indices(flip: bool) -> ([usize; 8], [usize; 8]) {
    if !flip {
        // Vertical 2x4 split in column-major layout (`x * 4 + y`).
        ([0, 1, 2, 3, 4, 5, 6, 7], [8, 9, 10, 11, 12, 13, 14, 15])
    } else {
        // Horizontal 4x2 split in column-major layout (`y < 2` vs `y >= 2`).
        ([0, 1, 4, 5, 8, 9, 12, 13], [2, 3, 6, 7, 10, 11, 14, 15])
    }
}

fn mean_rgb_subblock(rgbs: &[[u8; 3]; 16], indices: &[usize; 8]) -> [u8; 3] {
    let mut sum = [0u32; 3];
    for &idx in indices {
        sum[0] += u32::from(rgbs[idx][0]);
        sum[1] += u32::from(rgbs[idx][1]);
        sum[2] += u32::from(rgbs[idx][2]);
    }
    [
        ((sum[0] + 4) / 8) as u8,
        ((sum[1] + 4) / 8) as u8,
        ((sum[2] + 4) / 8) as u8,
    ]
}

#[inline]
const fn quantize_4(val: u8) -> u8 {
    let q = (val as u16 + 8) / 17;
    if q > 15 { 15 } else { q as u8 }
}

#[inline]
const fn quantize_5(val: u8) -> u8 {
    let q = (val as u16 * 31 + 127) / 255;
    if q > 31 { 31 } else { q as u8 }
}

#[inline]
const fn expand_5(val: u8) -> u8 {
    (val << 3) | (val >> 2)
}

fn fit_subblock_rgb(rgbs: &[[u8; 3]; 16], indices: &[usize; 8], base: [u8; 3]) -> SubblockFit {
    let mut best = SubblockFit {
        cw: 0,
        err: u32::MAX,
        selectors: [0; 8],
    };

    for (cw_idx, &[small, large]) in ETC_RGB_MODIFIERS.iter().enumerate() {
        let offsets = [small, large, -small, -large];
        let mut table_err = 0u32;
        let mut selectors = [0u8; 8];

        for (slot, &px_idx) in indices.iter().enumerate() {
            let src = rgbs[px_idx];
            let mut best_px_err = u32::MAX;
            let mut best_sel = 0u8;
            for (sel, &delta) in offsets.iter().enumerate() {
                let pr = (i32::from(base[0]) + delta).clamp(0, 255) - i32::from(src[0]);
                let pg = (i32::from(base[1]) + delta).clamp(0, 255) - i32::from(src[1]);
                let pb = (i32::from(base[2]) + delta).clamp(0, 255) - i32::from(src[2]);
                let err = (pr * pr + pg * pg + pb * pb) as u32;
                if err < best_px_err {
                    best_px_err = err;
                    best_sel = sel as u8;
                }
            }
            table_err = table_err.saturating_add(best_px_err);
            selectors[slot] = best_sel;
            if table_err >= best.err {
                break;
            }
        }

        if table_err < best.err {
            best = SubblockFit {
                cw: cw_idx as u8,
                err: table_err,
                selectors,
            };
        }
    }

    best
}

fn pack_etc_individual_word(
    base_a4: [u8; 3],
    base_b4: [u8; 3],
    fit_a: SubblockFit,
    fit_b: SubblockFit,
    flip: bool,
    idx_a: &[usize; 8],
    idx_b: &[usize; 8],
) -> u64 {
    let mut word = 0u64;
    word |= u64::from(base_a4[0] & 0x0F) << 60;
    word |= u64::from(base_b4[0] & 0x0F) << 56;
    word |= u64::from(base_a4[1] & 0x0F) << 52;
    word |= u64::from(base_b4[1] & 0x0F) << 48;
    word |= u64::from(base_a4[2] & 0x0F) << 44;
    word |= u64::from(base_b4[2] & 0x0F) << 40;
    pack_etc_control_and_selectors(word, fit_a, fit_b, false, flip, idx_a, idx_b)
}

fn pack_etc_differential_word(
    base_a5: [u8; 3],
    delta: [i32; 3],
    fit_a: SubblockFit,
    fit_b: SubblockFit,
    flip: bool,
    idx_a: &[usize; 8],
    idx_b: &[usize; 8],
) -> u64 {
    let mut word = 0u64;
    word |= u64::from(base_a5[0] & 0x1F) << 59;
    word |= u64::from((delta[0] as u8) & 0x07) << 56;
    word |= u64::from(base_a5[1] & 0x1F) << 51;
    word |= u64::from((delta[1] as u8) & 0x07) << 48;
    word |= u64::from(base_a5[2] & 0x1F) << 43;
    word |= u64::from((delta[2] as u8) & 0x07) << 40;
    pack_etc_control_and_selectors(word, fit_a, fit_b, true, flip, idx_a, idx_b)
}

fn pack_etc_control_and_selectors(
    mut word: u64,
    fit_a: SubblockFit,
    fit_b: SubblockFit,
    diff: bool,
    flip: bool,
    idx_a: &[usize; 8],
    idx_b: &[usize; 8],
) -> u64 {
    word |= u64::from(fit_a.cw & 0x07) << 37;
    word |= u64::from(fit_b.cw & 0x07) << 34;
    if diff {
        word |= 1 << 33;
    }
    if flip {
        word |= 1 << 32;
    }

    for (&px_idx, &sel) in idx_a.iter().zip(fit_a.selectors.iter()) {
        // selector encoding: bit 0 = magnitude (0 -> small, 1 -> large), bit 1 = sign (0 -> +, 1 -> -).
        let lsb = u64::from(sel & 1);
        let msb = u64::from((sel >> 1) & 1);
        word |= lsb << px_idx;
        word |= msb << (px_idx + 16);
    }
    for (&px_idx, &sel) in idx_b.iter().zip(fit_b.selectors.iter()) {
        let lsb = u64::from(sel & 1);
        let msb = u64::from((sel >> 1) & 1);
        word |= lsb << px_idx;
        word |= msb << (px_idx + 16);
    }
    word
}

fn decode_etc_rgb_block(bytes: &[u8]) -> [[u8; 3]; 16] {
    let word = u64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]);
    let diff = ((word >> 33) & 1) != 0;
    let flip = ((word >> 32) & 1) != 0;
    let cw1 = ((word >> 37) & 0x07) as usize;
    let cw2 = ((word >> 34) & 0x07) as usize;

    let (base1, base2) = if diff {
        let r1 = ((word >> 59) & 0x1F) as i32;
        let dr = sign_extend_3(((word >> 56) & 0x07) as u8);
        let g1 = ((word >> 51) & 0x1F) as i32;
        let dg = sign_extend_3(((word >> 48) & 0x07) as u8);
        let b1 = ((word >> 43) & 0x1F) as i32;
        let db = sign_extend_3(((word >> 40) & 0x07) as u8);
        (
            [expand_5(r1 as u8), expand_5(g1 as u8), expand_5(b1 as u8)],
            [
                expand_5((r1 + dr).clamp(0, 31) as u8),
                expand_5((g1 + dg).clamp(0, 31) as u8),
                expand_5((b1 + db).clamp(0, 31) as u8),
            ],
        )
    } else {
        let r1 = (((word >> 60) & 0x0F) as u8) * 17;
        let r2 = (((word >> 56) & 0x0F) as u8) * 17;
        let g1 = (((word >> 52) & 0x0F) as u8) * 17;
        let g2 = (((word >> 48) & 0x0F) as u8) * 17;
        let b1 = (((word >> 44) & 0x0F) as u8) * 17;
        let b2 = (((word >> 40) & 0x0F) as u8) * 17;
        ([r1, g1, b1], [r2, g2, b2])
    };

    let mut out = [[0u8; 3]; 16];
    for x in 0..4usize {
        for y in 0..4usize {
            let i = x * 4 + y;
            let in_second = if flip { y >= 2 } else { x >= 2 };
            let (base, cw) = if in_second {
                (base2, cw2)
            } else {
                (base1, cw1)
            };
            let lsb = ((word >> i) & 1) as usize;
            let msb = ((word >> (i + 16)) & 1) != 0;
            let mag = ETC_RGB_MODIFIERS[cw][lsb];
            let delta = if msb { -mag } else { mag };
            out[i] = [
                (i32::from(base[0]) + delta).clamp(0, 255) as u8,
                (i32::from(base[1]) + delta).clamp(0, 255) as u8,
                (i32::from(base[2]) + delta).clamp(0, 255) as u8,
            ];
        }
    }
    out
}

#[inline]
const fn sign_extend_3(val: u8) -> i32 {
    if (val & 0x04) != 0 {
        (val as i32) - 8
    } else {
        val as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_etc2_rgba8_solid_and_gradient_roundtrip_accuracy() {
        // 4x4 block with top-half warm orange (alpha 255) and bottom-half cool cyan (alpha 128).
        let mut rgba = Vec::with_capacity(64);
        for y in 0..4 {
            for x in 0..4 {
                if y < 2 {
                    rgba.extend_from_slice(&[230 - x as u8 * 8, 120, 40, 255]);
                } else {
                    rgba.extend_from_slice(&[32, 180 + x as u8 * 8, 220, 128]);
                }
            }
        }

        let encoded = encode_etc2_rgba8(4, 4, &rgba).expect("encode 4x4 ETC2");
        assert_eq!(encoded.len(), 16);
        let block: [u8; 16] = encoded.try_into().expect("16-byte block");
        let decoded = decode_etc2_rgba8_block(&block);

        let mut max_channel_diff = 0i32;
        for i in 0..64 {
            let diff = (i32::from(decoded[i]) - i32::from(rgba[i])).abs();
            max_channel_diff = max_channel_diff.max(diff);
        }
        assert!(
            max_channel_diff <= 20,
            "ETC2 roundtrip error too high: max_channel_diff={max_channel_diff}"
        );
    }

    #[test]
    fn test_encode_etc2_rgba8_rejects_invalid_and_undersized_inputs() {
        assert!(encode_etc2_rgba8(0, 4, &[]).is_err());
        assert!(encode_etc2_rgba8(4, 0, &[]).is_err());
        assert!(encode_etc2_rgba8(4, 4, &[255u8; 60]).is_err());
        assert!(parse_astc_container_blocks(&[0u8; 8]).is_err());
        assert!(parse_astc_container_blocks(&[0u8; 32]).is_err());
    }
}
