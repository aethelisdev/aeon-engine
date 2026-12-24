// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure safe Rust BC7 Mode 6 block compressor and reference decoder (`CookedTextureFormat::Bc7`),
//! producing 16-byte BPTC blocks (`128` bits per `4x4` RGBA8 block) without external C/FFI crates.
//!
//! BC7 Mode 6 layout (`128` bits LSB-first):
//! - Bits `[0..7)`: mode bit `6` (`0b100_0000` -> `bit6 = 1`, bits `0..6 = 0`)
//! - `[7..63)`: quantized `R0,R1, G0,G1, B0,B1, A0,A1` (7 bits each, `56` bits total)
//! - `[63..65)`: shared endpoint `P0`, `P1` parity bits (`2` bits)
//! - `[65..128)`: `63` bits of 4-bit interpolation indices (`texel 0` uses `3` bits with MSB `0`,
//!   texels `1..15` use `4` bits each).

const WEIGHTS_4BIT: [u16; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

struct BitWriter {
    bits: u128,
    pos: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self { bits: 0, pos: 0 }
    }

    fn write(&mut self, value: u32, count: u32) {
        let mask = if count >= 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        };
        self.bits |= u128::from(value & mask) << self.pos;
        self.pos += count;
    }

    fn into_bytes(self) -> [u8; 16] {
        self.bits.to_le_bytes()
    }
}

#[inline]
fn read_bits_u128(word: u128, offset: &mut u32, count: u32) -> u8 {
    let mask = (1u128 << count) - 1;
    let v = ((word >> *offset) & mask) as u8;
    *offset += count;
    v
}

#[inline]
fn expand_7_1_to_u8(val7: u8, pbit: u8) -> u8 {
    (val7 << 1) | (pbit & 1)
}

#[inline]
fn extract_4x4(width: u32, height: u32, rgba: &[u8], bx: u32, by: u32) -> [[u8; 4]; 16] {
    let mut out = [[0u8; 4]; 16];
    for ly in 0..4u32 {
        let py = (by + ly).min(height - 1);
        for lx in 0..4u32 {
            let px = (bx + lx).min(width - 1);
            let off = ((py * width + px) as usize) * 4;
            let idx = (ly * 4 + lx) as usize;
            out[idx] = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
        }
    }
    out
}

fn compute_principal_axis_endpoints(pixels: &[[u8; 4]; 16]) -> ([u8; 4], [u8; 4]) {
    let mut mean = [0.0f32; 4];
    for px in pixels {
        for ch in 0..4 {
            mean[ch] += f32::from(px[ch]);
        }
    }
    for m in &mut mean {
        *m /= 16.0;
    }

    let mut axis = [0.0f32; 4];
    let mut best_dist2 = -1.0f32;
    for px in pixels {
        let mut d2 = 0.0f32;
        for ch in 0..4 {
            let v = f32::from(px[ch]) - mean[ch];
            d2 += v * v;
        }
        if d2 > best_dist2 {
            best_dist2 = d2;
            for ch in 0..4 {
                axis[ch] = f32::from(px[ch]) - mean[ch];
            }
        }
    }
    let norm2: f32 = axis.iter().map(|v| v * v).sum();
    if norm2 <= 1e-6 {
        return (pixels[0], pixels[0]);
    }
    let inv = norm2.sqrt().recip();
    for a in &mut axis {
        *a *= inv;
    }

    let mut cov_dir = [0.0f32; 4];
    for px in pixels {
        let mut diff = [0.0f32; 4];
        let mut dot = 0.0f32;
        for ch in 0..4 {
            diff[ch] = f32::from(px[ch]) - mean[ch];
            dot += diff[ch] * axis[ch];
        }
        for ch in 0..4 {
            cov_dir[ch] += diff[ch] * dot;
        }
    }
    let cnorm2: f32 = cov_dir.iter().map(|v| v * v).sum();
    if cnorm2 > 1e-6 {
        let cinv = cnorm2.sqrt().recip();
        for ch in 0..4 {
            axis[ch] = cov_dir[ch] * cinv;
        }
    }

    let mut min_t = f32::INFINITY;
    let mut max_t = f32::NEG_INFINITY;
    for px in pixels {
        let mut t = 0.0f32;
        for ch in 0..4 {
            t += (f32::from(px[ch]) - mean[ch]) * axis[ch];
        }
        min_t = min_t.min(t);
        max_t = max_t.max(t);
    }
    let mut p0 = [0u8; 4];
    let mut p1 = [0u8; 4];
    for ch in 0..4 {
        p0[ch] = (mean[ch] + min_t * axis[ch]).round().clamp(0.0, 255.0) as u8;
        p1[ch] = (mean[ch] + max_t * axis[ch]).round().clamp(0.0, 255.0) as u8;
    }
    (p0, p1)
}

