// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Linear Signed Distance Field Icon Conversion (`sdf_icon`)
//!
//! Automatically detects pure monochrome white silhouette icon tiles and converts them into
//! linear `R8Unorm` Euclidean signed distance fields using the `O(W·H)` separable parabolic
//! envelope transform (Felzenszwalb & Huttenlocher). Multi-color and shaded icons remain on
//! the standard sRGB mipmapped RGBA atlas untouched.

/// Default signed distance spread in atlas texels spanning `[-spread, +spread]` across `[0, 1]`.
pub const ICON_SDF_SPREAD_TEXELS: f32 = 4.0;

/// Large finite squared-distance sentinel used by the 1D parabolic envelope transform.
const INF_DIST_SQ: f32 = 1.0e20;

/// Returns `true` when `rgba` represents a pure white monochrome silhouette with both visible
/// foreground and transparent background pixels suitable for SDF conversion.
///
/// Shaded greyscale bevels, multi-color icons, solid opaque tiles, and empty tiles return `false`
/// so they continue rendering through the standard sRGB RGBA mipmapped texture array.
#[must_use]
pub fn is_monochrome_white_tile(rgba: &[u8], width: u32, height: u32) -> bool {
    let pixel_count = match (width as usize).checked_mul(height as usize) {
        Some(n) if n > 0 => n,
        _ => return false,
    };
    let Some(byte_len) = pixel_count.checked_mul(4) else {
        return false;
    };
    if rgba.len() < byte_len {
        return false;
    }

    let mut has_fg = false;
    let mut has_bg = false;
    for px in rgba[..byte_len].as_chunks::<4>().0 {
        let [r, g, b, a] = *px;
        if a >= 16 {
            has_fg = true;
            if r < 245 || g < 245 || b < 245 {
                return false;
            }
        } else {
            has_bg = true;
        }
    }
    has_fg && has_bg
}

/// Computes an `R8Unorm` Euclidean signed distance field from the alpha channel of `rgba`.
///
/// Value `128` (`0.5`) represents the exact silhouette boundary, values above `128` are inside
/// the icon, and values below `128` are outside, spanning `[-spread, +spread]` texels.
/// Returns an empty `Vec` on zero dimensions, truncated buffers, or non-finite/non-positive `spread`.
#[must_use]
pub fn generate_tile_sdf_r8(rgba: &[u8], width: u32, height: u32, spread: f32) -> Vec<u8> {
    if width == 0 || height == 0 || !spread.is_finite() || spread <= 0.0 {
        return Vec::new();
    }
    let w = width as usize;
    let h = height as usize;
    let Some(pixel_count) = w.checked_mul(h) else {
        return Vec::new();
    };
    let Some(byte_len) = pixel_count.checked_mul(4) else {
        return Vec::new();
    };
    if rgba.len() < byte_len {
        return Vec::new();
    }

    let mut outside_grid = vec![INF_DIST_SQ; pixel_count];
    let mut inside_grid = vec![INF_DIST_SQ; pixel_count];

    for (i, px) in rgba[..byte_len].as_chunks::<4>().0.iter().enumerate() {
        let alpha = f32::from(px[3]) / 255.0;
        if alpha >= 1.0 {
            outside_grid[i] = 0.0;
        } else if alpha <= 0.0 {
            inside_grid[i] = 0.0;
        } else {
            // Subpixel anti-aliased edge offset improves contour accuracy on diagonal strokes.
            let out_bias = (0.5 - alpha).max(0.0);
            let in_bias = (alpha - 0.5).max(0.0);
            outside_grid[i] = out_bias * out_bias;
            inside_grid[i] = in_bias * in_bias;
        }
    }

    edt_2d(&mut outside_grid, w, h);
    edt_2d(&mut inside_grid, w, h);

    let inv_double_spread = 0.5 / spread;
    let mut out = Vec::with_capacity(pixel_count);
    for i in 0..pixel_count {
        let dist_outside = outside_grid[i].sqrt();
        let dist_inside = inside_grid[i].sqrt();
        let signed_dist = dist_inside - dist_outside;
        let normalized = (0.5 + signed_dist * inv_double_spread).clamp(0.0, 1.0);
        out.push((normalized * 255.0).round() as u8);
    }
    out
}

