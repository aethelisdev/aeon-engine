// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Visual rendering, colors, shapes, bounding volumes, and lighting ECS components.

use serde::{Deserialize, Serialize};

slotmap::new_key_type! {
    /// Generational handle for assets stored in `AssetStorage`.
    pub struct AssetHandle;
}

impl AssetHandle {
    /// Returns the compact 32-bit slot identifier used for deterministic draw-batch sort keys.
    #[inline]
    #[must_use]
    pub fn as_ffi_u32(self) -> u32 {
        use slotmap::Key;
        self.data().as_ffi() as u32
    }

    /// Returns the full 64-bit `(index, version)` slot identifier for generation-safe caching.
    #[inline]
    #[must_use]
    pub fn as_ffi_u64(self) -> u64 {
        use slotmap::Key;
        self.data().as_ffi()
    }
}

/// Asset handle reference to a loaded 3D model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelId(pub AssetHandle);

/// Asset handle reference to a loaded 2D texture sprite.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteId(pub AssetHandle);

/// Marker component designating that an entity is currently hidden (not rendered).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden;

/// RGBA color component for entity material tinting.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    /// Creates a new `Color` with the given RGBA components.
    pub fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Returns a dark gray color `(0.2, 0.2, 0.2, 1.0)`.
    pub fn dark_gray() -> Self {
        Self {
            r: 0.2,
            g: 0.2,
            b: 0.2,
            a: 1.0,
        }
    }

    /// Returns a soft blue color `(0.4, 0.6, 0.8, 1.0)`.
    pub fn soft_blue() -> Self {
        Self {
            r: 0.4,
            g: 0.6,
            b: 0.8,
            a: 1.0,
        }
    }

    /// Returns pure white `(1.0, 1.0, 1.0, 1.0)`.
    pub fn white() -> Self {
        Self {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        }
    }

    /// Returns bright red `(1.0, 0.2, 0.2, 1.0)`.
    pub fn red() -> Self {
        Self {
            r: 1.0,
            g: 0.2,
            b: 0.2,
            a: 1.0,
        }
    }

    /// Returns bright green `(0.2, 1.0, 0.3, 1.0)`.
    pub fn green() -> Self {
        Self {
            r: 0.2,
            g: 1.0,
            b: 0.3,
            a: 1.0,
        }
    }

    /// Returns bright yellow `(1.0, 0.85, 0.1, 1.0)`.
    pub fn yellow() -> Self {
        Self {
            r: 1.0,
            g: 0.85,
            b: 0.1,
            a: 1.0,
        }
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::white()
    }
}

/// Built-in geometric shape type for primitive entity rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    Triangle,
    #[default]
    Cube,
    Sphere,
    Cylinder,
    Capsule,
    Torus,
}

/// Bounding sphere radius for broad-phase frustum culling.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingRadius(pub f32);

impl Default for BoundingRadius {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Axis-Aligned Bounding Box for spatial queries and selection.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Default for BoundingBox {
    fn default() -> Self {
        Self {
            min: [-0.5, -0.5, -0.5],
            max: [0.5, 0.5, 0.5],
        }
    }
}

/// Planar drawing strategy controlling quad scaling and texture repetition on [`SpriteRenderer`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum SpriteDrawMode {
    /// Renders a single scaled quad (`size * Scale.xy`) sampling the normalized `uv_rect`.
    #[default]
    Simple,
    /// Renders a 9-slice mesh preserving edge margins (`[left, bottom, right, top]`) in local
    /// sprite units, scaling borders proportionally whenever target `size` is smaller than combined
    /// margins so inner quads never invert.
    Sliced {
        /// Border margins `[left, bottom, right, top]` in local sprite units (`>= 0.0`).
        borders: [f32; 4],
    },
    /// Repeats texture sampling across `size` inside the fragment shader using continuous derivatives.
    Tiled,
}

impl SpriteDrawMode {
    /// Constructs a [`Self::Sliced`] mode from explicit `[left, bottom, right, top]` margins.
    #[must_use]
    pub const fn sliced(left: f32, bottom: f32, right: f32, top: f32) -> Self {
        Self::Sliced {
            borders: [left, bottom, right, top],
        }
    }

