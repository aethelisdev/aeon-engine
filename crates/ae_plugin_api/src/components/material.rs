// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Physically based rendering (PBR) surface material components and shading models.

use super::rendering::AssetHandle;
use serde::{Deserialize, Serialize};

/// Surface BSDF shading model selector controlling light evaluation in forward PBR shaders.
///
/// Discriminant values map directly to `PbrMaterialUniform::shading_model` in GPU shaders.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ShadingModel {
    /// Standard metallic-roughness Cook-Torrance BRDF (dielectrics and conductors).
    #[default]
    DefaultLit = 0,
    /// Unshaded surface outputting albedo and emissive directly without direct/IBL lighting.
    Unlit = 1,
    /// Dual-lobe dielectric clear-coat layer over a base metallic-roughness substrate.
    ClearCoat = 2,
    /// Wrap-diffuse subsurface transmission approximation for skin, wax, and thin foliage.
    Subsurface = 3,
    /// Sheen micro-fiber retroreflection lobe for fabric and velvet surfaces.
    Cloth = 4,
}

impl ShadingModel {
    /// Ordered slice of all surface shading model variants matching dropdown UI indices.
    pub const ALL: [Self; 5] = [
        Self::DefaultLit,
        Self::Unlit,
        Self::ClearCoat,
        Self::Subsurface,
        Self::Cloth,
    ];

    /// Returns the `u32` GPU discriminator packed into `PbrMaterialUniform`.
    #[inline]
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    /// Converts an ordered combobox index back into its [`ShadingModel`] variant.
    #[inline]
    #[must_use]
    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Unlit,
            2 => Self::ClearCoat,
            3 => Self::Subsurface,
            4 => Self::Cloth,
            _ => Self::DefaultLit,
        }
    }
}

/// Identifies one of the seven `@group(3)` PBR surface texture channels on [`PbrMaterial`] or
/// the five standard glTF submesh channels (`Albedo`..=`Emissive`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PbrTextureSlot {
    /// Base color albedo map (`ColorSpace::Srgb`).
    Albedo,
    /// Tangent-space normal perturbation map (`ColorSpace::Linear`).
    Normal,
    /// Packed green-channel roughness / blue-channel metallic map (`ColorSpace::Linear`).
    MetallicRoughness,
    /// Baked red-channel ambient occlusion map (`ColorSpace::Linear`).
    Ao,
    /// Self-illuminated emissive radiance map (`ColorSpace::Srgb`).
    Emissive,
    /// Secondary high-frequency detail albedo multiplier map (`ColorSpace::Srgb`).
    DetailAlbedo,
    /// Secondary high-frequency detail normal perturbation map (`ColorSpace::Linear`).
    DetailNormal,
}

impl PbrTextureSlot {
    /// All 7 PBR texture channels in `@group(3)` binding order.
    pub const ALL: [Self; 7] = [
        Self::Albedo,
        Self::Normal,
        Self::MetallicRoughness,
        Self::Ao,
        Self::Emissive,
        Self::DetailAlbedo,
        Self::DetailNormal,
    ];

    /// The 5 core glTF 2.0 submesh texture channels in binding order.
    pub const SUBMESH_SLOTS: [Self; 5] = [
        Self::Albedo,
        Self::Normal,
        Self::MetallicRoughness,
        Self::Ao,
        Self::Emissive,
    ];

    /// Human-readable UI label describing this channel and its color space.
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Albedo => "Albedo (sRGB)",
            Self::Normal => "Normal (Linear)",
            Self::MetallicRoughness => "Metal/Rough (Linear)",
            Self::Ao => "AO (Linear)",
            Self::Emissive => "Emissive (sRGB)",
            Self::DetailAlbedo => "Detail Albedo (sRGB)",
            Self::DetailNormal => "Detail Normal (Linear)",
        }
    }

    /// Returns `true` when GPU sampling must decode raw linear values without sRGB EOTF conversion.
    #[inline]
    #[must_use]
    pub const fn is_linear(self) -> bool {
        matches!(
            self,
            Self::Normal | Self::MetallicRoughness | Self::Ao | Self::DetailNormal
        )
    }
}