/// Computes the exact squared 2D Euclidean Distance Transform in place (`O(w * h)`).
fn edt_2d(grid: &mut [f32], w: usize, h: usize) {
    let max_dim = w.max(h);
    let mut f = vec![0.0f32; max_dim];
    let mut d = vec![0.0f32; max_dim];
    let mut v = vec![0usize; max_dim];
    let mut z = vec![0.0f32; max_dim + 1];

    // Transform columns.
    for x in 0..w {
        for y in 0..h {
            f[y] = grid[y * w + x];
        }
        edt_1d(&f[..h], &mut d[..h], &mut v[..h], &mut z[..=h]);
        for y in 0..h {
            grid[y * w + x] = d[y];
        }
    }

    // Transform rows.
    for y in 0..h {
        let row = &mut grid[y * w..(y + 1) * w];
        f[..w].copy_from_slice(row);
        edt_1d(&f[..w], &mut d[..w], &mut v[..w], &mut z[..=w]);
        row.copy_from_slice(&d[..w]);
    }
}

/// Felzenszwalb–Huttenlocher 1D squared Euclidean distance transform.
fn edt_1d(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }

    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;

    for q in 1..n {
        let fq = f[q];
        let mut s = intersect_parabolas(q, fq, v[k], f[v[k]]);
        while k > 0 && s <= z[k] {
            k -= 1;
            s = intersect_parabolas(q, fq, v[k], f[v[k]]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }

    k = 0;
    for (q, dq) in d.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let delta = q as f32 - v[k] as f32;
        *dq = delta * delta + f[v[k]];
    }
}

#[inline]
fn intersect_parabolas(q: usize, fq: f32, r: usize, fr: f32) -> f32 {
    let qf = q as f32;
    let rf = r as f32;
    ((fq + qf * qf) - (fr + rf * rf)) / (2.0 * (qf - rf))
}

#[cfg(test)]
mod tests {
    use super::{ICON_SDF_SPREAD_TEXELS, generate_tile_sdf_r8, is_monochrome_white_tile};

    fn make_square_tile(size: u32, margin: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        for y in margin..size - margin {
            for x in margin..size - margin {
                let off = ((y * size + x) * 4) as usize;
                rgba[off] = rgb[0];
                rgba[off + 1] = rgb[1];
                rgba[off + 2] = rgb[2];
                rgba[off + 3] = 255;
            }
        }
        rgba
    }

    #[test]
    fn test_monochrome_detection_separates_white_from_shaded_and_empty() {
        let white_square = make_square_tile(16, 4, [255, 255, 255]);
        assert!(is_monochrome_white_tile(&white_square, 16, 16));

        let red_square = make_square_tile(16, 4, [230, 40, 40]);
        assert!(!is_monochrome_white_tile(&red_square, 16, 16));

        let grey_square = make_square_tile(16, 4, [180, 180, 180]);
        assert!(!is_monochrome_white_tile(&grey_square, 16, 16));

        let empty = vec![0u8; 16 * 16 * 4];
        assert!(!is_monochrome_white_tile(&empty, 16, 16));

        let solid = vec![255u8; 16 * 16 * 4];
        assert!(!is_monochrome_white_tile(&solid, 16, 16));
    }

    #[test]
    fn test_generate_tile_sdf_r8_sign_symmetry_and_invalid_inputs() {
        let size = 16u32;
        let rgba = make_square_tile(size, 4, [255, 255, 255]);
        let sdf = generate_tile_sdf_r8(&rgba, size, size, ICON_SDF_SPREAD_TEXELS);
        assert_eq!(sdf.len(), (size * size) as usize);

        let center = sdf[(8 * size + 8) as usize];
        let corner = sdf[0];
        let edge_in = sdf[(4 * size + 8) as usize];
        let edge_out = sdf[(3 * size + 8) as usize];
        assert!(center > 220, "center inside square must be high: {center}");
        assert!(corner < 40, "far corner outside must be low: {corner}");
        assert!(edge_in > edge_out, "inside edge must exceed outside edge");
        assert_eq!(
            sdf[(8 * size + 4) as usize],
            sdf[(8 * size + 11) as usize],
            "horizontal square edges should be symmetric"
        );

        assert!(generate_tile_sdf_r8(&rgba, 0, 16, 4.0).is_empty());
        assert!(generate_tile_sdf_r8(&rgba, 16, 16, 0.0).is_empty());
        assert!(generate_tile_sdf_r8(&rgba, 16, 16, f32::NAN).is_empty());
        assert!(generate_tile_sdf_r8(&[0u8; 4], 16, 16, 4.0).is_empty());
    }
}
