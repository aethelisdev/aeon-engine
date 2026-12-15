// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Submesh slicing and PBR alpha-blending metadata for 3D meshes.

/// Channel bitflags matching `ae_pbr::material_texture_mask` indicating which material slots
/// read from `TEXCOORD_1` (`uv1`) rather than `TEXCOORD_0` (`uv`).
pub mod uv1_channel_bits {
    /// Albedo / base color uses `TEXCOORD_1`.
    pub const ALBEDO: u32 = 1 << 0;
    /// Normal map uses `TEXCOORD_1`.
    pub const NORMAL: u32 = 1 << 1;
    /// Metallic-roughness map uses `TEXCOORD_1`.
    pub const METALLIC_ROUGHNESS: u32 = 1 << 2;
    /// Baked ambient occlusion map uses `TEXCOORD_1`.
    pub const AO: u32 = 1 << 3;
    /// Emissive radiance map uses `TEXCOORD_1`.
    pub const EMISSIVE: u32 = 1 << 4;
}

/// Submesh alpha blending and testing mode following the glTF 2.0 specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubmeshAlphaMode {
    /// Fully opaque surface with depth writes enabled and no alpha discard.
    #[default]
    Opaque,
    /// Alpha-tested cutout surface discarding fragments below `alpha_cutoff`.
    Mask,
    /// Back-to-front alpha-blended translucent surface with depth writes disabled.
    Blend,
}

/// Contiguous index slice of a mesh paired with PBR metallic-roughness and texture channel parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelSubmesh {
    /// Starting element offset within the parent mesh index buffer.
    pub start_index: u32,
    /// Number of indices drawn for this submesh slice.
    pub index_count: u32,
    /// Optional index into the parent model's embedded texture list for base color albedo (sRGB).
    pub texture_index: Option<usize>,
    /// Optional index into the parent model's embedded texture list for tangent-space normals (linear).
    pub normal_texture_index: Option<usize>,
    /// Scalar multiplier applied to sampled XY normal map channels before reconstruction.
    pub normal_scale: f32,
    /// Optional index into the parent model's embedded texture list for G=roughness / B=metallic (linear).
    pub metallic_roughness_texture_index: Option<usize>,
    /// Optional index into the parent model's embedded texture list for baked ambient occlusion (linear R).
    pub occlusion_texture_index: Option<usize>,
    /// Blend strength applied when sampling the ambient occlusion channel `[0.0, 1.0]`.
    pub occlusion_strength: f32,
    /// Optional index into the parent model's embedded texture list for emissive radiance (sRGB).
    pub emissive_texture_index: Option<usize>,
    /// Linear RGB self-illumination multiplier combined with any emissive texture sample.
    pub emissive_factor: [f32; 3],
    /// Linear RGBA base color factor multiplied with vertex color and albedo texture.
    pub base_color: [f32; 4],
    /// Surface alpha compositing mode.
    pub alpha_mode: SubmeshAlphaMode,
    /// Threshold below which fragments are discarded when `alpha_mode` is [`SubmeshAlphaMode::Mask`].
    pub alpha_cutoff: f32,
    /// Uniform metallic factor in `[0.0, 1.0]`.
    pub metallic_factor: f32,
    /// Uniform roughness factor in `[0.0, 1.0]`.
    pub roughness_factor: f32,
    /// Dielectric specular reflectance factor in `[0.0, 1.0]` (`0.5` maps to `F0 = 0.04`).
    pub reflectance: f32,
    /// Disables backface culling for thin foliage, cloth, or open shells when `true`.
    pub double_sided: bool,
    /// UV tiling multiplier `[u_scale, v_scale]`.
    pub uv_scale: [f32; 2],
    /// Bitmask of [`uv1_channel_bits`] selecting `TEXCOORD_1` (`uv1`) per material texture slot.
    pub uv1_mask: u32,
}

impl Default for ModelSubmesh {
    fn default() -> Self {
        Self {
            start_index: 0,
            index_count: 0,
            texture_index: None,
            normal_texture_index: None,
            normal_scale: 1.0,
            metallic_roughness_texture_index: None,
            occlusion_texture_index: None,
            occlusion_strength: 1.0,
            emissive_texture_index: None,
            emissive_factor: [0.0, 0.0, 0.0],
            base_color: [1.0, 1.0, 1.0, 1.0],
            alpha_mode: SubmeshAlphaMode::Opaque,
            alpha_cutoff: 0.5,
            metallic_factor: 0.0,
            roughness_factor: 0.5,
            reflectance: 0.5,
            double_sided: false,
            uv_scale: [1.0, 1.0],
            uv1_mask: 0,
        }
    }
}