/// Physically based surface material override attachable to any 3D primitive or model entity.
///
/// Scalar controls combine multiplicatively with optional GPU texture slots (`albedo`, `normal`,
/// `metallic_roughness`, `ao`, `emissive`, `detail_albedo`, `detail_normal`). Unassigned texture
/// slots bind 1x1 neutral fallback textures in the shared `@group(3)` material bind group.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PbrMaterial {
    /// Active surface BSDF model.
    pub shading_model: ShadingModel,
    /// Linear RGBA base color albedo factor.
    pub base_color: [f32; 4],
    /// Metallic conductivity factor in `[0.0, 1.0]` (`0` dielectric, `1` pure conductor).
    pub metallic: f32,
    /// Perceptual surface roughness in `[0.04, 1.0]`.
    pub roughness: f32,
    /// Dielectric specular reflectance in `[0.0, 1.0]` (`0.5` corresponds to `F0 = 0.04`).
    pub reflectance: f32,
    /// Baked ambient occlusion influence strength in `[0.0, 1.0]`.
    pub ao_strength: f32,
    /// Tangent-space normal map XY perturbation multiplier `[0.0, 4.0]`.
    pub normal_scale: f32,
    /// Linear RGB emissive tint multiplied by `emissive_intensity`.
    pub emissive_color: [f32; 3],
    /// HDR emissive luminance multiplier (`>= 0.0`).
    pub emissive_intensity: f32,
    /// Texture coordinate scale multiplier `[u_scale, v_scale]`.
    pub uv_tiling: [f32; 2],
    /// Texture coordinate offset `[u_offset, v_offset]`.
    pub uv_offset: [f32; 2],
    /// Alpha clip cutoff threshold in `[0.0, 1.0]` for cutout materials.
    pub alpha_cutoff: f32,
    /// Disables backface culling when `true` for open shells and thin geometry.
    pub double_sided: bool,
    /// When `true`, scalar parameters (`base_color`, `metallic`, `roughness`, `reflectance`,
    /// `ao_strength`, `normal_scale`, `emissive_color`, `alpha_cutoff`) replace per-submesh
    /// glTF material factors on 3D models instead of layering cleanly over them.
    pub override_submesh_pbr: bool,
    /// Clear-coat top-layer weight in `[0.0, 1.0]` (used with [`ShadingModel::ClearCoat`]).
    pub clear_coat: f32,
    /// Clear-coat top-layer perceptual roughness in `[0.04, 1.0]`.
    pub clear_coat_roughness: f32,
    /// Directional roughness elongation in `[-1.0, 1.0]` along surface tangent/bitangent.
    pub anisotropy: f32,
    /// High-frequency secondary detail map UV scale multiplier (`> 0.0`).
    pub detail_uv_scale: f32,
    /// Blend strength `[0.0, 2.0]` for secondary detail normal perturbation.
    pub detail_normal_strength: f32,
    /// Optional sRGB base color albedo map.
    pub albedo_texture: Option<AssetHandle>,
    /// Optional linear tangent-space normal map.
    pub normal_texture: Option<AssetHandle>,
    /// Optional linear packed roughness (`G`) and metallic (`B`) texture.
    pub metallic_roughness_texture: Option<AssetHandle>,
    /// Optional linear ambient occlusion (`R`) texture.
    pub ao_texture: Option<AssetHandle>,
    /// Optional sRGB emissive radiance texture.
    pub emissive_texture: Option<AssetHandle>,
    /// Optional sRGB high-frequency detail albedo multiplier map.
    pub detail_albedo_texture: Option<AssetHandle>,
    /// Optional linear high-frequency detail normal map.
    pub detail_normal_texture: Option<AssetHandle>,
}

impl Default for PbrMaterial {
    fn default() -> Self {
        Self {
            shading_model: ShadingModel::DefaultLit,
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            reflectance: 0.5,
            ao_strength: 1.0,
            normal_scale: 1.0,
            emissive_color: [0.0, 0.0, 0.0],
            emissive_intensity: 1.0,
            uv_tiling: [1.0, 1.0],
            uv_offset: [0.0, 0.0],
            alpha_cutoff: 0.5,
            double_sided: false,
            override_submesh_pbr: false,
            clear_coat: 0.0,
            clear_coat_roughness: 0.1,
            anisotropy: 0.0,
            detail_uv_scale: 4.0,
            detail_normal_strength: 0.0,
            albedo_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            ao_texture: None,
            emissive_texture: None,
            detail_albedo_texture: None,
            detail_normal_texture: None,
        }
    }
}

