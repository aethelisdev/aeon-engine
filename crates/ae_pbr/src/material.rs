// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU PBR material uniform layout and `@group(3)` bind group descriptor.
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
    /// Packed integer flags: `[shading_model, texture_mask, double_sided (0|1), uv1_mask]`.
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
                submesh.uv1_mask,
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
    fn test_pbr_material_uniform_abi_alignment() {
        assert_eq!(core::mem::size_of::<PbrMaterialUniform>(), 112);
        assert_eq!(core::mem::size_of::<PbrMaterialUniform>() % 16, 0);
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
            uv1_mask: 24,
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
        assert_eq!(u.flags[3], 24);
    }
}