    /// Computes proportional clamped 9-slice border thickness `[left, bottom, right, top]`
    /// for target box dimensions `size`, preventing inverted/negative center regions when
    /// `size.x < left + right` or `size.y < bottom + top`. Non-finite or negative inputs clamp to `0.0`.
    #[must_use]
    pub fn resolve_sliced_borders(size: [f32; 2], borders: [f32; 4]) -> [f32; 4] {
        let sx = sanitize_non_neg(size[0]);
        let sy = sanitize_non_neg(size[1]);
        let l = sanitize_non_neg(borders[0]);
        let b = sanitize_non_neg(borders[1]);
        let r = sanitize_non_neg(borders[2]);
        let t = sanitize_non_neg(borders[3]);

        let sum_x = l + r;
        let scale_x = if sum_x > sx && sum_x > 0.0 {
            (sx / sum_x).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let sum_y = b + t;
        let scale_y = if sum_y > sy && sum_y > 0.0 {
            (sy / sum_y).clamp(0.0, 1.0)
        } else {
            1.0
        };
        [l * scale_x, b * scale_y, r * scale_x, t * scale_y]
    }
}

const fn default_sprite_enabled() -> bool {
    true
}

const fn default_sprite_size() -> [f32; 2] {
    [1.0, 1.0]
}

const fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// 2D Sprite component for rendering textured or tinted planar quads.
///
/// Attaches to an entity possessing `Position`, `Rotation`, and `Scale` in the ECS world.
/// Supports visibility toggling (`enabled`), logical quad dimensions (`size`), rendering modes
/// ([`SpriteDrawMode`]: `Simple`, `Sliced`, `Tiled`), texture atlasing via UV sub-rectangles,
/// linear color tinting, axis flipping, pivot offsets, and two-tier sorting order.
///
/// Design note: in `SpriteDrawMode::Simple`, `quad = size * Scale.xy` is applied consistently
/// (`[1.0, 1.0]` preserves existing `Scale`-driven sprites), while `Sliced` and `Tiled` treat
/// `size * Scale.xy` as the logical target box in world units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteRenderer {
    /// Toggles sprite draw submission without detaching the component (`#[serde(default)]` = `true`).
    #[serde(default = "default_sprite_enabled")]
    pub enabled: bool,

    /// Optional asset handle referencing a texture in asset storage.
    /// When `None`, the sprite renders as an untextured flat-colored quad using `tint`.
    pub texture: Option<AssetHandle>,

    /// Logical quad extent `[width, height]` in local units (default `[1.0, 1.0]`).
    /// Multiplies `Scale.xy` across `Simple`, `Sliced`, and `Tiled` modes.
    #[serde(default = "default_sprite_size")]
    pub size: [f32; 2],

    /// Planar draw mode (`Simple`, 9-slice `Sliced`, or fragment-shader `Tiled`).
    #[serde(default)]
    pub draw_mode: SpriteDrawMode,

    /// UV coordinates rectangle defined as `[u_min, v_min, u_max, v_max]`.
    /// Default is `[0.0, 0.0, 1.0, 1.0]` (full texture bounds).
    pub uv_rect: [f32; 4],

    /// Linear RGBA color tint applied multiplicatively to the texture or flat quad.
    /// Default is opaque white `[1.0, 1.0, 1.0, 1.0]`.
    pub tint: [f32; 4],

    /// Horizontally flips the rendered sprite across its horizontal pivot axis.
    pub flip_x: bool,

    /// Vertically flips the rendered sprite across its vertical pivot axis.
    pub flip_y: bool,

    /// High-level sorting layer identifier (e.g., Background = -100, Default = 0, Foreground = 100).
    /// Sprites in lower layers are drawn prior to sprites in higher layers.
    pub sorting_layer: i32,

    /// Fine-grained draw order within the same `sorting_layer`.
    /// Sprites with lower order values are rendered before higher order values.
    pub order_in_layer: i32,

    /// Normalized origin pivot offset `[x, y]` where `[0.5, 0.5]` corresponds to the quad center,
    /// and `[0.0, 0.0]` corresponds to the bottom-left corner.
    pub pivot: [f32; 2],
}

impl Default for SpriteRenderer {
    fn default() -> Self {
        Self {
            enabled: true,
            texture: None,
            size: [1.0, 1.0],
            draw_mode: SpriteDrawMode::Simple,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            tint: [1.0, 1.0, 1.0, 1.0],
            flip_x: false,
            flip_y: false,
            sorting_layer: 0,
            order_in_layer: 0,
            pivot: [0.5, 0.5],
        }
    }
}

