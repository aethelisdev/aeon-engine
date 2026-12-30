// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 3D Model GPU buffer upload and asset deduplication logic.

use crate::render::RenderState;
use crate::render::types::{ModelAsset, ModelDeformationGpu};
use ae_mesh::{
    GpuMorphDelta, ModelSubmesh, MorphTargetSet, ParsedModelData, SubmeshAlphaMode, Vertex,
    is_safe_path, parse_gltf_bytes, parse_gltf_file,
};
use wgpu::util::DeviceExt;

impl RenderState {
    /// Uploads pre-parsed model data (vertices, indices) to GPU buffers and registers
    /// the asset in the manager with deduplication.
    pub fn upload_model_data(
        &self,
        assets: &mut crate::asset::AssetManager,
        data: ParsedModelData,
    ) -> (crate::asset::AssetHandle, [f32; 3], [f32; 3]) {
        // If it was loaded while we were parsing (and has not been evicted)
        if let Some(&id) = assets.model_path_map.get(&data.canonical_path)
            && assets.models.get(id).is_some()
        {
            return (id, data.min, data.max);
        }

        let v_label = format!("{} Vertex Buffer", data.original_path);
        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&v_label),
                contents: bytemuck::cast_slice(&data.all_vertices),
                usage: wgpu::BufferUsages::VERTEX
                    | wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
            });

        let i_label = format!("{} Index Buffer", data.original_path);
        let index_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&i_label),
                contents: bytemuck::cast_slice(&data.all_indices),
                usage: wgpu::BufferUsages::INDEX,
            });

        let gpu_deform = if let Some(ref r3d) = self.r3d
            && (!data.raw_skin_vertices.is_empty() || !data.morph_targets.is_empty())
        {
            Some(build_model_deformation_gpu(
                &self.device,
                &r3d.pipelines.morph_skin.bind_group_layout,
                &vertex_buffer,
                &data,
            ))
        } else {
            None
        };

        let mut embedded_textures = Vec::new();
        for (i, cpu_tex) in data.embedded_textures.into_iter().enumerate() {
            let tex_path = data
                .canonical_path
                .with_extension(format!("embedded_tex_{}", i));
            let tex_label = format!("{}_tex_{}", data.original_path, i);
            embedded_textures
                .push(self.upload_cpu_texture_data(assets, tex_path, cpu_tex, &tex_label));
        }

        let default_texture = embedded_textures.first().copied();

        let source_path_str = data.canonical_path.to_string_lossy().to_string();
        let handle = assets.models.insert(ModelAsset {
            vertex_buffer,
            index_buffer,
            num_indices: data.all_indices.len() as u32,
            source_path: source_path_str,
            min: data.min,
            max: data.max,
            raw_vertices: data.raw_positions,
            raw_indices: data.all_indices,
            raw_skin_vertices: data.raw_skin_vertices,
            morph_targets: data.morph_targets,
            gpu_deform,
            gpu_vertices: data.all_vertices,
            skeleton: data.skeleton,
            animations: data.animations,
            default_texture,
            embedded_textures,
            submeshes: data.submeshes,
        });

        assets.model_path_map.insert(data.canonical_path, handle);

        (handle, data.min, data.max)
    }

    /// Uploads a pre-cooked [`ae_world::CookedMesh`] directly to GPU vertex/index buffers
    /// using safe zero-parse `bytemuck::try_cast_slice` without invoking `gltf`.
    ///
    /// # Errors
    /// Returns an error string if the cooked vertex stride mismatches [`Vertex`] or casts fail.
    pub fn upload_cooked_mesh(
        &self,
        assets: &mut crate::asset::AssetManager,
        canonical_key: std::path::PathBuf,
        virtual_path: &str,
        cooked: &ae_world::CookedMesh,
    ) -> Result<(crate::asset::AssetHandle, [f32; 3], [f32; 3]), String> {
        if let Some(&id) = assets.model_path_map.get(&canonical_key)
            && assets.models.get(id).is_some()
        {
            return Ok((id, cooked.min, cooked.max));
        }
        let vertices = cooked
            .vertices_as::<Vertex>()
            .map_err(|e| format!("CookedMesh vertex layout mismatch: {e}"))?;
        let indices = cooked
            .indices_as_u32()
            .map_err(|e| format!("CookedMesh index layout mismatch: {e}"))?;

        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(virtual_path),
                contents: cooked.vertices.as_bytes(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            });
        let index_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(virtual_path),
                contents: cooked.indices.as_bytes(),
                usage: wgpu::BufferUsages::INDEX,
            });

        let raw_vertices: Vec<[f32; 3]> = vertices.iter().map(|v| v.position).collect();
        let submeshes = cooked
            .submeshes
            .iter()
            .map(|sub| ModelSubmesh {
                start_index: sub.start_index,
                index_count: sub.index_count,
                texture_index: sub.texture_index.map(|i| i as usize),
                normal_texture_index: sub.normal_texture_index.map(|i| i as usize),
                normal_scale: sub.normal_scale,
                metallic_roughness_texture_index: sub
                    .metallic_roughness_texture_index
                    .map(|i| i as usize),
                occlusion_texture_index: sub.occlusion_texture_index.map(|i| i as usize),
                occlusion_strength: sub.occlusion_strength,
                emissive_texture_index: sub.emissive_texture_index.map(|i| i as usize),
                emissive_factor: sub.emissive_factor,
                base_color: sub.base_color,
                alpha_mode: match sub.alpha_mode {
                    ae_world::CookedAlphaMode::Opaque => SubmeshAlphaMode::Opaque,
                    ae_world::CookedAlphaMode::Mask => SubmeshAlphaMode::Mask,
                    ae_world::CookedAlphaMode::Blend => SubmeshAlphaMode::Blend,
                },
                alpha_cutoff: sub.alpha_cutoff,
                metallic_factor: sub.metallic_factor,
                roughness_factor: sub.roughness_factor,
                reflectance: sub.reflectance,
                double_sided: sub.double_sided,
                uv_scale: sub.uv_scale,
                uv1_mask: sub.uv1_mask,
            })
            .collect();

        let handle = assets.models.insert(ModelAsset {
            vertex_buffer,
            index_buffer,
            num_indices: indices.len() as u32,
            source_path: virtual_path.to_string(),
            min: cooked.min,
            max: cooked.max,
            raw_vertices,
            raw_indices: indices.to_vec(),
            raw_skin_vertices: Vec::new(),
            morph_targets: MorphTargetSet::default(),
            gpu_deform: None,
            gpu_vertices: vertices.to_vec(),
            skeleton: None,
            animations: Vec::new(),
            default_texture: None,
            embedded_textures: Vec::new(),
            submeshes,
        });
        assets.model_path_map.insert(canonical_key, handle);
        Ok((handle, cooked.min, cooked.max))
    }

    /// Loads a model from a [`ae_world::VfsProvider`], accepting either pre-cooked [`CookedMesh`]
    /// (`AECKM001`, zero GLTF parsing) or raw `.glb` binary streams.
    pub fn load_model_from_vfs(
        &self,
        assets: &mut crate::asset::AssetManager,
        vfs: &dyn ae_world::VfsProvider,
        virtual_path: &str,
    ) -> (crate::asset::AssetHandle, [f32; 3], [f32; 3]) {
        let Ok(clean_key) = ae_world::sanitize_virtual_path(virtual_path) else {
            return (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3]);
        };
        if let Some(&id) = assets.model_path_map.get(&clean_key) {
            let (min, max) = assets
                .models
                .get(id)
                .map(|m| (m.min, m.max))
                .unwrap_or(([0.0; 3], [0.0; 3]));
            return (id, min, max);
        }
        let Ok(bytes) = vfs.read_bytes(virtual_path) else {
            return (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3]);
        };
        if bytes.starts_with(&ae_world::COOKED_MESH_MAGIC)
            && let Ok(cooked) = ae_world::CookedMesh::decode(&bytes)
            && let Ok(res) =
                self.upload_cooked_mesh(assets, clean_key.clone(), virtual_path, &cooked)
        {
            return res;
        }
        match parse_gltf_bytes(&bytes, clean_key, virtual_path, String::new()) {
            Ok(parsed) => self.upload_model_data(assets, parsed),
            Err(e) => {
                log::error!("Failed to load VFS model '{virtual_path}': {e}");
                (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3])
            }
        }
    }

    /// Synchronous model loader: parses GLTF file, extracts mesh data with AABB bounds,
    /// and uploads to GPU. Includes path deduplication.
    pub fn load_model(
        &self,
        assets: &mut crate::asset::AssetManager,
        path: &str,
    ) -> (crate::asset::AssetHandle, [f32; 3], [f32; 3]) {
        if !is_safe_path(path) {
            core::hint::cold_path();
            log::error!("[SECURITY ERROR] Blocked unsafe model load path: {}", path);
            return (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3]);
        }

        // --- DEDUPLICATION LOGIC ---
        let canonical_path = match std::fs::canonicalize(path) {
            Ok(p) => p,
            Err(e) => {
                core::hint::cold_path();
                log::error!(
                    "[ERROR] Failed to canonicalize model path '{}': {}",
                    path,
                    e
                );
                return (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3]);
            }
        };

        if let Some(&id) = assets.model_path_map.get(&canonical_path)
            && assets.models.get(id).is_some()
        {
            log::info!(
                "Model already loaded, returning existing ID: {:?}",
                canonical_path
            );
            let (min, max) = assets
                .models
                .get(id)
                .map(|m| (m.min, m.max))
                .unwrap_or(([0.0; 3], [0.0; 3]));
            return (id, min, max);
        }

        if has_cooked_mesh_magic(&canonical_path) {
            let bytes = match std::fs::read(&canonical_path) {
                Ok(b) => b,
                Err(e) => {
                    log::error!("Failed to read cooked mesh '{}': {e}", path);
                    return (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3]);
                }
            };
            return match ae_world::CookedMesh::decode(&bytes).and_then(|cooked| {
                self.upload_cooked_mesh(assets, canonical_path, path, &cooked)
                    .map_err(ae_world::WorldIoError::InvalidLayout)
            }) {
                Ok(res) => res,
                Err(e) => {
                    log::error!("Failed to decode/upload cooked mesh '{path}': {e}");
                    (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3])
                }
            };
        }

        match parse_gltf_file(path, String::new()) {
            Ok(data) => self.upload_model_data(assets, data),
            Err(e) => {
                core::hint::cold_path();
                log::error!("{}", e);
                (crate::asset::AssetHandle::default(), [0.0; 3], [0.0; 3])
            }
        }
    }
}