impl PbrMaterial {
    /// Constructs a metallic-roughness [`PbrMaterial`] preset with linear RGB base color.
    #[must_use]
    pub fn metallic(rgb: [f32; 3], metallic: f32, roughness: f32) -> Self {
        Self {
            base_color: [rgb[0], rgb[1], rgb[2], 1.0],
            metallic,
            roughness,
            ..Self::default()
        }
        .sanitized()
    }

    /// Constructs an unlit flat/emissive [`PbrMaterial`] bypassing scene illumination.
    #[must_use]
    pub fn unlit(rgba: [f32; 4]) -> Self {
        Self {
            shading_model: ShadingModel::Unlit,
            base_color: rgba,
            ..Self::default()
        }
        .sanitized()
    }

    /// Constructs a dual-lobe automotive/lacquered [`PbrMaterial`] using [`ShadingModel::ClearCoat`].
    #[must_use]
    pub fn clear_coat(
        rgb: [f32; 3],
        roughness: f32,
        clear_coat: f32,
        clear_coat_roughness: f32,
    ) -> Self {
        Self {
            shading_model: ShadingModel::ClearCoat,
            base_color: [rgb[0], rgb[1], rgb[2], 1.0],
            roughness,
            clear_coat,
            clear_coat_roughness,
            ..Self::default()
        }
        .sanitized()
    }

    /// Returns a clamped copy where every numeric parameter is guaranteed finite and physically bounded.
    ///
    /// Non-finite (`NaN`/`Inf`) scalar values revert to safe neutral defaults so shader division by zero
    /// or NaN fireflies cannot enter GPU buffers.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        Self {
            shading_model: self.shading_model,
            base_color: [
                clamp_finite(self.base_color[0], 0.0, 1.0, 1.0),
                clamp_finite(self.base_color[1], 0.0, 1.0, 1.0),
                clamp_finite(self.base_color[2], 0.0, 1.0, 1.0),
                clamp_finite(self.base_color[3], 0.0, 1.0, 1.0),
            ],
            metallic: clamp_finite(self.metallic, 0.0, 1.0, 0.0),
            roughness: clamp_finite(self.roughness, 0.04, 1.0, 0.5),
            reflectance: clamp_finite(self.reflectance, 0.0, 1.0, 0.5),
            ao_strength: clamp_finite(self.ao_strength, 0.0, 1.0, 1.0),
            normal_scale: clamp_finite(self.normal_scale, 0.0, 4.0, 1.0),
            emissive_color: [
                min_zero_finite(self.emissive_color[0]),
                min_zero_finite(self.emissive_color[1]),
                min_zero_finite(self.emissive_color[2]),
            ],
            emissive_intensity: min_zero_finite_or(self.emissive_intensity, 1.0),
            uv_tiling: [
                nonzero_finite_or(self.uv_tiling[0], 1.0),
                nonzero_finite_or(self.uv_tiling[1], 1.0),
            ],
            uv_offset: [
                finite_or(self.uv_offset[0], 0.0),
                finite_or(self.uv_offset[1], 0.0),
            ],
            alpha_cutoff: clamp_finite(self.alpha_cutoff, 0.0, 1.0, 0.5),
            double_sided: self.double_sided,
            override_submesh_pbr: self.override_submesh_pbr,
            clear_coat: clamp_finite(self.clear_coat, 0.0, 1.0, 0.0),
            clear_coat_roughness: clamp_finite(self.clear_coat_roughness, 0.04, 1.0, 0.1),
            anisotropy: clamp_finite(self.anisotropy, -1.0, 1.0, 0.0),
            detail_uv_scale: clamp_finite(self.detail_uv_scale, 0.01, 256.0, 4.0),
            detail_normal_strength: clamp_finite(self.detail_normal_strength, 0.0, 2.0, 0.0),
            albedo_texture: self.albedo_texture,
            normal_texture: self.normal_texture,
            metallic_roughness_texture: self.metallic_roughness_texture,
            ao_texture: self.ao_texture,
            emissive_texture: self.emissive_texture,
            detail_albedo_texture: self.detail_albedo_texture,
            detail_normal_texture: self.detail_normal_texture,
        }
    }

    /// Returns all 7 optional texture handles in `@group(3)` binding order:
    /// `[albedo, normal, metallic_roughness, ao, emissive, detail_albedo, detail_normal]`.
    #[inline]
    #[must_use]
    pub const fn texture_slots(&self) -> [Option<AssetHandle>; 7] {
        [
            self.albedo_texture,
            self.normal_texture,
            self.metallic_roughness_texture,
            self.ao_texture,
            self.emissive_texture,
            self.detail_albedo_texture,
            self.detail_normal_texture,
        ]
    }

    /// Returns an immutable reference to the handle bound in `slot`.
    #[inline]
    #[must_use]
    pub const fn texture_slot(&self, slot: PbrTextureSlot) -> Option<AssetHandle> {
        match slot {
            PbrTextureSlot::Albedo => self.albedo_texture,
            PbrTextureSlot::Normal => self.normal_texture,
            PbrTextureSlot::MetallicRoughness => self.metallic_roughness_texture,
            PbrTextureSlot::Ao => self.ao_texture,
            PbrTextureSlot::Emissive => self.emissive_texture,
            PbrTextureSlot::DetailAlbedo => self.detail_albedo_texture,
            PbrTextureSlot::DetailNormal => self.detail_normal_texture,
        }
    }

    /// Returns a mutable reference to the texture handle field addressed by `slot`.
    #[inline]
    pub fn texture_slot_mut(&mut self, slot: PbrTextureSlot) -> &mut Option<AssetHandle> {
        match slot {
            PbrTextureSlot::Albedo => &mut self.albedo_texture,
            PbrTextureSlot::Normal => &mut self.normal_texture,
            PbrTextureSlot::MetallicRoughness => &mut self.metallic_roughness_texture,
            PbrTextureSlot::Ao => &mut self.ao_texture,
            PbrTextureSlot::Emissive => &mut self.emissive_texture,
            PbrTextureSlot::DetailAlbedo => &mut self.detail_albedo_texture,
            PbrTextureSlot::DetailNormal => &mut self.detail_normal_texture,
        }
    }
}