impl SpriteRenderer {
    /// Creates a new sprite renderer with default visual settings and an optional texture handle.
    pub fn new(texture: Option<AssetHandle>) -> Self {
        Self {
            texture,
            ..Default::default()
        }
    }

    /// Creates a flat colored sprite without a texture.
    pub fn with_color(tint: [f32; 4]) -> Self {
        Self {
            texture: None,
            tint,
            ..Default::default()
        }
    }

    /// Enables or disables sprite draw submission cleanly via fluent builder pattern.
    #[must_use]
    pub const fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Sets logical sprite box `[width, height]` in local units.
    #[must_use]
    pub const fn with_size(mut self, width: f32, height: f32) -> Self {
        self.size = [width, height];
        self
    }

    /// Configures planar drawing mode (`Simple`, `Sliced`, or `Tiled`).
    #[must_use]
    pub const fn with_draw_mode(mut self, draw_mode: SpriteDrawMode) -> Self {
        self.draw_mode = draw_mode;
        self
    }

    /// Returns sanitized non-negative finite `[width, height]` extents (`0.0` for negative/`NaN`).
    #[must_use]
    pub const fn sanitized_size(&self) -> [f32; 2] {
        [
            sanitize_non_neg(self.size[0]),
            sanitize_non_neg(self.size[1]),
        ]
    }

    /// Returns the compact 32-bit texture sort identifier (`0` when untextured).
    #[inline]
    #[must_use]
    pub fn texture_sort_id(&self) -> u32 {
        self.texture.map_or(0, AssetHandle::as_ffi_u32)
    }

    /// Sets the texture UV sub-rectangle for sprite sheet / texture atlas extraction.
    pub fn with_uv_rect(mut self, u_min: f32, v_min: f32, u_max: f32, v_max: f32) -> Self {
        self.uv_rect = [u_min, v_min, u_max, v_max];
        self
    }

    /// Sets the sorting layer and fine order in layer.
    pub fn with_sorting(mut self, sorting_layer: i32, order_in_layer: i32) -> Self {
        self.sorting_layer = sorting_layer;
        self.order_in_layer = order_in_layer;
        self
    }

    /// Computes the effective UV coordinates taking `flip_x` and `flip_y` into account.
    pub fn effective_uvs(&self) -> [f32; 4] {
        let (u0, u1) = if self.flip_x {
            (self.uv_rect[2], self.uv_rect[0])
        } else {
            (self.uv_rect[0], self.uv_rect[2])
        };

        let (v0, v1) = if self.flip_y {
            (self.uv_rect[3], self.uv_rect[1])
        } else {
            (self.uv_rect[1], self.uv_rect[3])
        };

        [u0, v0, u1, v1]
    }
}

/// Level of Detail (LOD) model selection component based on camera distance.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LodGroup {
    /// LOD 0 model handle (High detail).
    pub lod_0: AssetHandle,
    /// LOD 1 model handle (Medium detail, optional).
    pub lod_1: Option<AssetHandle>,
    /// LOD 2 model handle (Low detail, optional).
    pub lod_2: Option<AssetHandle>,
    /// Distance threshold between LOD 0 and LOD 1.
    pub threshold_1: f32,
    /// Distance threshold between LOD 1 and LOD 2.
    pub threshold_2: f32,
}

impl Default for LodGroup {
    fn default() -> Self {
        Self {
            lod_0: AssetHandle::default(),
            lod_1: None,
            lod_2: None,
            threshold_1: 15.0,
            threshold_2: 35.0,
        }
    }
}

/// Linear HDR self-illumination component driving bloom and glowing material surfaces.
///
/// Serialized through `ComponentRegistry` and packed per-instance into `ae_pbr::Instance::emissive`
/// so any `Shape`, `ModelId`, or sprite entity can radiate physical light above `1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Emissive {
    /// Linear RGB emission tint (`[r, g, b]`, default white `[1.0, 1.0, 1.0]`).
    pub color: [f32; 3],
    /// HDR luminance intensity multiplier (`>= 0.0`, default `2.0`).
    pub intensity: f32,
}

impl Default for Emissive {
    fn default() -> Self {
        Self {
            color: [1.0, 1.0, 1.0],
            intensity: 2.0,
        }
    }
}