/// Compresses one `4x4` RGBA8 block (`16` pixels) into a valid `16`-byte BC7 Mode 6 block.
#[must_use]
pub fn encode_bc7_rgba8_block(pixels: &[[u8; 4]; 16]) -> [u8; 16] {
    let (min_c, max_c) = compute_principal_axis_endpoints(pixels);

    // Check anchor texel (index 0): Mode 6 requires texel 0 index < 8 (MSB == 0).
    // If texel 0 falls closer to max endpoint than min endpoint, swap endpoints so index0 <= 7.
    let mut d_min = 0u32;
    let mut d_max = 0u32;
    for ch in 0..4 {
        d_min += u32::from(pixels[0][ch].abs_diff(min_c[ch]));
        d_max += u32::from(pixels[0][ch].abs_diff(max_c[ch]));
    }
    let (ep0_raw, ep1_raw) = if d_max < d_min {
        (max_c, min_c)
    } else {
        (min_c, max_c)
    };

    let ep0 = [
        ep0_raw[0] >> 1,
        ep0_raw[1] >> 1,
        ep0_raw[2] >> 1,
        ep0_raw[3] >> 1,
    ];
    let p0 = ((u32::from(ep0_raw[0] & 1)
        + u32::from(ep0_raw[1] & 1)
        + u32::from(ep0_raw[2] & 1)
        + u32::from(ep0_raw[3] & 1))
        >= 2) as u8;
    let ep1 = [
        ep1_raw[0] >> 1,
        ep1_raw[1] >> 1,
        ep1_raw[2] >> 1,
        ep1_raw[3] >> 1,
    ];
    let p1 = ((u32::from(ep1_raw[0] & 1)
        + u32::from(ep1_raw[1] & 1)
        + u32::from(ep1_raw[2] & 1)
        + u32::from(ep1_raw[3] & 1))
        >= 2) as u8;

    let dec0 = [
        i32::from(expand_7_1_to_u8(ep0[0], p0)),
        i32::from(expand_7_1_to_u8(ep0[1], p0)),
        i32::from(expand_7_1_to_u8(ep0[2], p0)),
        i32::from(expand_7_1_to_u8(ep0[3], p0)),
    ];
    let dec1 = [
        i32::from(expand_7_1_to_u8(ep1[0], p1)),
        i32::from(expand_7_1_to_u8(ep1[1], p1)),
        i32::from(expand_7_1_to_u8(ep1[2], p1)),
        i32::from(expand_7_1_to_u8(ep1[3], p1)),
    ];

    let mut indices = [0u8; 16];
    for (ti, px) in pixels.iter().enumerate() {
        let max_idx = if ti == 0 { 8 } else { 16 };
        let mut best_err = u32::MAX;
        let mut best_idx = 0u8;
        for (idx, &w) in WEIGHTS_4BIT.iter().take(max_idx).enumerate() {
            let w_i = i32::from(w);
            let mut err = 0u32;
            for ch in 0..4 {
                let interp = ((64 - w_i) * dec0[ch] + w_i * dec1[ch] + 32) >> 6;
                let diff = (i32::from(px[ch]) - interp).unsigned_abs();
                err = err.saturating_add(diff * diff);
            }
            if err < best_err {
                best_err = err;
                best_idx = idx as u8;
            }
        }
        indices[ti] = best_idx;
    }

    let mut bw = BitWriter::new();
    bw.write(0b100_0000, 7); // Mode 6
    for ch in 0..4 {
        bw.write(u32::from(ep0[ch]), 7);
        bw.write(u32::from(ep1[ch]), 7);
    }
    bw.write(u32::from(p0), 1);
    bw.write(u32::from(p1), 1);
    bw.write(u32::from(indices[0] & 0x07), 3);
    for &idx in indices.iter().skip(1) {
        bw.write(u32::from(idx & 0x0F), 4);
    }
    bw.into_bytes()
}

/// Decodes a `16`-byte BC7 Mode 6 block back into `4x4` RGBA8 pixels for verification.
#[must_use]
pub fn decode_bc7_rgba8_block(block: &[u8; 16]) -> [[u8; 4]; 16] {
    let word = u128::from_le_bytes(*block);
    let mut off = 7u32;
    let mut ep0 = [0u8; 4];
    let mut ep1 = [0u8; 4];
    for ch in 0..4 {
        ep0[ch] = read_bits_u128(word, &mut off, 7);
        ep1[ch] = read_bits_u128(word, &mut off, 7);
    }
    let p0 = read_bits_u128(word, &mut off, 1);
    let p1 = read_bits_u128(word, &mut off, 1);
    let dec0 = [
        i32::from(expand_7_1_to_u8(ep0[0], p0)),
        i32::from(expand_7_1_to_u8(ep0[1], p0)),
        i32::from(expand_7_1_to_u8(ep0[2], p0)),
        i32::from(expand_7_1_to_u8(ep0[3], p0)),
    ];
    let dec1 = [
        i32::from(expand_7_1_to_u8(ep1[0], p1)),
        i32::from(expand_7_1_to_u8(ep1[1], p1)),
        i32::from(expand_7_1_to_u8(ep1[2], p1)),
        i32::from(expand_7_1_to_u8(ep1[3], p1)),
    ];

    let mut out = [[0u8; 4]; 16];
    for (ti, px) in out.iter_mut().enumerate() {
        let bits = if ti == 0 { 3 } else { 4 };
        let w = i32::from(WEIGHTS_4BIT[usize::from(read_bits_u128(word, &mut off, bits))]);
        for ch in 0..4 {
            px[ch] = (((64 - w) * dec0[ch] + w * dec1[ch] + 32) >> 6).clamp(0, 255) as u8;
        }
    }
    out
}

