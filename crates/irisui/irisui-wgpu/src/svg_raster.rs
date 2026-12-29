// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe-Rust CPU SVG rasterizer backed by `resvg` and `tiny-skia`.
//!
//! Renders standalone SVG icons into exact physical pixel dimensions using aspect-preserving
//! `fit-contain` centering, then converts `tiny-skia`'s premultiplied sRGB bytes into either:
//! - **Path B (`LinearPremulF16`):** clamped unpremultiply -> `srgb_to_linear` -> premultiply -> f16 bits
//! - **Path A fallback (`StraightSrgbFallback`):** clamped unpremultiply -> straight sRGB RGBA8 bytes

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};

use crate::color_space::{
    f32_to_f16_bits, premul_srgb_to_linear_premul, premul_srgb_to_straight_srgb,
};
use crate::icon_pipeline::IconAtlasFormat;

/// Encoded pixel buffer returned by [`rasterize_svg_for_atlas`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterizedIcon {
    /// Output width in physical pixels.
    pub width: u32,
    /// Output height in physical pixels.
    pub height: u32,
    /// Packed bytes matching the target [`IconAtlasFormat`] (`8 B/px` for f16, `4 B/px` for RGBA8).
    pub bytes: Vec<u8>,
}

/// Computes an aspect-ratio-preserving `fit-contain` centered transform mapping `src_w x src_h`
/// inside `dst_w x dst_h` without clipping or stretching.
#[inline]
#[must_use]
pub fn compute_fit_contain_transform(src_w: f32, src_h: f32, dst_w: f32, dst_h: f32) -> Transform {
    if !(src_w.is_finite() && src_h.is_finite() && dst_w.is_finite() && dst_h.is_finite())
        || src_w <= 0.0
        || src_h <= 0.0
        || dst_w <= 0.0
        || dst_h <= 0.0
    {
        return Transform::identity();
    }
    let scale = (dst_w / src_w).min(dst_h / src_h);
    let tx = (dst_w - src_w * scale) * 0.5;
    let ty = (dst_h - src_h * scale) * 0.5;
    Transform::from_scale(scale, scale).post_translate(tx, ty)
}

/// Rasterizes UTF-8 SVG bytes into a premultiplied sRGB `tiny-skia` [`Pixmap`] with `fit-contain`
/// centering. Returns `None` on empty/malformed SVG input or zero target dimensions.
#[must_use]
pub fn rasterize_svg_pixmap(svg_bytes: &[u8], px_w: u32, px_h: u32) -> Option<Pixmap> {
    if svg_bytes.is_empty() || px_w == 0 || px_h == 0 {
        return None;
    }
    let tree = Tree::from_data(svg_bytes, &Options::default(), &Resolvers::default()).ok()?;
    let size = tree.size();
    let mut pixmap = Pixmap::new(px_w, px_h)?;
    let transform =
        compute_fit_contain_transform(size.width(), size.height(), px_w as f32, px_h as f32);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(pixmap)
}

/// Rasterizes `svg_bytes` into encoded GPU upload bytes matching `format` (`LinearPremulF16` or
/// `StraightSrgbFallback`).
#[must_use]
pub fn rasterize_svg_for_atlas(
    svg_bytes: &[u8],
    px_w: u32,
    px_h: u32,
    format: IconAtlasFormat,
) -> Option<RasterizedIcon> {
    let pixmap = rasterize_svg_pixmap(svg_bytes, px_w, px_h)?;
    let raw = pixmap.data();
    let pixel_count = (px_w as usize).checked_mul(px_h as usize)?;

    let bytes = match format {
        IconAtlasFormat::LinearPremulF16 => {
            let mut out = Vec::with_capacity(pixel_count * 8);
            for px in raw.as_chunks::<4>().0 {
                let lin = premul_srgb_to_linear_premul(*px);
                for ch in lin {
                    out.extend_from_slice(&f32_to_f16_bits(ch).to_le_bytes());
                }
            }
            out
        }
        IconAtlasFormat::StraightSrgbFallback => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for px in raw.as_chunks::<4>().0 {
                let straight = premul_srgb_to_straight_srgb(*px);
                out.extend_from_slice(&straight);
            }
            out
        }
    };

    Some(RasterizedIcon {
        width: px_w,
        height: px_h,
        bytes,
    })
}

/// Rasterizes `svg_bytes` to straight-alpha sRGB RGBA8 bytes (`4 B/px`) suitable for mipmapped
/// `Rgba8UnormSrgb` textures such as thumbnails or 3D viewport billboards.
#[must_use]
pub fn rasterize_svg_straight_srgb(svg_bytes: &[u8], px_w: u32, px_h: u32) -> Option<Vec<u8>> {
    rasterize_svg_for_atlas(svg_bytes, px_w, px_h, IconAtlasFormat::StraightSrgbFallback)
        .map(|icon| icon.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_RECT_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect x="2" y="2" width="12" height="12" fill="#ffffff"/></svg>"##;
    const WIDE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16" viewBox="0 0 32 16"><rect x="0" y="0" width="32" height="16" fill="#ffffff"/></svg>"##;

    #[test]
    fn test_rasterize_svg_produces_exact_byte_sizes_for_both_formats() {
        let f16 = rasterize_svg_for_atlas(TEST_RECT_SVG, 16, 16, IconAtlasFormat::LinearPremulF16)
            .expect("f16 raster");
        assert_eq!((f16.width, f16.height), (16, 16));
        assert_eq!(f16.bytes.len(), 16 * 16 * 8);

        // Center pixel (8, 8) must be opaque white -> f16 1.0 (0x3C00) in all 4 channels.
        let center_off = (8 * 16 + 8) * 8;
        assert_eq!(
            &f16.bytes[center_off..center_off + 8],
            &[0x00, 0x3C, 0x00, 0x3C, 0x00, 0x3C, 0x00, 0x3C]
        );
        // Corner pixel (0, 0) must stay transparent zero.
        assert_eq!(&f16.bytes[0..8], &[0u8; 8]);

        let srgb =
            rasterize_svg_for_atlas(TEST_RECT_SVG, 16, 16, IconAtlasFormat::StraightSrgbFallback)
                .expect("srgb raster");
        assert_eq!(srgb.bytes.len(), 16 * 16 * 4);
        let center_srgb = (8 * 16 + 8) * 4;
        assert_eq!(
            &srgb.bytes[center_srgb..center_srgb + 4],
            &[255, 255, 255, 255]
        );
        assert_eq!(&srgb.bytes[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn test_fit_contain_preserves_aspect_ratio_for_non_square_svg() {
        let rgba = rasterize_svg_straight_srgb(WIDE_SVG, 20, 20).expect("wide svg");
        // Wide 2:1 rect centered inside 20x20 occupies y in [5..15), leaving top row transparent.
        assert_eq!(rgba[10 * 4 + 3], 0);
        assert_eq!(rgba[(10 * 20 + 10) * 4 + 3], 255);
        assert_eq!(rgba[(19 * 20 + 10) * 4 + 3], 0);
    }

    #[test]
    fn test_rasterize_svg_rejects_empty_malformed_and_zero_size() {
        assert!(rasterize_svg_pixmap(&[], 16, 16).is_none());
        assert!(rasterize_svg_pixmap(b"<not-valid-xml", 16, 16).is_none());
        assert!(rasterize_svg_pixmap(TEST_RECT_SVG, 0, 16).is_none());
        assert!(rasterize_svg_pixmap(TEST_RECT_SVG, 16, 0).is_none());
        let identity = compute_fit_contain_transform(0.0, 10.0, 16.0, 16.0);
        assert_eq!(identity, Transform::identity());
    }
}
