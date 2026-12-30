// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure safe IEEE-754 binary16 (`f16`) and scaled `snorm16` packing utilities.
//!
//! Enables compact 32-byte HDR [`crate::LineVertex`] layouts and circumscribing SDF round-cap
//! coordinates (`[-SDF_EDGE_PACK_SCALE, +SDF_EDGE_PACK_SCALE]`) without external crates.

/// Maximum finite magnitude representable in IEEE-754 binary16 (`f16`).
pub const F16_MAX_FINITE: f32 = 65_504.0;

/// Scale factor allowing `Snorm16x2` (`[-1.0, 1.0]`) to represent circumscribing SDF edge
/// coordinates up to `±2.0` (required for `1 / cos(step / 2) <= √2` on round caps and corners).
pub const SDF_EDGE_PACK_SCALE: f32 = 2.0;

/// Converts an `f32` value to IEEE-754 binary16 (`u16`) using round-to-nearest-even semantics.
///
/// Non-finite inputs clamp cleanly: `NaN` maps to `+0.0`, while `±Infinity` maps to `±65504.0`
/// so malformed CPU inputs never poison HDR bloom targets.
#[inline]
#[must_use]
pub fn f32_to_f16(value: f32) -> u16 {
    let sanitized = if value.is_nan() {
        0.0
    } else {
        value.clamp(-F16_MAX_FINITE, F16_MAX_FINITE)
    };
    let bits = sanitized.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mant = bits & 0x007F_FFFF;

    if exp <= 112 {
        // Underflow to subnormal or zero: f32 implicit bit (index 23) shifts down by (126 - exp)
        // so exp=112 (2^-15) aligns at f16 bit 9 (0x0200).
        let shift = 126 - exp;
        if shift > 24 {
            return sign;
        }
        let full_mant = mant | 0x0080_0000;
        let round_bit = 1u32 << (shift - 1);
        let shifted = full_mant >> shift;
        let sticky = full_mant & (round_bit - 1);
        let round_up = (full_mant & round_bit) != 0 && (sticky != 0 || (shifted & 1) != 0);
        return sign | ((shifted + u32::from(round_up)) as u16);
    }

    // Normal range (exponent bias delta: 127 - 15 = 112).
    let half_exp = (exp - 112) as u16;
    let half_mant = (mant >> 13) as u16;
    let round_bit = mant & 0x1000;
    let sticky = mant & 0x0FFF;
    let round_up = round_bit != 0 && (sticky != 0 || (half_mant & 1) != 0);
    sign | ((half_exp << 10) + half_mant + u16::from(round_up))
}

/// Converts an IEEE-754 binary16 bit pattern back to `f32`.
#[inline]
#[must_use]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = (bits >> 10) & 0x1F;
    let mant = bits & 0x03FF;

    let out_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = u32::from(mant);
            let mut e = 113i32;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | ((e as u32) << 23) | ((m & 0x03FF) << 13)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (u32::from(mant) << 13)
    } else {
        sign | ((u32::from(exp) + 112) << 23) | (u32::from(mant) << 13)
    };
    f32::from_bits(out_bits)
}

/// Packs a linear HDR RGBA color (`[f32; 4]`) into four IEEE-754 half-float lanes.
#[inline]
#[must_use]
pub fn pack_hdr_rgba_f16(rgba: [f32; 4]) -> [u16; 4] {
    [
        f32_to_f16(rgba[0]),
        f32_to_f16(rgba[1]),
        f32_to_f16(rgba[2]),
        f32_to_f16(rgba[3]),
    ]
}

/// Packs a signed SDF edge coordinate pair into `Snorm16x2` scaled by [`SDF_EDGE_PACK_SCALE`].
#[inline]
#[must_use]
pub fn pack_sdf_edge(edge: [f32; 2]) -> [i16; 2] {
    [pack_scaled_snorm16(edge[0]), pack_scaled_snorm16(edge[1])]
}

/// Unpacks a `Snorm16x2` SDF edge pair back to unscaled ribbon coordinates.
#[inline]
#[must_use]
pub fn unpack_sdf_edge(packed: [i16; 2]) -> [f32; 2] {
    let inv = SDF_EDGE_PACK_SCALE / 32_767.0;
    [f32::from(packed[0]) * inv, f32::from(packed[1]) * inv]
}

#[inline]
fn pack_scaled_snorm16(value: f32) -> i16 {
    if !value.is_finite() {
        return 0;
    }
    let normalized = (value / SDF_EDGE_PACK_SCALE).clamp(-1.0, 1.0);
    (normalized * 32_767.0).round() as i16
}
