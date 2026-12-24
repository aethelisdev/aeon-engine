// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Mask shape descriptors and CSS-compatible filter stack components for UI elements (`U4.2a`).

use serde::{Deserialize, Serialize};

/// Geometric or alpha-sampled clipping shape applied to a UI container subtree.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum UiMaskShape {
    /// Axis-aligned or layer-transformed sharp rectangle mask.
    #[default]
    Rect,
    /// Analytical signed-distance rounded rectangle using [`UiMask::corner_radius`].
    RoundedRect,
    /// Analytical ellipse/circle inscribed inside the resolved element bounds.
    Circle,
    /// Arbitrary texture mask reading the alpha channel (`threshold = None` enables soft feathering).
    AlphaTexture {
        /// External texture handle registered in `UiTextureRegistry`.
        texture_id: u64,
        /// Optional hard alpha cutoff (`0.0..=1.0`); `None` samples soft feather coverage directly.
        threshold: Option<f32>,
        /// Inverts mask visibility (`1.0 - mask_alpha`) for cutout effects.
        inverted: bool,
        /// Soft transition width around `0.5` in logical pixels (`0.0` = sharp alpha sampling).
        feather_px: f32,
    },
}

/// ECS clipping & masking component attached to a UI container entity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiMask {
    /// Clipping geometry or texture source.
    pub shape: UiMaskShape,
    /// Corner radius in logical pixels when [`Self::shape`] is [`UiMaskShape::RoundedRect`].
    pub corner_radius: f32,
    /// Uniform inset padding applied to mask bounds in logical pixels.
    pub padding: f32,
}

impl Default for UiMask {
    fn default() -> Self {
        Self {
            shape: UiMaskShape::Rect,
            corner_radius: 0.0,
            padding: 0.0,
        }
    }
}

/// Single post-process visual operation evaluated over an isolated UI layer surface or backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiFilterOp {
    /// Gaussian / Dual-Kawase blur pass over the isolated layer content (`radius_px >= 0.0`).
    Blur(f32),
    /// Linear RGB brightness multiplier (`1.0` = identity).
    Brightness(f32),
    /// Mid-gray contrast multiplier (`1.0` = identity).
    Contrast(f32),
    /// Rec.709 color saturation multiplier (`0.0` = grayscale, `1.0` = identity).
    Saturate(f32),
    /// Blurred offset silhouette composited beneath the layer content.
    DropShadow {
        /// Shadow offset `[dx, dy]` in logical pixels.
        offset: [f32; 2],
        /// Blur softness radius in logical pixels.
        blur_radius: f32,
        /// Linear RGBA shadow tint.
        color: [f32; 4],
    },
    /// Extended backdrop blur paired with tint color adjustments.
    BackdropFilter {
        /// Blur radius in logical pixels.
        blur_radius: f32,
        /// Backdrop brightness multiplier (`1.0` = identity).
        brightness: f32,
        /// Backdrop contrast multiplier (`1.0` = identity).
        contrast: f32,
        /// Backdrop saturation multiplier (`1.0` = identity).
        saturate: f32,
    },
}

/// Ordered CSS-style filter pipeline applied when compositing an isolated UI container.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiFilterStack {
    /// Sequential filter operations evaluated in order.
    pub ops: Vec<UiFilterOp>,
}

/// Layer blending and clipping metadata imported from layered raster/vector documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiLayerBlendMeta {
    /// 4-byte ASCII blend mode tag (for example `b"norm"`, `b"mul "`, `b"scrn"`).
    pub blend_mode: [u8; 4],
    /// `true` when the layer clips to the underlying base layer.
    pub clipping: bool,
}

impl Default for UiLayerBlendMeta {
    fn default() -> Self {
        Self {
            blend_mode: *b"norm",
            clipping: false,
        }
    }
}
