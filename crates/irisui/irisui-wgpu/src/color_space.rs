// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical sRGB/linear color conversion, safe premultiplied-alpha math, IEEE-754 binary16
//! encoding, and physical-pixel snapping shared across `irisui-wgpu` pipelines and atlases.

use irisui_core::Rect;

/// Converts a normalized sRGB channel (`0.0..=1.0`) to linear light using the IEC 61966-2-1 curve.
///
/// Non-finite inputs clamp cleanly to `0.0`.
#[inline]
#[must_use]
pub fn srgb_to_linear(channel: f32) -> f32 {
    if !channel.is_finite() {
        return 0.0;
    }
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a normalized linear-light channel (`0.0..=1.0`) back to sRGB using IEC 61966-2-1.
///
/// Non-finite inputs clamp cleanly to `0.0`.
#[inline]
#[must_use]
pub fn linear_to_srgb(channel: f32) -> f32 {
    if !channel.is_finite() {
        return 0.0;
    }
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Unpremultiplies a premultiplied sRGB color byte against its alpha byte with `[0.0, 1.0]` clamp.
///
/// Prevents rounding overflow at low alpha values (e.g. `c_u8 = 255, a_u8 = 10`) and returns `0.0`
/// for fully transparent texels.
#[inline]
#[must_use]
pub fn unpremultiply_srgb_byte(c_u8: u8, a_u8: u8) -> f32 {
    if a_u8 == 0 {
        return 0.0;
    }
    (f32::from(c_u8) / f32::from(a_u8)).clamp(0.0, 1.0)
}

/// Converts a premultiplied sRGB RGBA8 texel (such as `tiny-skia` output) into premultiplied
/// linear-light RGBA floats suitable for `Rgba16Float` textures.
///
/// Avoids the dark-fringe artifact caused by uploading premultiplied sRGB directly into an sRGB
/// GPU texture where hardware decodes `(c * a)^2.2` instead of `c^2.2 * a`.
#[inline]
#[must_use]
pub fn premul_srgb_to_linear_premul(rgba: [u8; 4]) -> [f32; 4] {
    let a = f32::from(rgba[3]) / 255.0;
    if rgba[3] == 0 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let r = srgb_to_linear(unpremultiply_srgb_byte(rgba[0], rgba[3])) * a;
    let g = srgb_to_linear(unpremultiply_srgb_byte(rgba[1], rgba[3])) * a;
    let b = srgb_to_linear(unpremultiply_srgb_byte(rgba[2], rgba[3])) * a;
    [r, g, b, a]
}

/// Converts a premultiplied sRGB RGBA8 texel into straight-alpha sRGB bytes for `Rgba8UnormSrgb`
/// fallback textures sampled with `FilterMode::Nearest`.
#[inline]
#[must_use]
pub fn premul_srgb_to_straight_srgb(rgba: [u8; 4]) -> [u8; 4] {
    if rgba[3] == 0 {
        return [0, 0, 0, 0];
    }
    let to_u8 = |c: u8| -> u8 { (unpremultiply_srgb_byte(c, rgba[3]) * 255.0).round() as u8 };
    [to_u8(rgba[0]), to_u8(rgba[1]), to_u8(rgba[2]), rgba[3]]
}

/// Evaluates the canonical premultiplied tint formula used by `icon_quad.wgsl`.
#[inline]
#[must_use]
pub fn apply_premultiplied_tint(premul_tex: [f32; 4], tint: [f32; 4]) -> [f32; 4] {
    let a = tint[3];
    [
        premul_tex[0] * tint[0] * a,
        premul_tex[1] * tint[1] * a,
        premul_tex[2] * tint[2] * a,
        premul_tex[3] * a,
    ]
}

/// Encodes a finite `f32` into IEEE-754 binary16 (`f16`) bits for safe `Rgba16Float` uploads.
///
/// Non-finite inputs encode to `0.0` bits (`0x0000`) to avoid propagating `NaN`/`Inf` into GPU
/// icon textures.
#[must_use]
pub fn f32_to_f16_bits(value: f32) -> u16 {
    if !value.is_finite() {
        return 0;
    }
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let mant = bits & 0x007F_FFFF;

    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let shifted = (mant | 0x0080_0000) >> (1 - exp);
        return sign | ((shifted + 0x0000_1000) >> 13) as u16;
    }
    if exp >= 31 {
        return sign | 0x7BFF; // Clamp finite overflow to max finite f16 (65504.0).
    }
    let rounded = mant + 0x0000_1000;
    if (rounded & 0x0080_0000) != 0 {
        let next_exp = exp + 1;
        if next_exp >= 31 {
            return sign | 0x7BFF;
        }
        return sign | ((next_exp as u16) << 10);
    }
    sign | ((exp as u16) << 10) | ((rounded >> 13) as u16)
}

/// Snaps a logical icon quad rectangle onto integer physical pixels for exact `1:1` rendering.
///
/// Both origin coordinates and dimensions are evaluated in physical pixel space so callers can
/// pass the snapped quad straight into framebuffer-space NDC conversion without dividing back by
/// `dpi_scale` (eliminating fractional Wayland/desktop scaling drift).
#[inline]
#[must_use]
pub fn snap_icon_rect_physical(rect: Rect, dpi_scale: f32) -> [f32; 4] {
    let scale = if dpi_scale.is_finite() && dpi_scale > 0.0 {
        dpi_scale
    } else {
        1.0
    };
    let finite_or_zero = |v: f32| if v.is_finite() { v } else { 0.0 };
    let px = (finite_or_zero(rect.x) * scale).round();
    let py = (finite_or_zero(rect.y) * scale).round();
    let pw = (finite_or_zero(rect.width).max(0.0) * scale)
        .round()
        .max(1.0);
    let ph = (finite_or_zero(rect.height).max(0.0) * scale)
        .round()
        .max(1.0);
    [px, py, pw, ph]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_f16(bits: u16) -> f32 {
        let sign = if (bits & 0x8000) != 0 { -1.0 } else { 1.0 };
        let exp = ((bits >> 10) & 0x1F) as i32;
        let mant = (bits & 0x03FF) as u32;
        if exp == 0 {
            if mant == 0 {
                return sign * 0.0;
            }
            return sign * (mant as f32 / 1024.0) * 2.0_f32.powi(-14);
        }
        sign * (1.0 + mant as f32 / 1024.0) * 2.0_f32.powi(exp - 15)
    }

    #[test]
    fn test_srgb_linear_roundtrip_and_golden_midpoint() {
        assert_eq!(srgb_to_linear(0.0), 0.0);
        assert_eq!(srgb_to_linear(1.0), 1.0);
        assert!((srgb_to_linear(0.5) - 0.214_041_14).abs() < 1e-5);
        assert!((linear_to_srgb(0.5) - 0.735_356_9).abs() < 1e-5);
        for v in [0.0_f32, 0.04, 0.2, 0.5, 0.85, 1.0] {
            assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-5);
        }
        assert_eq!(srgb_to_linear(f32::NAN), 0.0);
        assert_eq!(linear_to_srgb(f32::NEG_INFINITY), 0.0);
    }

    #[test]
    fn test_premul_srgb_conversion_avoids_dark_fringe_and_clamps_overflow() {
        // White icon pixel at 50% alpha in premultiplied sRGB is [128, 128, 128, 128].
        // Correct linear premul must be [~0.502, ~0.502, ~0.502, ~0.502], NOT ~0.216.
        let lin = premul_srgb_to_linear_premul([128, 128, 128, 128]);
        assert!((lin[0] - 128.0 / 255.0).abs() < 1e-3);
        assert!((lin[3] - 128.0 / 255.0).abs() < 1e-3);

        // Rounding overflow guard: c_u8 > a_u8 must clamp strictly to 1.0.
        assert_eq!(unpremultiply_srgb_byte(255, 10), 1.0);
        assert_eq!(unpremultiply_srgb_byte(128, 0), 0.0);
        assert_eq!(premul_srgb_to_linear_premul([255, 255, 255, 0]), [0.0; 4]);
        assert_eq!(
            premul_srgb_to_straight_srgb([255, 128, 64, 10]),
            [255, 255, 255, 10]
        );
        assert_eq!(premul_srgb_to_straight_srgb([200, 100, 50, 0]), [0; 4]);
    }

    #[test]
    fn test_premultiplied_tint_scales_rgb_by_tint_alpha() {
        let out = apply_premultiplied_tint([0.8, 0.4, 0.2, 0.8], [0.5, 1.0, 0.5, 0.5]);
        assert!((out[0] - 0.2).abs() < 1e-6);
        assert!((out[1] - 0.2).abs() < 1e-6);
        assert!((out[2] - 0.05).abs() < 1e-6);
        assert!((out[3] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn test_f32_to_f16_bits_accuracy_and_non_finite_safety() {
        for v in [0.0_f32, 0.25, 0.5, 1.0, 0.125, -1.0] {
            let decoded = decode_f16(f32_to_f16_bits(v));
            assert!((decoded - v).abs() < 1e-3, "v={v} decoded={decoded}");
        }
        assert_eq!(f32_to_f16_bits(f32::NAN), 0);
        assert_eq!(f32_to_f16_bits(f32::INFINITY), 0);
        assert_eq!(f32_to_f16_bits(100_000.0), 0x7BFF);
    }

    #[test]
    fn test_snap_icon_rect_physical_rounds_origin_and_guards_bad_inputs() {
        assert_eq!(
            snap_icon_rect_physical(Rect::new(12.4, 40.7, 16.0, 16.0), 1.0),
            [12.0, 41.0, 16.0, 16.0]
        );
        assert_eq!(
            snap_icon_rect_physical(Rect::new(10.0, 20.0, 16.0, 16.0), 1.25),
            [13.0, 25.0, 20.0, 20.0]
        );
        assert_eq!(
            snap_icon_rect_physical(Rect::new(f32::NAN, 5.4, -4.0, 0.0), -2.0),
            [0.0, 5.0, 1.0, 1.0]
        );
    }
}
