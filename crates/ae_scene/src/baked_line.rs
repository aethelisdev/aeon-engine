// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent `CookedMesh` (`.aemesh`) baking and 2D polyline collider generation from
//! [`ae_plugin_api::LineRenderer`] ribbons.
//!
//! Reuses [`ae_world::CookedMesh`] (`AECKM001`) so baked lines reload identically via
//! `RenderState::load_model` and `RenderState::load_model_from_vfs` with zero GLTF overhead.

use ae_2d::{Collider2D, ColliderShape2D};
use ae_ecs::{Entity, World};
use ae_line::{BakedLineMesh, LineViewParams, bake_to_model_data, bake_to_polyline_collider_2d};
use ae_mesh::{ModelSubmesh, MorphTargetSet, ParsedModelData, Vertex};
use ae_plugin_api::{EntityGuid, LineRenderer, ModelId};
use ae_renderer::asset::{AssetHandle, AssetManager};
use ae_renderer::render::RenderState;
use ae_world::{AlignedBuffer, CookedAlphaMode, CookedMesh, CookedSubmesh};
use glam::{Mat4, Vec3};
use std::path::{Path, PathBuf};

/// Project-relative directory where editor-baked ribbon meshes are persisted as `.aemesh`.
pub const BAKED_LINES_DIR: &str = "Assets/BakedLines";

/// Returns the canonical project-relative `.aemesh` path for a baked ribbon identified by `guid`.
#[must_use]
pub fn baked_line_relative_path(guid: EntityGuid) -> String {
    format!("{BAKED_LINES_DIR}/{:032x}.aemesh", guid.0)
}

fn baked_to_vertices(baked: &BakedLineMesh) -> Option<(Vec<Vertex>, [f32; 3], [f32; 3])> {
    let tri_count = baked.indices.len() / 3;
    if baked.positions.is_empty() || tri_count == 0 {
        return None;
    }
    let count = baked.positions.len();
    let mut vertices = Vec::with_capacity(count);
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];

    for idx in 0..count {
        let pos = baked.positions[idx];
        let raw_n = baked.normals.get(idx).copied().unwrap_or([0.0, 0.0, 1.0]);
        let n_vec = Vec3::from_array(raw_n).normalize_or(Vec3::Z);
        let uv = baked.uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
        let c = baked.colors.get(idx).copied().unwrap_or([1.0; 4]);
        let ref_axis = if n_vec.x.abs() < 0.9 {
            Vec3::X
        } else {
            Vec3::Y
        };
        let t_vec = n_vec.cross(ref_axis).normalize_or(Vec3::X);

        for axis in 0..3 {
            let v = if pos[axis].is_finite() {
                pos[axis]
            } else {
                0.0
            };
            min[axis] = min[axis].min(v);
            max[axis] = max[axis].max(v);
        }
        vertices.push(Vertex {
            position: [
                if pos[0].is_finite() { pos[0] } else { 0.0 },
                if pos[1].is_finite() { pos[1] } else { 0.0 },
                if pos[2].is_finite() { pos[2] } else { 0.0 },
            ],
            color: [c[0].max(0.0), c[1].max(0.0), c[2].max(0.0)],
            normal: n_vec.to_array(),
            uv,
            tangent: [t_vec.x, t_vec.y, t_vec.z, 1.0],
            uv1: uv,
        });
    }
    if min[0] > max[0] {
        return None;
    }
    Some((vertices, min, max))
}

/// Converts a [`BakedLineMesh`] into a zero-parse [`CookedMesh`] (`AECKM001`) envelope payload.
///
/// Returns `None` for empty or degenerate ribbon geometry.
#[must_use]
pub fn baked_line_to_cooked_mesh(baked: &BakedLineMesh) -> Option<CookedMesh> {
    let (vertices, min, max) = baked_to_vertices(baked)?;
    let tri_indices_len = (baked.indices.len() / 3) * 3;
    let indices = &baked.indices[..tri_indices_len];
    let submesh = CookedSubmesh {
        start_index: 0,
        index_count: indices.len() as u32,
        texture_index: None,
        normal_texture_index: None,
        normal_scale: 1.0,
        metallic_roughness_texture_index: None,
        occlusion_texture_index: None,
        occlusion_strength: 1.0,
        emissive_texture_index: None,
        emissive_factor: [0.0; 3],
        base_color: [1.0; 4],
        alpha_mode: CookedAlphaMode::Opaque,
        alpha_cutoff: 0.5,
        metallic_factor: 0.0,
        roughness_factor: 0.55,
        reflectance: 0.5,
        double_sided: true,
        uv_scale: [1.0, 1.0],
        uv1_mask: 0,
    };
    Some(CookedMesh {
        min,
        max,
        vertex_stride: core::mem::size_of::<Vertex>() as u32,
        vertex_count: vertices.len() as u32,
        index_count: indices.len() as u32,
        submeshes: vec![submesh],
        vertices: AlignedBuffer::from_slice(bytemuck::cast_slice(&vertices)),
        indices: AlignedBuffer::from_slice(bytemuck::cast_slice(indices)),
    })
}