#[inline]
const fn clamp_finite(v: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

#[inline]
const fn min_zero_finite(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

#[inline]
const fn min_zero_finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        if v > 0.0 { v } else { 0.0 }
    } else {
        fallback
    }
}

#[inline]
const fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

#[inline]
const fn nonzero_finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v.abs() > 1e-6 {
        v
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::{PbrMaterial, ShadingModel};

    #[test]
    fn test_pbr_material_presets_and_sanitization_bounds() {
        let gold = PbrMaterial::metallic([1.0, 0.78, 0.34], 1.0, 0.15);
        assert_eq!(gold.shading_model, ShadingModel::DefaultLit);
        assert_eq!(gold.metallic, 1.0);
        assert_eq!(gold.roughness, 0.15);

        let coat = PbrMaterial::clear_coat([0.7, 0.05, 0.05], 0.3, 1.0, 0.02);
        assert_eq!(coat.shading_model, ShadingModel::ClearCoat);
        assert_eq!(coat.clear_coat_roughness, 0.04);

        // Negative, zero, and NaN/Inf edge cases must clamp without corrupting GPU state.
        let corrupt = PbrMaterial {
            base_color: [f32::NAN, -0.5, 4.0, f32::INFINITY],
            metallic: 5.0,
            roughness: 0.0,
            reflectance: -2.0,
            ao_strength: f32::NEG_INFINITY,
            normal_scale: 99.0,
            emissive_color: [-1.0, f32::NAN, 12.0],
            emissive_intensity: f32::NAN,
            uv_tiling: [0.0, f32::INFINITY],
            uv_offset: [f32::NAN, 0.25],
            alpha_cutoff: -0.2,
            anisotropy: 3.0,
            detail_uv_scale: -10.0,
            detail_normal_strength: 10.0,
            ..PbrMaterial::default()
        };
        let clean = corrupt.sanitized();
        assert_eq!(clean.base_color, [1.0, 0.0, 1.0, 1.0]);
        assert_eq!(clean.metallic, 1.0);
        assert_eq!(clean.roughness, 0.04);
        assert_eq!(clean.reflectance, 0.0);
        assert_eq!(clean.ao_strength, 1.0);
        assert_eq!(clean.normal_scale, 4.0);
        assert_eq!(clean.emissive_color, [0.0, 0.0, 12.0]);
        assert_eq!(clean.emissive_intensity, 1.0);
        assert_eq!(clean.uv_tiling, [1.0, 1.0]);
        assert_eq!(clean.uv_offset, [0.0, 0.25]);
        assert_eq!(clean.alpha_cutoff, 0.0);
        assert_eq!(clean.anisotropy, 1.0);
        assert_eq!(clean.detail_uv_scale, 0.01);
        assert_eq!(clean.detail_normal_strength, 2.0);
    }
}