impl Emissive {
    /// Constructs an [`Emissive`] component with explicit linear RGB tint and HDR multiplier.
    #[must_use]
    pub const fn new(color: [f32; 3], intensity: f32) -> Self {
        Self { color, intensity }
    }

    /// Computes sanitized linear HDR RGB output (`color * intensity`), clamping non-finite and negative lanes to `0.0`.
    #[must_use]
    pub fn hdr_color(self) -> [f32; 3] {
        let scale = if self.intensity.is_finite() && self.intensity > 0.0 {
            self.intensity
        } else {
            0.0
        };
        [
            sanitize_emissive_lane(self.color[0]) * scale,
            sanitize_emissive_lane(self.color[1]) * scale,
            sanitize_emissive_lane(self.color[2]) * scale,
        ]
    }
}

const fn sanitize_emissive_lane(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// Transient runtime marker flagging entities whose visual appearance (`Color`, `Emissive`,
/// `PbrMaterial`, `SpriteId`, `Shape`, or `ModelId`) changed without altering transforms.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VisualDirty;

#[cfg(test)]
mod tests {
    use super::{Emissive, SpriteDrawMode, SpriteRenderer};

    #[test]
    fn test_sprite_renderer_json_backfill_preserves_visibility_and_unit_size() {
        let legacy_json = r#"{
            "texture": null,
            "uv_rect": [0.0, 0.0, 0.5, 0.5],
            "tint": [0.25, 0.5, 0.75, 1.0],
            "flip_x": true,
            "flip_y": false,
            "sorting_layer": 4,
            "order_in_layer": 2,
            "pivot": [0.5, 0.0]
        }"#;
        let parsed: SpriteRenderer =
            serde_json::from_str(legacy_json).expect("legacy SpriteRenderer JSON must parse");
        assert!(
            parsed.enabled,
            "missing enabled field must default to true so legacy sprites remain visible"
        );
        assert_eq!(parsed.size, [1.0, 1.0]);
        assert_eq!(parsed.draw_mode, SpriteDrawMode::Simple);
        assert!(parsed.flip_x);
        assert_eq!(parsed.sorting_layer, 4);
    }

    #[test]
    fn test_sliced_border_scaling_protects_undersized_and_invalid_containers() {
        // Box [2.0, 1.0] with [left=3, bottom=1, right=1, top=1]:
        // X scale = 2.0 / (3.0 + 1.0) = 0.5 -> [1.5, 0.5]
        // Y scale = 1.0 / (1.0 + 1.0) = 0.5 -> [0.5, 0.5]
        let shrunk = SpriteDrawMode::resolve_sliced_borders([2.0, 1.0], [3.0, 1.0, 1.0, 1.0]);
        assert!((shrunk[0] - 1.5).abs() < 1e-6);
        assert!((shrunk[1] - 0.5).abs() < 1e-6);
        assert!((shrunk[2] - 0.5).abs() < 1e-6);
        assert!((shrunk[3] - 0.5).abs() < 1e-6);
        assert!(shrunk[0] + shrunk[2] <= 2.0 + 1e-6);
        assert!(shrunk[1] + shrunk[3] <= 1.0 + 1e-6);

        // Negative, NaN, and 0x0 degenerate containers must clamp to zero without NaN propagation.
        assert_eq!(
            SpriteDrawMode::resolve_sliced_borders([0.0, -5.0], [1.0, f32::NAN, -2.0, 3.0]),
            [0.0, 0.0, 0.0, 0.0]
        );
        let bad_sprite = SpriteRenderer::default().with_size(-3.0, f32::INFINITY);
        assert_eq!(bad_sprite.sanitized_size(), [0.0, 0.0]);
    }

    #[test]
    fn test_emissive_hdr_color_scales_and_clamps_invalid_lanes() {
        let glow = Emissive::new([0.25, 0.5, 1.0], 4.0);
        assert_eq!(glow.hdr_color(), [1.0, 2.0, 4.0]);

        // Negative or non-finite values must collapse cleanly without propagating NaN/Inf.
        let bad = Emissive::new([-1.0, f32::NAN, f32::INFINITY], 3.0);
        assert_eq!(bad.hdr_color(), [0.0, 0.0, 0.0]);

        let bad_intensity = Emissive::new([1.0, 1.0, 1.0], f32::NAN);
        assert_eq!(bad_intensity.hdr_color(), [0.0, 0.0, 0.0]);
    }
}