/// Compresses tightly packed RGBA8 pixels (`width * height * 4` bytes) into BC7 Mode 6 `4x4`
/// blocks (`16` bytes per block) in safe Rust.
pub fn encode_bc7_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("Cannot BC7-encode a zero-sized texture".to_owned());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|p| p.checked_mul(4))
        .ok_or_else(|| "Texture byte size overflow during BC7 compression".to_owned())?;
    if rgba.len() < expected {
        return Err(format!(
            "RGBA input too small for {width}x{height} BC7 encode: got {}, expected {expected}",
            rgba.len()
        ));
    }
    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);
    let out_len = (blocks_x as usize)
        .checked_mul(blocks_y as usize)
        .and_then(|b| b.checked_mul(16))
        .ok_or_else(|| "BC7 output buffer size overflow".to_owned())?;
    let mut output = vec![0u8; out_len];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let block = extract_4x4(width, height, rgba, bx * 4, by * 4);
            let encoded = encode_bc7_rgba8_block(&block);
            let dst = ((by * blocks_x + bx) as usize) * 16;
            output[dst..dst + 16].copy_from_slice(&encoded);
        }
    }
    Ok(output)
}

/// Decodes a tightly packed buffer of `16`-byte BC7 Mode 6 blocks into RGBA8 (`width * height * 4`
/// bytes) using [`decode_bc7_rgba8_block`].
pub fn decode_bc7_rgba8(width: u32, height: u32, blocks: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("Cannot BC7-decode a zero-sized texture".to_owned());
    }
    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);
    let expected = (blocks_x as usize)
        .checked_mul(blocks_y as usize)
        .and_then(|b| b.checked_mul(16))
        .ok_or_else(|| "BC7 input buffer size overflow".to_owned())?;
    if blocks.len() < expected {
        return Err(format!(
            "BC7 input too small for {width}x{height} decode: got {}, expected {expected}",
            blocks.len()
        ));
    }
    let out_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|p| p.checked_mul(4))
        .ok_or_else(|| "RGBA output buffer size overflow".to_owned())?;
    let mut out = vec![0u8; out_len];
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let src = ((by * blocks_x + bx) as usize) * 16;
            let mut block = [0u8; 16];
            block.copy_from_slice(&blocks[src..src + 16]);
            let decoded = decode_bc7_rgba8_block(&block);
            for ly in 0..4u32 {
                let py = by * 4 + ly;
                if py >= height {
                    break;
                }
                for lx in 0..4u32 {
                    let px = bx * 4 + lx;
                    if px >= width {
                        break;
                    }
                    let dst = ((py * width + px) as usize) * 4;
                    let col = decoded[(ly * 4 + lx) as usize];
                    out[dst..dst + 4].copy_from_slice(&col);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bc7_mode6_encodes_solid_and_gradient_blocks_and_rejects_invalid_inputs() {
        let solid = [[200u8, 100, 50, 255]; 16];
        let enc = encode_bc7_rgba8_block(&solid);
        assert_eq!(enc[0] & 0x7F, 0b100_0000);
        let dec = decode_bc7_rgba8_block(&enc);
        for px in dec {
            for ch in 0..4 {
                assert!(px[ch].abs_diff(solid[0][ch]) <= 2);
            }
        }

        let mut grad = Vec::with_capacity(4 * 4 * 4);
        for i in 0..16u8 {
            grad.extend_from_slice(&[i * 16, 255 - i * 16, 128, 255]);
        }
        let encoded = encode_bc7_rgba8(4, 4, &grad).expect("bc7 encode");
        assert_eq!(encoded.len(), 16);
        let mut block = [0u8; 16];
        block.copy_from_slice(&encoded);
        let dec_grad = decode_bc7_rgba8_block(&block);
        assert!(dec_grad[0][0].abs_diff(0) <= 6);
        assert!(dec_grad[15][0].abs_diff(240) <= 6);

        assert!(encode_bc7_rgba8(0, 4, &grad).is_err());
        assert!(encode_bc7_rgba8(4, 4, &[0u8; 8]).is_err());
    }
}
