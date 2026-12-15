// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # GPU Render Asset Data Models
//!
//! Structures for uploaded GPU textures and 3D model buffers paired with `ae_mesh` payloads.

use ae_mesh::{ModelSubmesh, MorphTargetSet, SkinVertex, Vertex, compute_aabb_bounding_radius};

/// GPU-uploaded texture with its view, sampler, single-texture bind group, canonical path,
/// revision counter, and pixel dimensions.
pub struct TextureAsset {
    /// Sampled GPU texture view shared cleanly across multi-map PBR material bind groups.
    pub view: wgpu::TextureView,
    /// Configured GPU texture sampler shared with sprite, cutout, and PBR material bind groups.
    pub sampler: wgpu::Sampler,
    /// Single-texture WGPU bind group used by 2D sprites and cutout shadow passes.
    pub bind_group: wgpu::BindGroup,
    /// Monotonic hot-reload revision counter invalidating cached multi-map material bind groups.
    pub revision: u64,
    /// Absolute canonical path on local disk for memory deduplication.
    pub source_path: String,
    /// Width of the texture image in pixels.
    pub width: u32,
    /// Height of the texture image in pixels.
    pub height: u32,
}

/// Pre-allocated GPU storage/uniform buffers binding a [`ModelAsset`] into
/// [`ae_pbr::MorphSkinPipeline`].
pub struct ModelDeformationGpu {
    /// Uniform parameters (`vertex_count`, `morph_count`, `joint_count`, `apply_skinning`).
    pub params_buffer: wgpu::Buffer,
    /// Read-only storage buffer containing unmodified [`ae_mesh::GpuSkinVertex`] bind data.
    pub bind_vertices_buffer: wgpu::Buffer,
    /// Read-only storage buffer holding flattened [`ae_mesh::GpuMorphDelta`] displacements.
    pub morph_deltas_buffer: wgpu::Buffer,
    /// Writable float array storing live morph-target weights.
    pub morph_weights_buffer: wgpu::Buffer,
    /// Writable `mat4x4<f32>` array storing live skinning joint matrices.
    pub joint_matrices_buffer: wgpu::Buffer,
    /// Group-0 bind group linking bind/delta/weight/matrix buffers to `ModelAsset::vertex_buffer`.
    pub bind_group: wgpu::BindGroup,
    /// Allocated vertex capacity for compute dispatch bounds.
    pub vertex_count: u32,
    /// Maximum morph target weights accepted by `morph_weights_buffer`.
    pub max_morphs: usize,
    /// Maximum joint matrices accepted by `joint_matrices_buffer`.
    pub max_joints: usize,
}

/// GPU-uploaded 3D model asset with vertex/index buffers, AABB bounds,
/// and raw mesh data for physics shape generation.
pub struct ModelAsset {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub num_indices: u32,
    pub source_path: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Raw positions extracted for physics shape generation (Trimesh / ConvexHull)
    pub raw_vertices: Vec<[f32; 3]>,
    /// Raw indices extracted for physics shape generation (Trimesh / ConvexHull)
    pub raw_indices: Vec<u32>,
    /// Raw skinning vertex data for CPU animation matrix evaluation
    pub raw_skin_vertices: Vec<SkinVertex>,
    /// Extracted blend-shape morph target displacement channels covering `gpu_vertices`.
    pub morph_targets: MorphTargetSet,
    /// Optional GPU compute deformation buffers (`MORPH -> SKIN`) when model is deformable.
    pub gpu_deform: Option<ModelDeformationGpu>,
    /// CPU mirror of GPU vertices for real-time WGPU queue.write_buffer updates
    pub gpu_vertices: Vec<Vertex>,
    /// Skeleton hierarchy (if model contains bones/skinning)
    pub skeleton: Option<ae_animation::Skeleton>,
    /// Animation clips embedded in the 3D model
    pub animations: Vec<ae_animation::AnimationClip>,
    /// Default embedded texture handle extracted from GLTF/GLB/FBX materials
    pub default_texture: Option<crate::asset::AssetHandle>,
    /// All textures embedded in the model mapped by image index
    pub embedded_textures: Vec<crate::asset::AssetHandle>,
    /// Submesh index ranges with their corresponding material/texture bindings
    pub submeshes: Vec<ModelSubmesh>,
}

impl ModelAsset {
    /// Computes the bounding sphere radius from AABB center and half-diagonal.
    ///
    /// Uses the distance from AABB center to any corner (half-diagonal), which
    /// correctly handles off-center models where `min`/`max` are far from origin.
    /// Falls back to `max(origin_distances)` for backward compatibility with
    /// origin-centered models. Minimum clamped to `1.0` to prevent zero-radius culling.
    pub fn bounding_radius(&self) -> f32 {
        compute_aabb_bounding_radius(self.min, self.max)
    }
}