fn has_cooked_mesh_magic(path: &std::path::Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 8];
    file.read_exact(&mut magic).is_ok() && magic == ae_world::COOKED_MESH_MAGIC
}

fn build_model_deformation_gpu(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    vertex_buffer: &wgpu::Buffer,
    data: &ParsedModelData,
) -> ModelDeformationGpu {
    let vertex_count = data.all_vertices.len().max(1) as u32;
    let bind_vertices = data.gpu_bind_vertices();
    let deltas: &[GpuMorphDelta] = if data.morph_targets.deltas.is_empty() {
        &[GpuMorphDelta::default()]
    } else {
        &data.morph_targets.deltas
    };
    let max_morphs = data.morph_targets.target_count.max(1);
    let max_joints = data
        .skeleton
        .as_ref()
        .map_or(1, ae_animation::Skeleton::len)
        .max(1);

    let params_init = ae_pbr::MorphSkinParamsUniform {
        vertex_count: data.all_vertices.len() as u32,
        morph_count: data.morph_targets.target_count as u32,
        joint_count: max_joints as u32,
        apply_skinning: u32::from(!data.raw_skin_vertices.is_empty()),
    };

    let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("MorphSkin Params Buffer"),
        contents: bytemuck::bytes_of(&params_init),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let bind_vertices_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("MorphSkin Bind Vertices"),
        contents: bytemuck::cast_slice(&bind_vertices),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let morph_deltas_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("MorphSkin Deltas"),
        contents: bytemuck::cast_slice(deltas),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let zero_weights = vec![0.0f32; max_morphs];
    let morph_weights_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("MorphSkin Weights"),
        contents: bytemuck::cast_slice(&zero_weights),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    });
    let identity_joints = vec![ae_animation::JointMatrix::default(); max_joints];
    let joint_matrices_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("MorphSkin Joint Matrices"),
        contents: bytemuck::cast_slice(&identity_joints),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("MorphSkin Model Bind Group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: bind_vertices_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: morph_deltas_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: morph_weights_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: joint_matrices_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: vertex_buffer.as_entire_binding(),
            },
        ],
    });

    ModelDeformationGpu {
        params_buffer,
        bind_vertices_buffer,
        morph_deltas_buffer,
        morph_weights_buffer,
        joint_matrices_buffer,
        bind_group,
        vertex_count,
        max_morphs,
        max_joints,
    }
}