/// Converts a [`BakedLineMesh`] into a CPU [`ParsedModelData`] ready for runtime GPU upload.
#[must_use]
pub fn baked_line_to_parsed_model(
    baked: &BakedLineMesh,
    canonical_path: PathBuf,
    final_name: String,
) -> Option<ParsedModelData> {
    let (all_vertices, min, max) = baked_to_vertices(baked)?;
    let tri_indices_len = (baked.indices.len() / 3) * 3;
    let all_indices = baked.indices[..tri_indices_len].to_vec();
    let raw_positions = all_vertices.iter().map(|v| v.position).collect();
    let original_path = canonical_path.to_string_lossy().into_owned();
    let submeshes = vec![ModelSubmesh {
        start_index: 0,
        index_count: all_indices.len() as u32,
        texture_index: None,
        normal_texture_index: None,
        normal_scale: 1.0,
        metallic_roughness_texture_index: None,
        occlusion_texture_index: None,
        occlusion_strength: 1.0,
        emissive_texture_index: None,
        emissive_factor: [0.0; 3],
        base_color: [1.0; 4],
        alpha_mode: ae_mesh::SubmeshAlphaMode::Opaque,
        alpha_cutoff: 0.5,
        metallic_factor: 0.0,
        roughness_factor: 0.55,
        reflectance: 0.5,
        double_sided: true,
        uv_scale: [1.0, 1.0],
        uv1_mask: 0,
    }];
    Some(ParsedModelData {
        all_vertices,
        all_indices,
        raw_positions,
        raw_skin_vertices: Vec::new(),
        morph_targets: MorphTargetSet::default(),
        min,
        max,
        canonical_path,
        original_path,
        final_name,
        skeleton: None,
        animations: Vec::new(),
        default_texture: None,
        embedded_textures: Vec::new(),
        submeshes,
    })
}

/// Serializes `baked` as `Assets/BakedLines/<guid>.aemesh` under `project_root`.
///
/// # Errors
/// Returns an error if the mesh is degenerate, encoding fails, or disk I/O fails.
pub fn save_baked_line_to_disk(
    project_root: &Path,
    guid: EntityGuid,
    baked: &BakedLineMesh,
) -> Result<(String, PathBuf), String> {
    let cooked =
        baked_line_to_cooked_mesh(baked).ok_or_else(|| "baked line mesh is empty".to_owned())?;
    let bytes = cooked
        .encode()
        .map_err(|e| format!("failed to encode baked line CookedMesh: {e}"))?;
    let rel_path = baked_line_relative_path(guid);
    let full_path = project_root.join(&rel_path);
    if let Some(parent) = full_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create baked line directory: {e}"))?;
    }
    std::fs::write(&full_path, bytes).map_err(|e| {
        format!(
            "failed to write baked line file '{}': {e}",
            full_path.display()
        )
    })?;
    Ok((rel_path, full_path))
}

/// Descriptor grouping inputs for [`bake_line_to_model_persistent`].
pub struct BakeLineModelRequest<'a> {
    /// Project root directory containing `Assets/BakedLines/`.
    pub project_root: &'a Path,
    /// Source ribbon component to tessellate.
    pub source_line: &'a LineRenderer,
    /// World transform matrix applied when baking `LineSpace::Local` points.
    pub world_matrix: Mat4,
    /// Active camera view parameters for `LineAlignment::View` ribbons.
    pub view: &'a LineViewParams,
    /// Target entity receiving the uploaded `ModelId`.
    pub target: Entity,
    /// Persistent GUID naming `Assets/BakedLines/<guid>.aemesh`.
    pub target_guid: EntityGuid,
}

