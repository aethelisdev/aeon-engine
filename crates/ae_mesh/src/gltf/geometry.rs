// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! glTF 2.0 scene graph traversal and primitive mesh geometry extraction.

use super::animation_extras::parse_mesh_morph_target_names;
use crate::morph::{GpuMorphDelta, MorphTargetSet, PrimitiveMorphSlice, assemble_morph_target_set};
use crate::submesh::{ModelSubmesh, SubmeshAlphaMode, uv1_channel_bits};
use crate::vertex::{SkinVertex, Vertex};
use std::path::Path;

/// Extracted full scene geometry, submesh slices, skinning attributes, and AABB bounds.
#[derive(Debug, Clone)]
pub struct ParsedGltfGeometry {
    /// Flattened object-space vertices across all scene meshes and primitives.
    pub all_vertices: Vec<Vertex>,
    /// Triangle index stream referencing `all_vertices`.
    pub all_indices: Vec<u32>,
    /// Raw positions parallel to `all_vertices` for physics mesh generation.
    pub raw_positions: Vec<[f32; 3]>,
    /// Optional per-vertex skinning bind attributes when `has_skeleton` is set.
    pub raw_skin_vertices: Vec<SkinVertex>,
    /// Extracted blend-shape morph target displacement channels covering `all_vertices`.
    pub morph_targets: MorphTargetSet,
    /// Contiguous submesh draw ranges and PBR surface parameters.
    pub submeshes: Vec<ModelSubmesh>,
    /// Minimum corner `[x, y, z]` of the extracted geometry AABB.
    pub min: [f32; 3],
    /// Maximum corner `[x, y, z]` of the extracted geometry AABB.
    pub max: [f32; 3],
}

/// Lightweight raw mesh geometry (positions, normals, triangle indices) without
/// animations, materials, or textures, intended for thumbnail rasterizers.
#[derive(Debug, Clone, PartialEq)]
pub struct RawMeshGeometry {
    /// Vertex positions `[x, y, z]`.
    pub vertices: Vec<[f32; 3]>,
    /// Vertex normals `[nx, ny, nz]` matching `vertices.len()`.
    pub normals: Vec<[f32; 3]>,
    /// Triangle indices referencing `vertices`.
    pub indices: Vec<u32>,
}

/// Extracts raw positions, normals, and triangle indices from a `.gltf` or `.glb` file on disk.
///
/// Returns `None` if the extension is not `.gltf`/`.glb`, loading fails, or the model
/// contains zero vertex positions.
#[must_use]
pub fn parse_gltf_raw_geometry(path: &Path) -> Option<RawMeshGeometry> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if ext != "gltf" && ext != "glb" {
        return None;
    }

    let (doc, buffers, _) = gltf::import(path).ok()?;
    let mut vertices = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();

    for mesh in doc.meshes() {
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
            let base_idx = vertices.len() as u32;

            if let Some(pos_iter) = reader.read_positions() {
                vertices.extend(pos_iter);
            }
            if let Some(norm_iter) = reader.read_normals() {
                normals.extend(norm_iter);
            }
            if let Some(idx_iter) = reader.read_indices() {
                indices.extend(idx_iter.into_u32().map(|idx| base_idx + idx));
            }
        }
    }

    if vertices.is_empty() {
        return None;
    }

    normals.resize(vertices.len(), [0.0, 1.0, 0.0]);
    if indices.is_empty() {
        indices.extend(0..vertices.len() as u32);
    }

    Some(RawMeshGeometry {
        vertices,
        normals,
        indices,
    })
}

