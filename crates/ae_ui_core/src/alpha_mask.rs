// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! CPU-side 1-bit bit-packed alpha hit-test masks built strictly from opt-in CPU texture decoding
//! or offline `ae_export` cook caches (`AssetMeta::generate_alpha_hit_mask`), guaranteeing zero
//! runtime GPU readbacks.

use ae_plugin_api::AssetGuid;
use std::collections::BTreeMap;

/// Compact 1-bit per pixel bit-packed hit mask sampled in $O(1)$ CPU time during UI hit-testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuAlphaHitMask {
    width: u32,
    height: u32,
    threshold_u8: u8,
    words: Vec<u64>,
}

impl CpuAlphaHitMask {
    /// Builds a packed 1-bit mask from raw CPU `RGBA8` pixels using normalized `threshold` in `[0.0, 1.0]`.
    ///
    /// Returns `None` on zero dimensions, arithmetic overflow, buffer length mismatch, or `NaN` threshold.
    #[must_use]
    pub fn from_rgba8(width: u32, height: u32, rgba: &[u8], threshold: f32) -> Option<Self> {
        if width == 0 || height == 0 || !threshold.is_finite() {
            return None;
        }
        let pixel_count = (width as usize).checked_mul(height as usize)?;
        let expected_bytes = pixel_count.checked_mul(4)?;
        if rgba.len() < expected_bytes {
            return None;
        }
        let clamped_t = threshold.clamp(0.0, 1.0);
        let threshold_u8 = (clamped_t * 255.0).round() as u8;
        let word_count = pixel_count.div_ceil(64);
        let mut words = vec![0u64; word_count];

        for (idx, chunk) in rgba[..expected_bytes].as_chunks::<4>().0.iter().enumerate() {
            if chunk[3] >= threshold_u8 && !(threshold_u8 == 0 && chunk[3] == 0) {
                words[idx / 64] |= 1u64 << (idx % 64);
            }
        }
        Some(Self {
            width,
            height,
            threshold_u8,
            words,
        })
    }

    /// Returns mask width in texels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Returns mask height in texels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Returns the quantized `[0..=255]` alpha cutoff used when packing this mask.
    #[must_use]
    pub const fn threshold_u8(&self) -> u8 {
        self.threshold_u8
    }

    /// Samples normalized texture coordinates `(u, v)` in $O(1)$ time with zero allocation.
    ///
    /// Returns `false` if `(u, v)` is non-finite or outside `[0.0, 1.0]`.
    #[must_use]
    pub fn sample_uv(&self, u: f32, v: f32) -> bool {
        if !u.is_finite()
            || !v.is_finite()
            || !(0.0..=1.0).contains(&u)
            || !(0.0..=1.0).contains(&v)
        {
            return false;
        }
        let tx = ((u * self.width as f32).floor() as u32).min(self.width - 1);
        let ty = ((v * self.height as f32).floor() as u32).min(self.height - 1);
        let idx = (ty as usize) * (self.width as usize) + (tx as usize);
        let word = self.words[idx / 64];
        (word & (1u64 << (idx % 64))) != 0
    }
}

/// CPU-only registry storing opt-in pre-baked [`CpuAlphaHitMask`]s keyed by [`AssetGuid`].
#[derive(Debug, Clone, Default)]
pub struct CpuAlphaHitMaskRegistry {
    masks: BTreeMap<AssetGuid, CpuAlphaHitMask>,
}

impl CpuAlphaHitMaskRegistry {
    /// Creates an empty alpha hit-mask registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces the CPU alpha mask for `asset_guid`.
    pub fn insert(&mut self, asset_guid: AssetGuid, mask: CpuAlphaHitMask) {
        self.masks.insert(asset_guid, mask);
    }

    /// Samples the pre-baked CPU alpha mask for `asset_guid` at `(u, v)`, returning `true`
    /// (pass-through hit) when no opt-in mask is registered or `u/v` hits an opaque texel.
    #[must_use]
    pub fn test_hit_or_default(&self, asset_guid: AssetGuid, u: f32, v: f32) -> bool {
        self.masks
            .get(&asset_guid)
            .is_none_or(|mask| mask.sample_uv(u, v))
    }

    /// Removes any stored mask for `asset_guid`.
    pub fn remove(&mut self, asset_guid: AssetGuid) -> Option<CpuAlphaHitMask> {
        self.masks.remove(&asset_guid)
    }

    /// Returns count of registered CPU hit masks.
    #[must_use]
    pub fn len(&self) -> usize {
        self.masks.len()
    }

    /// Returns `true` when zero masks are cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.masks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cpu_alpha_hit_mask_bit_packing_and_negative_inputs() {
        // 2x2 RGBA8 image:
        // (0,0) alpha=0, (1,0) alpha=255
        // (0,1) alpha=128, (1,1) alpha=10
        let rgba = [
            0, 0, 0, 0, // (0,0)
            255, 0, 0, 255, // (1,0)
            0, 255, 0, 128, // (0,1)
            0, 0, 255, 10, // (1,1)
        ];
        let mask = CpuAlphaHitMask::from_rgba8(2, 2, &rgba, 0.5).expect("valid mask");
        assert!(!mask.sample_uv(0.25, 0.25)); // (0,0) transparent
        assert!(mask.sample_uv(0.75, 0.25)); // (1,0) opaque
        assert!(mask.sample_uv(0.25, 0.75)); // (0,1) alpha 128 >= 128
        assert!(!mask.sample_uv(0.75, 0.75)); // (1,1) too faint

        // Negative bounds: NaN/OOB UV & truncated pixel buffers rejected cleanly
        assert!(!mask.sample_uv(f32::NAN, 0.5));
        assert!(!mask.sample_uv(1.5, 0.5));
        assert!(CpuAlphaHitMask::from_rgba8(0, 2, &rgba, 0.5).is_none());
        assert!(CpuAlphaHitMask::from_rgba8(2, 2, &rgba[..4], 0.5).is_none());
        assert!(CpuAlphaHitMask::from_rgba8(2, 2, &rgba, f32::NAN).is_none());
    }
}
