// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent `CookedMesh` (`.aemesh`) baking and 2D polyline collider generation from
//! [`ae_plugin_api::LineRenderer`] ribbons.
//!
//! Reuses [`ae_world::CookedMesh`] (`AECKM001`) so baked lines reload identically via
//! `RenderState::load_model` and `RenderState::load_model_from_vfs` with zero GLTF overhead.

use ae_2d::{Collider2D, ColliderShape2D};
use ae_ecs::{Entity, World};
use ae_line::{
    BakedLineMesh, LineViewParams, bake_to_model_data_in_space, bake_to_polyline_collider_2d,
};
use ae_mesh::Vertex;
use ae_plugin_api::{BoundingRadius, EntityGuid, LineRenderer, ModelId};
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
        let tangent = baked.tangents.get(idx).copied().unwrap_or_else(|| {
            let ref_axis = if n_vec.x.abs() < 0.9 {
                Vec3::X
            } else {
                Vec3::Y
            };
            let t = n_vec.cross(ref_axis).normalize_or(Vec3::X);
            [t.x, t.y, t.z, 1.0]
        });

        let px = if pos[0].is_finite() { pos[0] } else { 0.0 };
        let py = if pos[1].is_finite() { pos[1] } else { 0.0 };
        let pz = if pos[2].is_finite() { pos[2] } else { 0.0 };
        min = [min[0].min(px), min[1].min(py), min[2].min(pz)];
        max = [max[0].max(px), max[1].max(py), max[2].max(pz)];

        vertices.push(Vertex {
            position: [px, py, pz],
            color: [c[0].max(0.0), c[1].max(0.0), c[2].max(0.0)],
            normal: n_vec.to_array(),
            uv,
            tangent,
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
/// Honors `alpha_mode` (`Opaque` / `Mask` / `Blend`) so transparent gradient lines preserve
/// blending semantics when converted to standalone models. Returns `None` for degenerate meshes.
#[must_use]
pub fn baked_line_to_cooked_mesh_with_mode(
    baked: &BakedLineMesh,
    alpha_mode: CookedAlphaMode,
    alpha_cutoff: f32,
) -> Option<CookedMesh> {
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
        alpha_mode,
        alpha_cutoff: if alpha_cutoff.is_finite() {
            alpha_cutoff.clamp(0.01, 0.99)
        } else {
            0.5
        },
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

/// Converts a [`BakedLineMesh`] into an opaque [`CookedMesh`] (`AECKM001`) payload.
#[must_use]
pub fn baked_line_to_cooked_mesh(baked: &BakedLineMesh) -> Option<CookedMesh> {
    baked_line_to_cooked_mesh_with_mode(baked, CookedAlphaMode::Opaque, 0.5)
}

/// Resolves the [`CookedAlphaMode`] and cutoff matching a [`LineRenderer`]'s render mode.
#[must_use]
pub fn line_cooked_alpha_mode(line: &LineRenderer) -> (CookedAlphaMode, f32) {
    match line.render_mode {
        ae_plugin_api::LineRenderMode::Opaque => (CookedAlphaMode::Opaque, 0.5),
        ae_plugin_api::LineRenderMode::Cutout { alpha_cutoff } => {
            (CookedAlphaMode::Mask, alpha_cutoff)
        }
        ae_plugin_api::LineRenderMode::Alpha
        | ae_plugin_api::LineRenderMode::Premultiplied
        | ae_plugin_api::LineRenderMode::Additive => (CookedAlphaMode::Blend, 0.5),
    }
}

/// Writes a pre-encoded [`CookedMesh`] to `Assets/BakedLines/<guid>.aemesh` under `project_root`.
///
/// # Errors
/// Returns an error if encoding or disk I/O fails.
pub fn write_cooked_line_to_disk(
    project_root: &Path,
    guid: EntityGuid,
    cooked: &CookedMesh,
) -> Result<(String, PathBuf), String> {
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
    write_cooked_line_to_disk(project_root, guid, &cooked)
}

/// Descriptor grouping inputs for [`bake_line_to_model_persistent`].
pub struct BakeLineModelRequest<'a> {
    /// Project root directory containing `Assets/BakedLines/`.
    pub project_root: &'a Path,
    /// Source ribbon component to tessellate.
    pub source_line: &'a LineRenderer,
    /// Source entity world transform matrix.
    pub source_world_matrix: Mat4,
    /// Target entity world transform matrix (vertices are baked in target-local space to avoid
    /// double-transformation when `ModelId` renders with the target's `GlobalTransform`).
    pub target_world_matrix: Mat4,
    /// Active camera view parameters for `LineAlignment::View` ribbons.
    pub view: &'a LineViewParams,
    /// Target entity receiving the uploaded `ModelId` and updated `BoundingRadius`.
    pub target: Entity,
    /// Persistent GUID naming `Assets/BakedLines/<guid>.aemesh`.
    pub target_guid: EntityGuid,
}

/// Replaces `target`'s `ModelId` using proper refcount tracking so shared GPU buffers used by
/// other entities are never evicted prematurely.
pub fn replace_entity_model_refcounted(
    world: &mut World,
    asset_manager: &mut AssetManager,
    target: Entity,
    new_handle: AssetHandle,
    bounds: ([f32; 3], [f32; 3]),
) {
    let old_handle = world.get_copied::<ModelId>(target).ok().map(|m| m.0);
    asset_manager.retain_model(new_handle);
    let _ = world.insert_one(target, ModelId(new_handle));
    let radius = ae_mesh::compute_aabb_bounding_radius(bounds.0, bounds.1);
    let _ = world.insert_one(target, BoundingRadius(radius));
    if let Some(old) = old_handle
        && old != new_handle
    {
        asset_manager.release_model(old);
    }
}

/// Bakes a [`LineRenderer`] into `target`-local space, writes `Assets/BakedLines/<guid>.aemesh`,
/// registers it under its relative virtual path in `model_path_map`, updates refcounts safely,
/// and assigns [`ModelId`] + [`BoundingRadius`] onto `target`.
///
/// # Errors
/// Returns an error if baking, encoding, disk I/O, or GPU upload fails.
pub fn bake_line_to_model_persistent(
    world: &mut World,
    render_state: &RenderState,
    asset_manager: &mut AssetManager,
    req: BakeLineModelRequest<'_>,
) -> Result<(AssetHandle, String), String> {
    let baked = bake_to_model_data_in_space(
        req.source_line,
        req.source_world_matrix,
        req.target_world_matrix,
        req.view,
    );
    let (alpha_mode, cutoff) = line_cooked_alpha_mode(req.source_line);
    let cooked = baked_line_to_cooked_mesh_with_mode(&baked, alpha_mode, cutoff)
        .ok_or_else(|| "baked line mesh is empty".to_owned())?;
    let (rel_path, _full_path) =
        write_cooked_line_to_disk(req.project_root, req.target_guid, &cooked)?;
    let map_key = PathBuf::from(&rel_path);
    // Drop the stale path-map pointer so the newly baked mesh uploads cleanly without destroying
    // any GPU buffer still retained by another entity.
    asset_manager.model_path_map.remove(&map_key);
    let (handle, min, max) =
        render_state.upload_cooked_mesh(asset_manager, map_key, &rel_path, &cooked)?;
    replace_entity_model_refcounted(world, asset_manager, req.target, handle, (min, max));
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
#[path = "baked_line_tests.rs"]
mod tests;