/// Traverses a glTF scene node hierarchy and extracts all primitive geometry with
/// world node transforms baked into static primitives.
#[must_use]
pub fn parse_gltf_scene_geometry(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    _images: &[gltf::image::Data],
    has_skeleton: bool,
) -> ParsedGltfGeometry {
    let mut all_vertices = Vec::new();
    let mut all_indices = Vec::new();
    let mut raw_positions = Vec::new();
    let mut raw_skin_vertices = Vec::new();
    let mut morph_slices = Vec::new();
    let mut submeshes = Vec::new();

    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];

    let has_real_skin = document.skins().next().is_some();
    let is_node_hierarchy = !has_real_skin && document.animations().next().is_some();

    let root_nodes: Vec<gltf::Node> = if let Some(default_scene) = document.default_scene() {
        default_scene.nodes().collect()
    } else if let Some(first_scene) = document.scenes().next() {
        first_scene.nodes().collect()
    } else {
        document.nodes().collect()
    };

    let mut ctx = GltfGeometryContext {
        buffers,
        all_vertices: &mut all_vertices,
        all_indices: &mut all_indices,
        raw_positions: &mut raw_positions,
        raw_skin_vertices: &mut raw_skin_vertices,
        morph_slices: &mut morph_slices,
        submeshes: &mut submeshes,
        min: &mut min,
        max: &mut max,
        has_skeleton,
        has_real_skin,
        is_node_hierarchy,
    };

    if !root_nodes.is_empty() {
        for root in &root_nodes {
            traverse_gltf_node(root, glam::Mat4::IDENTITY, &mut ctx);
        }
    } else {
        for mesh in document.meshes() {
            process_gltf_primitive_mesh(&mesh, mesh.index(), glam::Mat4::IDENTITY, &mut ctx);
        }
    }

    if min[0] > max[0] {
        min = [-0.5; 3];
        max = [0.5; 3];
    }

    let morph_targets = assemble_morph_target_set(all_vertices.len(), &morph_slices);

    ParsedGltfGeometry {
        all_vertices,
        all_indices,
        raw_positions,
        raw_skin_vertices,
        morph_targets,
        submeshes,
        min,
        max,
    }
}

struct GltfGeometryContext<'a> {
    buffers: &'a [gltf::buffer::Data],
    all_vertices: &'a mut Vec<Vertex>,
    all_indices: &'a mut Vec<u32>,
    raw_positions: &'a mut Vec<[f32; 3]>,
    raw_skin_vertices: &'a mut Vec<SkinVertex>,
    morph_slices: &'a mut Vec<PrimitiveMorphSlice>,
    submeshes: &'a mut Vec<ModelSubmesh>,
    min: &'a mut [f32; 3],
    max: &'a mut [f32; 3],
    has_skeleton: bool,
    has_real_skin: bool,
    is_node_hierarchy: bool,
}

fn traverse_gltf_node(
    node: &gltf::Node,
    parent_transform: glam::Mat4,
    ctx: &mut GltfGeometryContext<'_>,
) {
    let local_transform = glam::Mat4::from_cols_array_2d(&node.transform().matrix());
    let world_transform = parent_transform * local_transform;

    if let Some(mesh) = node.mesh() {
        process_gltf_primitive_mesh(&mesh, node.index(), world_transform, ctx);
    }

    for child in node.children() {
        traverse_gltf_node(&child, world_transform, ctx);
    }
}

fn resolve_alpha_mode(gltf_mode: gltf::material::AlphaMode) -> SubmeshAlphaMode {
    match gltf_mode {
        gltf::material::AlphaMode::Opaque => SubmeshAlphaMode::Opaque,
        gltf::material::AlphaMode::Mask => SubmeshAlphaMode::Mask,
        gltf::material::AlphaMode::Blend => SubmeshAlphaMode::Blend,
    }
}

fn channel_uv1_bit(tex_coord: u32, bit: u32) -> u32 {
    if tex_coord == 1 { bit } else { 0 }
}

