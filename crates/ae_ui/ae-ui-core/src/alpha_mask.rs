// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! CPU-side 1-bit bit-packed alpha hit-test masks built strictly from opt-in CPU texture decoding
//! or offline `ae_export` cook caches (`AssetMeta::generate_alpha_hit_mask`), guaranteeing zero
//! runtime GPU readbacks.

use ae_plugin_api::AssetGuid;
use std::collections::BTreeMap;

/// Four-byte magic identifying offline baked 1-bit alpha hit-mask payloads (`.hitmask`).
pub const ALPHA_HIT_MASK_MAGIC: [u8; 4] = *b"AEHM";

/// Current binary schema version for [`CpuAlphaHitMask::encode_binary`].
pub const ALPHA_HIT_MASK_VERSION: u32 = 1;

/// Fixed byte length of the serialized [`CpuAlphaHitMask`] header.
const ALPHA_HIT_MASK_HEADER_BYTES: usize = 20;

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

    /// Returns count of packed 64-bit mask words.
    #[must_use]
    pub const fn encoded_byte_len(&self) -> usize {
        ALPHA_HIT_MASK_HEADER_BYTES + self.words.len() * 8
    }

    /// Returns the deterministic companion virtual path used inside `.aepak` archives.
    #[must_use]
    pub fn companion_virtual_path(texture_virtual_path: &str) -> String {
        format!("{texture_virtual_path}.hitmask")
    }

    /// Encodes this bit-packed mask into a deterministic little-endian binary blob.
    ///
    /// Layout: `AEHM` (4B) | `version` (`u32`) | `width` (`u32`) | `height` (`u32`) |
    /// `threshold_u8` (`u8`) | reserved (`3B`) | `words` (`u64 LE * N`).
    #[must_use]
    pub fn encode_binary(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_byte_len());
        out.extend_from_slice(&ALPHA_HIT_MASK_MAGIC);
        out.extend_from_slice(&ALPHA_HIT_MASK_VERSION.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.push(self.threshold_u8);
        out.extend_from_slice(&[0, 0, 0]);
        for word in &self.words {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out
    }

    /// Decodes a binary blob produced by [`Self::encode_binary`].
    ///
    /// Returns `None` on wrong magic/version, zero dimensions, arithmetic overflow, or truncated
    /// / mismatched payload byte length.
    #[must_use]
    pub fn decode_binary(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < ALPHA_HIT_MASK_HEADER_BYTES {
            return None;
        }
        if bytes[0..4] != ALPHA_HIT_MASK_MAGIC {
            return None;
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        if version != ALPHA_HIT_MASK_VERSION {
            return None;
        }
        let width = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
        let height = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
        if width == 0 || height == 0 {
            return None;
        }
        let threshold_u8 = bytes[16];
        let pixel_count = (width as usize).checked_mul(height as usize)?;
        let word_count = pixel_count.div_ceil(64);
        let expected_payload = word_count.checked_mul(8)?;
        let expected_total = ALPHA_HIT_MASK_HEADER_BYTES.checked_add(expected_payload)?;
        if bytes.len() != expected_total {
            return None;
        }
        let mut words = Vec::with_capacity(word_count);
        for chunk in bytes[ALPHA_HIT_MASK_HEADER_BYTES..].as_chunks::<8>().0 {
            words.push(u64::from_le_bytes(*chunk));
        }
        Some(Self {
            width,
            height,
            threshold_u8,
            words,
        })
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

    #[test]
    fn test_cpu_alpha_hit_mask_binary_round_trip_and_rejection() {
        let rgba = [
            0, 0, 0, 0, // (0,0)
            255, 0, 0, 255, // (1,0)
            0, 255, 0, 200, // (0,1)
            0, 0, 255, 40, // (1,1)
        ];
        let mask = CpuAlphaHitMask::from_rgba8(2, 2, &rgba, 0.5).expect("valid mask");
        let encoded = mask.encode_binary();
        assert_eq!(encoded.len(), mask.encoded_byte_len());

        let decoded = CpuAlphaHitMask::decode_binary(&encoded).expect("decode mask");
        assert_eq!(decoded, mask);
        assert_eq!(
            CpuAlphaHitMask::companion_virtual_path("Content/ui/btn.png"),
            "Content/ui/btn.png.hitmask"
        );

        // Reject wrong magic, wrong version, zero dims, truncation, and trailing bytes.
        let mut bad_magic = encoded.clone();
        bad_magic[0] = b'X';
        assert!(CpuAlphaHitMask::decode_binary(&bad_magic).is_none());

        let mut bad_ver = encoded.clone();
        bad_ver[4..8].copy_from_slice(&99u32.to_le_bytes());
        assert!(CpuAlphaHitMask::decode_binary(&bad_ver).is_none());

        let mut zero_w = encoded.clone();
        zero_w[8..12].copy_from_slice(&0u32.to_le_bytes());
        assert!(CpuAlphaHitMask::decode_binary(&zero_w).is_none());

        assert!(CpuAlphaHitMask::decode_binary(&encoded[..encoded.len() - 1]).is_none());
        let mut extra = encoded;
        extra.push(0);
        assert!(CpuAlphaHitMask::decode_binary(&extra).is_none());
    }
}
