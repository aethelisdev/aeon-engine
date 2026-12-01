// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU PBR material uniform layouts, global quality configuration, and `@group(3)` bind group descriptors.
//!
//! Packs surface material scalars and 7 texture channels into a 4-bind-group WebGPU budget
//! (`<= 4` bind groups, `<= 13` sampled textures per shader stage).

use ae_mesh::ModelSubmesh;
use ae_plugin_api::{PbrMaterial, ShadingModel};

/// Material channel texture slot presence bitflags stored in `PbrMaterialUniform::flags[1]`.
pub mod material_texture_mask {
    /// Albedo / base color texture is explicitly assigned.
    pub const ALBEDO: u32 = 1 << 0;
    /// Tangent-space normal map is explicitly assigned.
    pub const NORMAL: u32 = 1 << 1;
    /// Metallic (`B`) / roughness (`G`) map is explicitly assigned.
    pub const METALLIC_ROUGHNESS: u32 = 1 << 2;
    /// Baked ambient occlusion (`R`) map is explicitly assigned.
    pub const AO: u32 = 1 << 3;
    /// Emissive radiance map is explicitly assigned.
    pub const EMISSIVE: u32 = 1 << 4;
    /// High-frequency secondary detail albedo map is explicitly assigned.
    pub const DETAIL_ALBEDO: u32 = 1 << 5;
    /// High-frequency secondary detail normal map is explicitly assigned.
    pub const DETAIL_NORMAL: u32 = 1 << 6;
}

/// Global PBR shading quality preset controlling active shader stages per project or hardware target.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PbrQualityTier {
    /// Full lighting pipeline: IBL, normal mapping, GTAO, SSR, clear coat, anisotropy, detail maps, PCSS.
    Ultra = 0,
    /// Standard  desktop PBR: IBL, normal mapping, GTAO, clear coat, detail maps.
    #[default]
    High = 1,
    /// Mid-tier PBR: IBL diffuse/specular and tangent-space normal mapping without screen-space passes.
    Medium = 2,
    /// Lightweight mobile/low-power path: IBL without per-pixel normal maps or screen-space effects.
    Low = 3,
    /// Direct + hemisphere stylization mode bypassing multi-bounce IBL and screen-space reflection passes.
    Stylized = 4,
}

/// Bitmask controlling optional PBR lighting subsystems evaluated on GPU in `@group(0) @binding(1)`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PbrFeatureFlags(u32);

impl PbrFeatureFlags {
    /// Empty feature mask (direct directional + point lighting only).
    pub const NONE: Self = Self(0);
    /// Image-Based Lighting (diffuse irradiance + split-sum prefiltered specular).
    pub const IBL: Self = Self(1 << 0);
    /// Tangent-space normal perturbation via MikkTSpace TBN frame.
    pub const NORMAL_MAPPING: Self = Self(1 << 1);
    /// Screen-space Ground Truth Ambient Occlusion pass.
    pub const GTAO: Self = Self(1 << 2);
    /// Hierarchical-Z Screen Space Reflections pass.
    pub const SSR: Self = Self(1 << 3);
    /// Anisotropic GGX specular lobe along surface tangent/bitangent.
    pub const ANISOTROPY: Self = Self(1 << 4);
    /// Dual-lobe clear-coat top dielectric layer.
    pub const CLEAR_COAT: Self = Self(1 << 5);
    /// High-frequency secondary detail albedo and detail normal modulation.
    pub const DETAIL_MAPS: Self = Self(1 << 6);
    /// Variable-penumbra soft shadow filtering.
    pub const PCSS_SHADOWS: Self = Self(1 << 7);