fn process_gltf_primitive_mesh(
    mesh: &gltf::Mesh,
    node_index: usize,
    world_transform: glam::Mat4,
    ctx: &mut GltfGeometryContext<'_>,
) {
    let mat3 = glam::Mat3::from_mat4(world_transform);
    let det = mat3.determinant();
    let det_sign = if det < 0.0 { -1.0_f32 } else { 1.0_f32 };
    let normal_matrix = if det.abs() > 1e-6 {
        mat3.inverse().transpose()
    } else {
        glam::Mat3::IDENTITY
    };

    for primitive in mesh.primitives() {
        let mat = primitive.material();
        let pbr = mat.pbr_metallic_roughness();
        let base_color = pbr.base_color_factor();
        let metallic_factor = pbr.metallic_factor();
        let roughness_factor = pbr.roughness_factor();
        let base_color_tex = pbr.base_color_texture();
        let texture_index = base_color_tex
            .as_ref()
            .map(|t| t.texture().source().index());
        let mr_tex = pbr.metallic_roughness_texture();
        let metallic_roughness_texture_index =
            mr_tex.as_ref().map(|t| t.texture().source().index());
        let normal_tex = mat.normal_texture();
        let normal_texture_index = normal_tex.as_ref().map(|t| t.texture().source().index());
        let normal_scale = normal_tex.as_ref().map_or(1.0, |t| t.scale());
        let occlusion_tex = mat.occlusion_texture();
        let occlusion_texture_index = occlusion_tex.as_ref().map(|t| t.texture().source().index());
        let occlusion_strength = occlusion_tex.as_ref().map_or(1.0, |t| t.strength());
        let emissive_tex = mat.emissive_texture();
        let emissive_texture_index = emissive_tex.as_ref().map(|t| t.texture().source().index());
        let emissive_factor = mat.emissive_factor();
        let double_sided = mat.double_sided();

        let uv1_mask = base_color_tex.as_ref().map_or(0, |t| {
            channel_uv1_bit(t.tex_coord(), uv1_channel_bits::ALBEDO)
        }) | normal_tex.as_ref().map_or(0, |t| {
            channel_uv1_bit(t.tex_coord(), uv1_channel_bits::NORMAL)
        }) | mr_tex.as_ref().map_or(0, |t| {
            channel_uv1_bit(t.tex_coord(), uv1_channel_bits::METALLIC_ROUGHNESS)
        }) | occlusion_tex
            .as_ref()
            .map_or(0, |t| channel_uv1_bit(t.tex_coord(), uv1_channel_bits::AO))
            | emissive_tex.as_ref().map_or(0, |t| {
                channel_uv1_bit(t.tex_coord(), uv1_channel_bits::EMISSIVE)
            });

        let reader = primitive.reader(|buffer| Some(&ctx.buffers[buffer.index()]));
        let Some(pos_iter) = reader.read_positions() else {
            continue;
        };
        let mut norm_iter = reader.read_normals();
        let mut tan_iter = reader.read_tangents();
        let has_gltf_tangents = tan_iter.is_some();
        let mut col_iter = reader.read_colors(0).map(|c| c.into_rgb_f32());
        let mut tex_coord_iter = reader.read_tex_coords(0).map(|tc| tc.into_f32());
        let mut tex_coord1_iter = reader.read_tex_coords(1).map(|tc| tc.into_f32());
        let mut joint_iter = reader.read_joints(0).map(|j| j.into_u16());
        let mut weight_iter = reader.read_weights(0).map(|w| w.into_f32());

        let is_skinned = joint_iter.is_some() && weight_iter.is_some() && ctx.has_real_skin;
        let alpha_mode = resolve_alpha_mode(mat.alpha_mode());
        let alpha_cutoff = mat.alpha_cutoff().unwrap_or(0.5);

        let start_vertex = ctx.all_vertices.len() as u32;
        let start_index = ctx.all_indices.len() as u32;
        let skin_start = ctx.raw_skin_vertices.len();

        for raw_pos in pos_iter {
            let raw_norm = norm_iter
                .as_mut()
                .and_then(|n| n.next())
                .unwrap_or([0.0, 1.0, 0.0]);
            let raw_tan = tan_iter
                .as_mut()
                .and_then(|t| t.next())
                .unwrap_or([1.0, 0.0, 0.0, 1.0]);
            let color = col_iter
                .as_mut()
                .and_then(|c| c.next())
                .unwrap_or([1.0, 1.0, 1.0]);
            let uv = tex_coord_iter
                .as_mut()
                .and_then(|tc| tc.next())
                .unwrap_or([0.0, 0.0]);
            let uv1 = tex_coord1_iter
                .as_mut()
                .and_then(|tc| tc.next())
                .unwrap_or(uv);

            let (final_pos, final_norm, final_tan) = if is_skinned {
                (
                    raw_pos,
                    raw_norm,
                    crate::tangent::orthonormalize_tangent(raw_norm, raw_tan),
                )
            } else {
                let p4 = world_transform * glam::Vec4::new(raw_pos[0], raw_pos[1], raw_pos[2], 1.0);
                let n3 = (normal_matrix * glam::Vec3::new(raw_norm[0], raw_norm[1], raw_norm[2]))
                    .normalize_or_zero();
                let t3 = mat3 * glam::Vec3::new(raw_tan[0], raw_tan[1], raw_tan[2]);
                let n_arr = [n3.x, n3.y, n3.z];
                let t_arr = crate::tangent::orthonormalize_tangent(
                    n_arr,
                    [t3.x, t3.y, t3.z, raw_tan[3] * det_sign],
                );
                ([p4.x, p4.y, p4.z], n_arr, t_arr)
            };

            let (j_indices, j_weights) = if is_skinned {
                if let (Some(j_it), Some(w_it)) = (joint_iter.as_mut(), weight_iter.as_mut()) {
                    let raw_j = j_it.next().unwrap_or([0, 0, 0, 0]);
                    let raw_w = w_it.next().unwrap_or([0.0, 0.0, 0.0, 0.0]);
                    (
                        [
                            u32::from(raw_j[0]),
                            u32::from(raw_j[1]),
                            u32::from(raw_j[2]),
                            u32::from(raw_j[3]),
                        ],
                        raw_w,
                    )
                } else {
                    ([0, 0, 0, 0], [0.0, 0.0, 0.0, 0.0])
                }
            } else if ctx.is_node_hierarchy {
                ([node_index as u32, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])
            } else {
                ([0, 0, 0, 0], [0.0, 0.0, 0.0, 0.0])
            };

            for ((mn, mx), &p) in ctx.min.iter_mut().zip(ctx.max.iter_mut()).zip(&final_pos) {
                if p < *mn {
                    *mn = p;
                }
                if p > *mx {
                    *mx = p;
                }
            }

            ctx.all_vertices.push(Vertex {
                position: final_pos,
                color,
                normal: final_norm,
                uv,
                tangent: final_tan,
                uv1,
            });
            ctx.raw_positions.push(final_pos);

            if ctx.has_skeleton {
                let (bind_pos, bind_norm, bind_tan) = if is_skinned {
                    (raw_pos, raw_norm, final_tan)
                } else {
                    (final_pos, final_norm, final_tan)
                };
                ctx.raw_skin_vertices.push(SkinVertex {
                    bind_position: bind_pos,
                    bind_normal: bind_norm,
                    bind_tangent: bind_tan,
                    joint_indices: j_indices,
                    joint_weights: j_weights,
                });
            }
        }

        let vert_count = ctx.all_vertices.len().saturating_sub(start_vertex as usize);
        if vert_count > 0 {
            let mut targets_vecs = Vec::new();
            for (pos_deltas, norm_deltas, _) in reader.read_morph_targets() {
                let mut deltas = vec![GpuMorphDelta::default(); vert_count];
                if let Some(p_iter) = pos_deltas {
                    for (dst, d) in deltas.iter_mut().zip(p_iter) {
                        let transformed = if is_skinned {
                            glam::Vec3::from_array(d)
                        } else {
                            mat3 * glam::Vec3::from_array(d)
                        };
                        dst.pos_delta = [transformed.x, transformed.y, transformed.z, 0.0];
                    }
                }
                if let Some(n_iter) = norm_deltas {
                    for (dst, d) in deltas.iter_mut().zip(n_iter) {
                        let transformed = if is_skinned {
                            glam::Vec3::from_array(d)
                        } else {
                            normal_matrix * glam::Vec3::from_array(d)
                        };
                        dst.normal_delta = [transformed.x, transformed.y, transformed.z, 0.0];
                    }
                }
                targets_vecs.push(deltas);
            }
            if !targets_vecs.is_empty() {
                ctx.morph_slices.push(PrimitiveMorphSlice {
                    start_vertex: start_vertex as usize,
                    vertex_count: vert_count,
                    names: parse_mesh_morph_target_names(mesh),
                    targets: targets_vecs,
                });
            }
        }

        let mut local_indices = Vec::new();
        if let Some(indices) = reader.read_indices() {
            for idx in indices.into_u32() {
                local_indices.push(idx);
                ctx.all_indices.push(start_vertex + idx);
            }
        }

        if !has_gltf_tangents {
            let prim_verts = &mut ctx.all_vertices[start_vertex as usize..];
            if local_indices.is_empty() {
                crate::tangent::compute_triangle_list_tangents(prim_verts);
            } else {
                crate::tangent::compute_indexed_tangents(prim_verts, &local_indices);
            }
            if ctx.has_skeleton {
                for (skin_v, v) in ctx.raw_skin_vertices[skin_start..]
                    .iter_mut()
                    .zip(prim_verts.iter())
                {
                    skin_v.bind_tangent = v.tangent;
                }
            }
        }

        let index_count = (ctx.all_indices.len() as u32) - start_index;
        if index_count > 0 {
            ctx.submeshes.push(ModelSubmesh {
                start_index,
                index_count,
                texture_index,
                normal_texture_index,
                normal_scale,
                metallic_roughness_texture_index,
                occlusion_texture_index,
                occlusion_strength,
                emissive_texture_index,
                emissive_factor,
                base_color,
                alpha_mode,
                alpha_cutoff,
                metallic_factor,
                roughness_factor,
                reflectance: 0.5,
                double_sided,
                uv_scale: [1.0, 1.0],
                uv1_mask,
            });
        }
    }
}
