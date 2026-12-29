// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Optional pure-CPU SVG rasterizer and linear-light mipmap generator (`feature = "svg-raster"`).
//!
//! Keeps `ae_icons` zero-dependency by default while allowing headless or 3D viewport crates such
//! as `ae_gizmos_render` to share one authoritative `resvg` + linear-space downsampling path.

/// Converts a normalized sRGB channel (`0.0..=1.0`) to linear light (IEC 61966-2-1).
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

/// Converts a normalized linear-light channel (`0.0..=1.0`) back to sRGB (IEC 61966-2-1).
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

/// Rasterizes UTF-8 SVG bytes into straight-alpha sRGB RGBA8 bytes using `fit-contain` centering.
///
/// Returns `None` on empty/malformed SVG input or zero target dimensions.
#[must_use]
pub fn rasterize_svg_straight_srgb(svg_bytes: &[u8], px_w: u32, px_h: u32) -> Option<Vec<u8>> {
    if svg_bytes.is_empty() || px_w == 0 || px_h == 0 {
        return None;
    }
    let tree = resvg::usvg::Tree::from_data(
        svg_bytes,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )
    .ok()?;
    let src = tree.size();
    if src.width() <= 0.0 || src.height() <= 0.0 {
        return None;
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px_w, px_h)?;
    let scale = (px_w as f32 / src.width()).min(px_h as f32 / src.height());
    let tx = (px_w as f32 - src.width() * scale) * 0.5;
    let ty = (px_h as f32 - src.height() * scale) * 0.5;
    let xform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, xform, &mut pixmap.as_mut());

    let pixel_count = (px_w as usize).checked_mul(px_h as usize)?;
    let mut out = Vec::with_capacity(pixel_count * 4);
    for px in pixmap.data().as_chunks::<4>().0 {
        if px[3] == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            let unpre = |c: u8| -> u8 {
                ((f32::from(c) / f32::from(px[3])).clamp(0.0, 1.0) * 255.0).round() as u8
            };
            out.extend_from_slice(&[unpre(px[0]), unpre(px[1]), unpre(px[2]), px[3]]);
        }
    }
    Some(out)
}

/// Downsamples a straight-alpha sRGB RGBA8 buffer by 2x using alpha-weighted linear-light averaging.
pub fn downsample_rgba_2x2(src: &[u8], src_w: u32, src_h: u32, dst: &mut Vec<u8>) -> (u32, u32) {
    dst.clear();
    if src_w == 0 || src_h == 0 || src.len() < (src_w as usize) * (src_h as usize) * 4 {
        return (0, 0);
    }
    let next_w = (src_w / 2).max(1);
    let next_h = (src_h / 2).max(1);
    dst.reserve((next_w as usize) * (next_h as usize) * 4);

    for ny in 0..next_h {
        let y0 = ny * 2;
        let y1 = (y0 + 1).min(src_h - 1);
        for nx in 0..next_w {
            let x0 = nx * 2;
            let x1 = (x0 + 1).min(src_w - 1);
            let offsets = [
                ((y0 * src_w + x0) * 4) as usize,
                ((y0 * src_w + x1) * 4) as usize,
                ((y1 * src_w + x0) * 4) as usize,
                ((y1 * src_w + x1) * 4) as usize,
            ];

            let mut rgb_sum = [0.0_f64; 3];
            let mut alpha_sum = 0.0_f64;
            for off in offsets {
                let a = f64::from(src[off + 3]) / 255.0;
                alpha_sum += a;
                rgb_sum[0] += f64::from(srgb_to_linear(f32::from(src[off]) / 255.0)) * a;
                rgb_sum[1] += f64::from(srgb_to_linear(f32::from(src[off + 1]) / 255.0)) * a;
                rgb_sum[2] += f64::from(srgb_to_linear(f32::from(src[off + 2]) / 255.0)) * a;
            }
            if alpha_sum > 0.0 {
                let enc = |s: f64| -> u8 {
                    (linear_to_srgb((s / alpha_sum) as f32) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8
                };
                dst.push(enc(rgb_sum[0]));
                dst.push(enc(rgb_sum[1]));
                dst.push(enc(rgb_sum[2]));
                dst.push(((alpha_sum / 4.0) * 255.0).round().clamp(0.0, 255.0) as u8);
            } else {
                dst.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }

    (next_w, next_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_downsample_rgba_2x2_weights_rgb_by_alpha_and_linear_light() {
        let src = [
            255, 0, 0, 255, 255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 0,
        ];
        let mut dst = Vec::new();
        assert_eq!(downsample_rgba_2x2(&src, 2, 2, &mut dst), (1, 1));
        assert_eq!(dst, vec![255, 0, 0, 64]);

        let bw = [
            0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255,
        ];
        assert_eq!(downsample_rgba_2x2(&bw, 2, 2, &mut dst), (1, 1));
        assert!((dst[0] as i32 - 188).abs() <= 1);
        assert_eq!(downsample_rgba_2x2(&[], 0, 0, &mut dst), (0, 0));
        assert_eq!(downsample_rgba_2x2(&[0u8; 4], 2, 2, &mut dst), (0, 0));
    }

    #[test]
    fn test_rasterize_svg_straight_srgb_handles_valid_and_invalid_inputs() {
        let ok = rasterize_svg_straight_srgb(crate::IconId::Light.svg_bytes(), 32, 32)
            .expect("light svg");
        assert_eq!(ok.len(), 32 * 32 * 4);
        assert!(ok.as_chunks::<4>().0.iter().any(|px| px[3] > 200));
        assert!(rasterize_svg_straight_srgb(&[], 32, 32).is_none());
        assert!(rasterize_svg_straight_srgb(crate::IconId::Light.svg_bytes(), 0, 32).is_none());
    }
}