    /// Wraps raw bitmask bits into [`PbrFeatureFlags`].
    #[inline]
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// Returns the raw integer bitmask written to [`PbrGlobalConfigUniform`].
    #[inline]
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Combines two feature masks using bitwise OR.
    #[inline]
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `true` when every bit in `flag` is enabled inside `self`.
    #[inline]
    #[must_use]
    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    /// Returns the recommended feature mask corresponding to a [`PbrQualityTier`].
    #[must_use]
    pub const fn for_tier(tier: PbrQualityTier) -> Self {
        match tier {
            PbrQualityTier::Ultra => Self(
                Self::IBL.0
                    | Self::NORMAL_MAPPING.0
                    | Self::GTAO.0
                    | Self::SSR.0
                    | Self::ANISOTROPY.0
                    | Self::CLEAR_COAT.0
                    | Self::DETAIL_MAPS.0
                    | Self::PCSS_SHADOWS.0,
            ),
            PbrQualityTier::High => Self(
                Self::IBL.0
                    | Self::NORMAL_MAPPING.0
                    | Self::GTAO.0
                    | Self::CLEAR_COAT.0
                    | Self::DETAIL_MAPS.0,
            ),
            PbrQualityTier::Medium => Self(Self::IBL.0 | Self::NORMAL_MAPPING.0),
            PbrQualityTier::Low => Self(Self::IBL.0),
            PbrQualityTier::Stylized => Self::NONE,
        }
    }
}

/// GPU shader debug visualization channel selector in [`PbrGlobalConfigUniform`].
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PbrDebugView {
    /// Standard full physically based lighting result.
    #[default]
    Lit = 0,
    /// Unshaded base color albedo output.
    Albedo = 1,
    /// World-space surface normal encoded into `[0, 1]`.
    Normals = 2,
    /// Grayscale perceptual roughness buffer.
    Roughness = 3,
    /// Grayscale metallic mask buffer.
    Metallic = 4,
    /// Combined static + screen-space ambient occlusion factor.
    AmbientOcclusion = 5,
    /// Isolated indirect IBL irradiance and specular reflection contribution.
    IblOnly = 6,
}

/// Global PBR runtime quality and feature toggle uniform bound at `@group(0) @binding(1)`.
///
/// Exact 32-byte alignment matching WGSL uniform layout rules (`2 x vec4`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PbrGlobalConfigUniform {
    /// Active [`PbrQualityTier`] discriminant (`0..=4`).
    pub quality_tier: u32,
    /// Enabled [`PbrFeatureFlags`] bitmask.
    pub feature_flags: u32,
    /// Active [`PbrDebugView`] visualization override (`0 = Lit`).
    pub debug_view: u32,
    /// Global multiplier for indirect IBL contribution (`default = 1.0`).
    pub ibl_intensity: f32,
    /// Maximum mip index of the prefiltered specular environment cubemap (`mip_count - 1`).
    pub max_reflection_mip: f32,
    /// Screen-space GTAO intensity scalar (`0.0` while inactive).
    pub gtao_strength: f32,
    /// Screen-space SSR intensity scalar (`0.0` while inactive).
    pub ssr_strength: f32,
    /// Reserved alignment padding keeping total struct size a multiple of 16 bytes.
    pub _padding: u32,
}

impl Default for PbrGlobalConfigUniform {
    fn default() -> Self {
        Self {
            quality_tier: PbrQualityTier::High as u32,
            feature_flags: PbrFeatureFlags::for_tier(PbrQualityTier::High).bits(),
            debug_view: PbrDebugView::Lit as u32,
            ibl_intensity: 1.0,
            max_reflection_mip: 4.0,
            gtao_strength: 0.0,
            ssr_strength: 0.0,
            _padding: 0,
        }
    }
}