/// Bakes a [`LineRenderer`] to disk (`Assets/BakedLines/<guid>.aemesh`), uploads it into
/// `asset_manager.models`, registers `model_path_map`, and assigns [`ModelId`] onto `target`.
///
/// # Errors
/// Returns an error if baking, encoding, disk I/O, or GPU upload fails.
pub fn bake_line_to_model_persistent(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    req: BakeLineModelRequest<'_>,
) -> Result<(AssetHandle, String), String> {
    let baked = bake_to_model_data(req.source_line, req.world_matrix, req.view);
    let cooked =
        baked_line_to_cooked_mesh(&baked).ok_or_else(|| "baked line mesh is empty".to_owned())?;
    let (rel_path, full_path) = save_baked_line_to_disk(req.project_root, req.target_guid, &baked)?;
    let canon = std::fs::canonicalize(&full_path).unwrap_or(full_path);
    // Force overwrite if a previous bake already registered the same target GUID path.
    if let Some(old_handle) = asset_manager.model_path_map.remove(&canon) {
        asset_manager.models.remove(old_handle);
    }
    let (handle, _min, _max) =
        render_state.upload_cooked_mesh(asset_manager, canon, &rel_path, &cooked)?;
    let _ = world.insert_one(req.target, ModelId(handle));
    Ok((handle, rel_path))
}

/// Bakes a [`LineRenderer`] spine into a [`Collider2D`] carrying `ColliderShape2D::Polyline`.
///
/// Returns `None` when fewer than 2 valid simplified vertices remain.
#[must_use]
pub fn bake_line_to_collider_2d_component(
    line: &LineRenderer,
    world_matrix: Mat4,
    tolerance: f32,
) -> Option<Collider2D> {
    let safe_tol = if tolerance.is_finite() {
        tolerance.max(0.0)
    } else {
        0.0
    };
    let vertices = bake_to_polyline_collider_2d(line, world_matrix, safe_tol);
    if vertices.len() < 2 {
        return None;
    }
    let closed = line.closed_loop && vertices.len() >= 3;
    Some(Collider2D {
        shape: ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius: 0.0,
        },
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::LineSpace;

    #[test]
    fn test_baked_line_cooked_mesh_disk_round_trip_and_collider_2d() {
        let line = LineRenderer {
            points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0]],
            space: LineSpace::World,
            width_multiplier: 0.4,
            closed_loop: false,
            ..Default::default()
        };
        let view = LineViewParams::default();
        let baked = bake_to_model_data(&line, Mat4::IDENTITY, &view);
        assert!(!baked.positions.is_empty());
        assert!(!baked.indices.is_empty());

        let guid = EntityGuid::from_raw(0xABCD_1234_5678_90EF_1122_3344_5566_7788);
        let tmp_dir = std::env::temp_dir().join(format!("aeon_baked_line_test_{:x}", guid.0));
        let (rel, full) = save_baked_line_to_disk(&tmp_dir, guid, &baked).expect("save baked line");
        assert!(rel.starts_with(BAKED_LINES_DIR) && rel.ends_with(".aemesh"));
        assert!(full.exists());

        let raw = std::fs::read(&full).expect("read baked file");
        assert!(raw.starts_with(&ae_world::COOKED_MESH_MAGIC));
        let decoded = CookedMesh::decode(&raw).expect("decode CookedMesh");
        let verts = decoded.vertices_as::<Vertex>().expect("cast vertices");
        let idxs = decoded.indices_as_u32().expect("cast indices");
        assert_eq!(verts.len(), baked.positions.len());
        assert_eq!(idxs.len(), (baked.indices.len() / 3) * 3);
        assert_eq!(decoded.submeshes.len(), 1);
        assert!(decoded.min[0] <= decoded.max[0]);

        let col = bake_line_to_collider_2d_component(&line, Mat4::IDENTITY, f32::NAN)
            .expect("bake collider 2d");
        match col.shape {
            ColliderShape2D::Polyline {
                vertices,
                closed,
                edge_radius,
            } => {
                assert_eq!(vertices.len(), 3);
                assert!(!closed);
                assert_eq!(edge_radius, 0.0);
            }
            other => panic!("expected Polyline, got {other:?}"),
        }

        // Negative boundary: single-point line produces no mesh and no collider.
        let empty_line = LineRenderer {
            points: vec![[0.0, 0.0, 0.0]],
            ..Default::default()
        };
        let empty_baked = bake_to_model_data(&empty_line, Mat4::IDENTITY, &view);
        assert!(baked_line_to_cooked_mesh(&empty_baked).is_none());
        assert!(save_baked_line_to_disk(&tmp_dir, guid, &empty_baked).is_err());
        assert!(bake_line_to_collider_2d_component(&empty_line, Mat4::IDENTITY, 0.1).is_none());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
