// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure CPU RGBA8 image similarity (`SSIM`) and per-pixel regression comparator used by
//! offscreen `wgpu` golden-image verification suites.

use std::fmt;

/// Structural similarity report produced by [`compare_rgba8_images`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageDiffReport {
    /// Structural Similarity Index (`SSIM`) computed over Rec.709 luminance (`<= 1.0`; `1.0` = identical).
    pub ssim: f64,
    /// Maximum absolute single-channel delta across all RGBA bytes (`0..=255`).
    pub max_channel_diff: u8,
    /// Number of pixels whose maximum RGBA channel delta exceeded `channel_tolerance`.
    pub differing_pixels: usize,
    /// Total pixel count evaluated (`width * height`).
    pub total_pixels: usize,
    /// Mean absolute error across all RGBA channels (`0.0..=255.0`).
    pub mean_abs_error: f64,
}

/// Errors emitted when validating input image buffers for [`compare_rgba8_images`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageCompareError {
    /// Image dimensions were zero (`width == 0 || height == 0`).
    EmptyImage,
    /// One or both RGBA8 buffers did not match `width * height * 4` bytes.
    SizeMismatch,
}

impl fmt::Display for ImageCompareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyImage => f.write_str("image dimensions must be non-zero"),
            Self::SizeMismatch => f.write_str("image buffer length does not match width*height*4"),
        }
    }
}

impl std::error::Error for ImageCompareError {}

#[inline]
fn rgba_luma_255(px: &[u8; 4]) -> f64 {
    0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2])
}

/// Computes luminance `SSIM`, max channel diff, differing pixel count, and MAE between two RGBA8
/// images of identical `(width, height)`.
///
/// Uses standard stability constants `C1 = (0.01 * 255)^2` and `C2 = (0.03 * 255)^2`.
///
/// # Errors
/// Returns [`ImageCompareError::EmptyImage`] for zero dimensions or
/// [`ImageCompareError::SizeMismatch`] when buffer byte counts disagree.
pub fn compare_rgba8_images(
    a: &[u8],
    b: &[u8],
    width: u32,
    height: u32,
    channel_tolerance: u8,
) -> Result<ImageDiffReport, ImageCompareError> {
    let total_pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or(ImageCompareError::SizeMismatch)?;
    if total_pixels == 0 {
        return Err(ImageCompareError::EmptyImage);
    }
    let expected_bytes = total_pixels
        .checked_mul(4)
        .ok_or(ImageCompareError::SizeMismatch)?;
    if a.len() != expected_bytes || b.len() != expected_bytes {
        return Err(ImageCompareError::SizeMismatch);
    }

    let mut max_channel_diff = 0_u8;
    let mut differing_pixels = 0_usize;
    let mut abs_error_sum = 0_u64;
    let mut sum_x = 0.0_f64;
    let mut sum_y = 0.0_f64;

    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let mut px_max = 0_u8;
        for ch in 0..4 {
            let d = pa[ch].abs_diff(pb[ch]);
            abs_error_sum += u64::from(d);
            if d > px_max {
                px_max = d;
            }
        }
        if px_max > max_channel_diff {
            max_channel_diff = px_max;
        }
        if px_max > channel_tolerance {
            differing_pixels += 1;
        }
        sum_x += rgba_luma_255(pa);
        sum_y += rgba_luma_255(pb);
    }

    let n = total_pixels as f64;
    let mean_x = sum_x / n;
    let mean_y = sum_y / n;

    let mut var_x = 0.0_f64;
    let mut var_y = 0.0_f64;
    let mut cov_xy = 0.0_f64;
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let dx = rgba_luma_255(pa) - mean_x;
        let dy = rgba_luma_255(pb) - mean_y;
        var_x += dx * dx;
        var_y += dy * dy;
        cov_xy += dx * dy;
    }
    var_x /= n;
    var_y /= n;
    cov_xy /= n;

    const C1: f64 = (0.01 * 255.0) * (0.01 * 255.0);
    const C2: f64 = (0.03 * 255.0) * (0.03 * 255.0);
    let numerator = (2.0 * mean_x * mean_y + C1) * (2.0 * cov_xy + C2);
    let denominator = (mean_x * mean_x + mean_y * mean_y + C1) * (var_x + var_y + C2);
    let ssim = if denominator.abs() > 1e-12 {
        (numerator / denominator).clamp(-1.0, 1.0)
    } else {
        1.0
    };

    Ok(ImageDiffReport {
        ssim,
        max_channel_diff,
        differing_pixels,
        total_pixels,
        mean_abs_error: (abs_error_sum as f64) / (expected_bytes as f64),
    })
}