/// GPU surface material uniform bound at `@group(3) @binding(0)`.
///
/// Structured exclusively from `[f32; 4]` / `[u32; 4]` vectors (`112` bytes total)
/// so WGSL uniform alignment and padding are invariant across Vulkan, DX12, Metal, and WebGPU.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PbrMaterialUniform {
    /// Linear RGBA base color factor (`[r, g, b, a]`).
    pub base_color_factor: [f32; 4],
    /// Linear RGB emissive color (`xyz`) paired with scalar HDR multiplier (`w`).
    pub emissive_factor_intensity: [f32; 4],
    /// Core BSDF parameters: `[metallic, roughness, reflectance, ao_strength]`.
    pub pbr_params: [f32; 4],
    /// Extended surface parameters: `[normal_scale, alpha_cutoff, clear_coat, clear_coat_roughness]`.
    pub surface_params: [f32; 4],
    /// Primary texture coordinate transform: `[u_tiling, v_tiling, u_offset, v_offset]`.
    pub uv_tiling_offset: [f32; 4],
    /// Secondary micro-detail and anisotropy parameters: `[anisotropy, detail_uv_scale, detail_normal_strength, 0.0]`.
    pub detail_params: [f32; 4],
    /// Packed integer flags: `[shading_model, texture_mask, double_sided (0|1), 0]`.
    pub flags: [u32; 4],
}

impl Default for PbrMaterialUniform {
    fn default() -> Self {
        Self {
            base_color_factor: [1.0, 1.0, 1.0, 1.0],
            emissive_factor_intensity: [0.0, 0.0, 0.0, 1.0],
            pbr_params: [0.0, 0.5, 0.5, 1.0],
            surface_params: [1.0, 0.5, 0.0, 0.1],
            uv_tiling_offset: [1.0, 1.0, 0.0, 0.0],
            detail_params: [0.0, 4.0, 0.0, 0.0],
            flags: [ShadingModel::DefaultLit.as_u32(), 0, 0, 0],
        }
    }
}

impl PbrMaterialUniform {
    /// Builds a [`PbrMaterialUniform`] from a sanitized [`PbrMaterial`] component and resolved texture mask.
    #[must_use]
    pub fn from_component(mat: &PbrMaterial, texture_mask: u32) -> Self {
        let s = mat.sanitized();
        Self {
            base_color_factor: s.base_color,
            emissive_factor_intensity: [
                s.emissive_color[0],
                s.emissive_color[1],
                s.emissive_color[2],
                s.emissive_intensity,
            ],
            pbr_params: [s.metallic, s.roughness, s.reflectance, s.ao_strength],
            surface_params: [
                s.normal_scale,
                s.alpha_cutoff,
                s.clear_coat,
                s.clear_coat_roughness,
            ],
            uv_tiling_offset: [
                s.uv_tiling[0],
                s.uv_tiling[1],
                s.uv_offset[0],
                s.uv_offset[1],
            ],
            detail_params: [
                s.anisotropy,
                s.detail_uv_scale,
                s.detail_normal_strength,
                0.0,
            ],
            flags: [
                s.shading_model.as_u32(),
                texture_mask,
                u32::from(s.double_sided),
                0,
            ],
        }
    }

    /// Builds a [`PbrMaterialUniform`] from glTF-extracted [`ModelSubmesh`] channels and resolved mask.
    ///
    /// Sanitizes all submesh scalar values to finite physical bounds prior to GPU upload.
    #[must_use]
    pub fn from_submesh(submesh: &ModelSubmesh, texture_mask: u32) -> Self {
        let clamp_unit = |v: f32, fb: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { fb };
        let non_neg = |v: f32| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        let tiling = |v: f32| {
            if v.is_finite() && v.abs() > 1e-6 {
                v
            } else {
                1.0
            }
        };

        Self {
            base_color_factor: [
                clamp_unit(submesh.base_color[0], 1.0),
                clamp_unit(submesh.base_color[1], 1.0),
                clamp_unit(submesh.base_color[2], 1.0),
                clamp_unit(submesh.base_color[3], 1.0),
            ],
            emissive_factor_intensity: [
                non_neg(submesh.emissive_factor[0]),
                non_neg(submesh.emissive_factor[1]),
                non_neg(submesh.emissive_factor[2]),
                1.0,
            ],
            pbr_params: [
                clamp_unit(submesh.metallic_factor, 0.0),
                clamp_unit(submesh.roughness_factor, 0.5).max(0.04),
                clamp_unit(submesh.reflectance, 0.5),
                clamp_unit(submesh.occlusion_strength, 1.0),
            ],
            surface_params: [
                if submesh.normal_scale.is_finite() {
                    submesh.normal_scale.clamp(0.0, 4.0)
                } else {
                    1.0
                },
                clamp_unit(submesh.alpha_cutoff, 0.5),
                0.0,
                0.1,
            ],
            uv_tiling_offset: [
                tiling(submesh.uv_scale[0]),
                tiling(submesh.uv_scale[1]),
                0.0,
                0.0,
            ],
            detail_params: [0.0, 4.0, 0.0, 0.0],
            flags: [
                ShadingModel::DefaultLit.as_u32(),
                texture_mask,
                u32::from(submesh.double_sided),
                0,
            ],
        }
    }
}

/// Creates the `@group(3)` PBR material bind group layout with 1 uniform buffer, 7 sampled 2D maps,
/// and 1 shared filtering sampler.
#[must_use]
pub fn create_material_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let sampled_2d = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            view_dimension: wgpu::TextureViewDimension::D2,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("pbr_material_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            sampled_2d(1), // t_albedo
            sampled_2d(2), // t_normal
            sampled_2d(3), // t_metallic_roughness
            sampled_2d(4), // t_ao
            sampled_2d(5), // t_emissive
            sampled_2d(6), // t_detail_albedo
            sampled_2d(7), // t_detail_normal
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pbr_uniform_abi_sizes_and_alignment() {
        assert_eq!(core::mem::size_of::<PbrGlobalConfigUniform>(), 32);
        assert_eq!(core::mem::size_of::<PbrGlobalConfigUniform>() % 16, 0);
        assert_eq!(core::mem::size_of::<PbrMaterialUniform>(), 112);
        assert_eq!(core::mem::size_of::<PbrMaterialUniform>() % 16, 0);
    }

    #[test]
    fn test_quality_tier_feature_flags_hierarchy() {
        let ultra = PbrFeatureFlags::for_tier(PbrQualityTier::Ultra);
        let medium = PbrFeatureFlags::for_tier(PbrQualityTier::Medium);
        let stylized = PbrFeatureFlags::for_tier(PbrQualityTier::Stylized);

        assert!(ultra.contains(PbrFeatureFlags::IBL));
        assert!(ultra.contains(PbrFeatureFlags::SSR));
        assert!(ultra.contains(PbrFeatureFlags::GTAO));
        assert!(medium.contains(PbrFeatureFlags::NORMAL_MAPPING));
        assert!(!medium.contains(PbrFeatureFlags::SSR));
        assert_eq!(stylized, PbrFeatureFlags::NONE);
    }

    #[test]
    fn test_from_submesh_clamps_malformed_scalars() {
        let submesh = ModelSubmesh {
            base_color: [-1.0, 2.5, f32::NAN, 0.5],
            metallic_factor: f32::INFINITY,
            roughness_factor: 0.0,
            normal_scale: -4.0,
            emissive_factor: [-2.0, 3.0, f32::NAN],
            uv_scale: [0.0, -2.0],
            double_sided: true,
            ..ModelSubmesh::default()
        };
        let u = PbrMaterialUniform::from_submesh(&submesh, material_texture_mask::ALBEDO);
        assert_eq!(u.base_color_factor, [0.0, 1.0, 1.0, 0.5]);
        assert_eq!(u.pbr_params[0], 0.0);
        assert_eq!(u.pbr_params[1], 0.04);
        assert_eq!(u.surface_params[0], 0.0);
        assert_eq!(u.emissive_factor_intensity, [0.0, 3.0, 0.0, 1.0]);
        assert_eq!(u.uv_tiling_offset, [1.0, -2.0, 0.0, 0.0]);
        assert_eq!(u.flags[1], material_texture_mask::ALBEDO);
        assert_eq!(u.flags[2], 1);
    }
}