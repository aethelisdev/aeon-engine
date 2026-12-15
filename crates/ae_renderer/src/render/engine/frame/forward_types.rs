// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data structures, state tracking, and shading resolution helpers for [`super::forward`].

use crate::render::engine::state::RenderOptions;
use crate::render::types::{FrameRenderStats, ModelAsset};
use ae_mesh::ModelSubmesh;
use ae_pbr::{Instance, RenderInstanceItem};

/// Lookup descriptor for resolving a draw batch's GPU `@group(3)` / prepass material bind group.
pub(crate) struct SurfaceMaterialQuery<'a> {
    pub model: Option<&'a ModelAsset>,
    pub submesh: Option<&'a ModelSubmesh>,
    pub override_tex: Option<crate::asset::AssetHandle>,
    pub material_id: u32,
}

/// Prepared batch of model instances referencing cached GPU buffers and precomputed offsets.
#[derive(Copy, Clone, Debug, Default)]
pub struct PreparedModelBatch {
    /// Unique identifier of the underlying 3D model asset.
    pub handle: crate::asset::AssetHandle,
    /// Starting index within the contiguous flattened model instance scratch slice.
    pub instance_start: usize,
    /// Total number of contiguous model instances belonging to this model batch.
    pub instance_count: usize,
    /// Global instance offset within the GPU dynamic instance buffer.
    pub buffer_offset: usize,
}

/// Pre-sorted transparent submesh draw call element for back-to-front depth ordering.
#[derive(Copy, Clone, Debug, Default)]
pub struct TransparentSubmeshDraw {
    /// Squared Euclidean distance from camera eye to instance world translation.
    pub distance_sq: f32,
    /// Handle of the resident 3D model asset.
    pub handle: crate::asset::AssetHandle,
    /// Index of the blended submesh within `model.submeshes`.
    pub submesh_index: usize,
    /// Base instance offset of the parent batch inside the GPU instance buffer.
    pub buffer_offset: usize,
    /// Local index of the instance item within the parent batch.
    pub instance_index: usize,
    /// Optional texture override specified on the entity instance.
    pub override_tex: Option<crate::asset::AssetHandle>,
    /// One-based index into `RenderScene::material_overrides` (`0` means no override).
    pub material_id: u32,
    /// One-based index into `RenderScene::reflection_probes` (`0` means global sky IBL).
    pub probe_id: u32,
}

/// GPU-driven indirect draw buffers and eligible instance counts shared across Shadow, Prepass, and Forward passes.
#[derive(Copy, Clone, Debug)]
pub struct IndirectDrawSources<'a> {
    /// Indirect-eligible instance counts per built-in primitive `[Triangle, Cube, Sphere, Cylinder, Capsule, Torus]`.
    pub prim_counts: [u32; 6],
    /// Registered model handles ordered identically to GPU culling's `model_indirect_buffer` routes.
    pub model_handles: &'a [crate::asset::AssetHandle],
    /// Indirect-eligible instance counts aligned 1:1 with `model_handles`.
    pub model_counts: &'a [u32],
    /// GPU buffer storing 16-byte `DrawIndirectArgs` per pass and primitive route.
    pub prim_indirect_buffer: &'a wgpu::Buffer,
    /// GPU buffer storing 20-byte `DrawIndexedIndirectArgs` per pass and model route.
    pub model_indirect_buffer: &'a wgpu::Buffer,
    /// Optional latest decoded GPU culling readback providing surviving pass-0 instance counts.
    pub readback: Option<&'a crate::render::gpu_scene::GpuCullReadbackStats>,
}

impl IndirectDrawSources<'_> {
    /// Returns `true` when at least one indirect-eligible primitive or model route exists.
    #[inline]
    #[must_use]
    pub fn has_any(&self) -> bool {
        self.prim_counts.iter().any(|&c| c > 0) || self.model_counts.iter().any(|&c| c > 0)
    }
}

/// Computes the byte offset into an indirect command buffer for `pass_id` (`0` = main, `1..=4` = cascade `0..=3`).
#[inline]
#[must_use]
pub(crate) const fn indirect_cmd_byte_offset(
    pass_id: u32,
    route_count: u32,
    route_idx: u32,
    stride_bytes: u64,
) -> u64 {
    ((pass_id as u64) * (route_count as u64) + (route_idx as u64)) * stride_bytes
}

/// Returns `true` when an opaque primitive or single-mesh model instance qualifies for GPU indirect rendering.
#[inline]
#[must_use]
pub(crate) fn is_item_indirect_eligible(
    item: &RenderInstanceItem,
    overrides: &[ae_plugin_api::PbrMaterial],
) -> bool {
    !item.is_mirrored
        && item.probe_id == 0
        && item.texture.is_none()
        && resolve_material_override(overrides, item.material_id)
            .is_none_or(|mat| !mat.double_sided && !ae_pbr::material_has_any_texture(mat))
}

/// Context parameters required for executing the forward geometry and lighting pass.
pub struct ForwardPassContext<'a> {
    /// Viewport visual options (grid, wireframe, scale factor).
    pub options: &'a RenderOptions,
    /// GPU-driven indirect draw sources (`Some` on Lit frames when indirect-eligible meshes exist).
    pub indirect: Option<IndirectDrawSources<'a>>,
    /// Total number of valid instances staged in the global GPU instance buffer.
    pub all_instances_len: usize,
    /// Contiguous primitive triangle instances.
    pub triangle_instances: &'a [RenderInstanceItem],
    /// Global instance buffer start offset for triangle primitives.
    pub tri_start: usize,
    /// Contiguous primitive cube instances.
    pub cube_instances: &'a [RenderInstanceItem],
    /// Global instance buffer start offset for cube primitives.
    pub cube_start: usize,
    /// Contiguous primitive sphere instances.
    pub sphere_instances: &'a [RenderInstanceItem],
    /// Global instance buffer start offset for sphere primitives.
    pub sphere_start: usize,
    /// Contiguous primitive cylinder instances.
    pub cylinder_instances: &'a [RenderInstanceItem],
    /// Global instance buffer start offset for cylinder primitives.
    pub cylinder_start: usize,
    /// Contiguous primitive capsule instances.
    pub capsule_instances: &'a [RenderInstanceItem],
    /// Global instance buffer start offset for capsule primitives.
    pub capsule_start: usize,
    /// Contiguous primitive torus instances.
    pub torus_instances: &'a [RenderInstanceItem],
    /// Global instance buffer start offset for torus primitives.
    pub torus_start: usize,
    /// Back-to-front sorted billboard sprite instances.
    pub transparent_objs: &'a [(f32, crate::asset::AssetHandle, Instance)],
    /// Global instance buffer start offset for billboard sprites.
    pub sprite_start: usize,
    /// Contiguous slice of visible model batches active in the current frame.
    pub model_batches: &'a [PreparedModelBatch],
    /// Flattened slice of model instance items for texture and reflection indexing.
    pub model_instances: &'a [RenderInstanceItem],
    /// Pre-sorted transparent model submesh draws ordered back-to-front by camera distance.
    pub transparent_model_draws: &'a [TransparentSubmeshDraw],
    /// Per-entity ECS [`ae_plugin_api::PbrMaterial`] overrides indexed by `material_id - 1`.
    pub material_overrides: &'a [ae_plugin_api::PbrMaterial],
    /// Baked local reflection probes ordered by priority (`probe_id = 0` uses global sky IBL).
    pub reflection_probes: &'a [crate::render::types::ExtractedReflectionProbe],
    /// Active viewport overlays (gizmos, bounds, debug visuals).
    pub overlays: &'a [&'a dyn crate::render::types::OverlayRenderer],
    /// Reference to the central asset manager for texture and mesh resolution.
    pub asset_manager: &'a crate::asset::AssetManager,
}

/// Active pipeline state discriminator for preventing redundant pipeline bindings.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum ActivePipeline {
    Sky,
    Grid,
    RenderCcw,
    RenderIndirect,
    RenderCw,
    RenderDoubleSided,
    CutoutCcw,
    CutoutCw,
    CutoutDoubleSided,
    Wireframe,
    Transparent,
    Sprite,
    PrepassOpaqueCcw,
    PrepassOpaqueCcwIndirect,
    PrepassOpaqueCw,
    PrepassOpaqueDoubleSided,
    PrepassCutoutCcw,
    PrepassCutoutCw,
    PrepassCutoutDoubleSided,
}

/// Tracks currently bound GPU render pass state to eliminate redundant driver commands.
#[derive(Default)]
pub(crate) struct RenderPassTracker {
    pipeline: Option<ActivePipeline>,
    bound_light_probe: Option<u32>,
    bound_material_id: Option<u64>,
    bound_model: Option<crate::asset::AssetHandle>,
}

impl RenderPassTracker {
    #[inline]
    pub(crate) fn set_pipeline<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        pipeline_kind: ActivePipeline,
        pipeline: &'a wgpu::RenderPipeline,
    ) {
        if self.pipeline != Some(pipeline_kind) {
            pass.set_pipeline(pipeline);
            self.pipeline = Some(pipeline_kind);
        }
    }

    #[inline]
    pub(crate) fn bind_light_probe<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        probe_id: u32,
        bind_group: &'a wgpu::BindGroup,
    ) {
        if self.bound_light_probe != Some(probe_id) {
            pass.set_bind_group(1, bind_group, &[]);
            self.bound_light_probe = Some(probe_id);
        }
    }

    #[inline]
    pub(crate) fn reset_light_probe(&mut self) {
        self.bound_light_probe = None;
    }

    #[inline]
    pub(crate) fn bind_material<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        material_cache_id: u64,
        bind_group: &'a wgpu::BindGroup,
    ) {
        self.bind_material_at(pass, 3, material_cache_id, bind_group);
    }

    #[inline]
    pub(crate) fn bind_material_at<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        group_index: u32,
        material_cache_id: u64,
        bind_group: &'a wgpu::BindGroup,
    ) {
        if self.bound_material_id != Some(material_cache_id) {
            pass.set_bind_group(group_index, bind_group, &[]);
            self.bound_material_id = Some(material_cache_id);
        }
    }

    #[inline]
    pub(crate) fn bind_model_buffers<'a>(
        &mut self,
        pass: &mut wgpu::RenderPass<'a>,
        handle: crate::asset::AssetHandle,
        model: &'a ModelAsset,
    ) {
        if self.bound_model != Some(handle) {
            pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
            pass.set_index_buffer(model.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            self.bound_model = Some(handle);
        }
    }

    #[inline]
    pub(crate) fn reset_model_buffers(&mut self) {
        self.bound_model = None;
    }
}

/// Safely resolves a 1-based `material_id` against `overrides` (`0` returns `None`).
#[inline]
pub(crate) fn resolve_material_override(
    overrides: &[ae_plugin_api::PbrMaterial],
    material_id: u32,
) -> Option<&ae_plugin_api::PbrMaterial> {
    material_id
        .checked_sub(1)
        .and_then(|idx| overrides.get(idx as usize))
}

/// Returns `true` when the optional ECS `PbrMaterial` override forces `double_sided` rendering.
#[inline]
pub(crate) fn is_override_double_sided(
    overrides: &[ae_plugin_api::PbrMaterial],
    material_id: u32,
) -> bool {
    resolve_material_override(overrides, material_id).is_some_and(|m| m.double_sided)
}

/// Returns `true` when a primitive instance can read its scalar PBR parameters directly from
/// `@group(0) @binding(2) material_palette` without requiring a custom `@group(3)` texture bind group.
#[inline]
#[must_use]
pub(crate) fn is_primitive_palette_eligible(
    overrides: &[ae_plugin_api::PbrMaterial],
    material_id: u32,
    override_tex: Option<crate::asset::AssetHandle>,
) -> bool {
    if override_tex.is_some() {
        return false;
    }
    resolve_material_override(overrides, material_id)
        .is_none_or(|mat| !ae_pbr::material_has_any_texture(mat))
}

/// Resolves the GPU `@location(12)` material palette index for a primitive instance and remaps
/// untextured override IDs through `remap_id` for canonical palette tables.
#[inline]
#[must_use]
pub(crate) fn primitive_instance_material_index_mapped<F>(
    overrides: &[ae_plugin_api::PbrMaterial],
    material_id: u32,
    override_tex: Option<crate::asset::AssetHandle>,
    remap_id: F,
) -> ae_pbr::InstanceMaterialIndex
where
    F: FnOnce(u32, &ae_plugin_api::PbrMaterial) -> u32,
{
    if override_tex.is_some() {
        return ae_pbr::InstanceMaterialIndex::FALLBACK;
    }
    let Some(mat) = resolve_material_override(overrides, material_id) else {
        return ae_pbr::InstanceMaterialIndex::FALLBACK;
    };
    if ae_pbr::material_has_any_texture(mat) {
        ae_pbr::InstanceMaterialIndex::FALLBACK
    } else {
        ae_pbr::InstanceMaterialIndex {
            material_idx: remap_id(material_id, mat),
        }
    }
}

/// Computes the GPU `@location(12)` material palette index for a flattened primitive instance.
///
/// Eligible untextured overrides resolve directly to `material_id` (`0` = default material);
/// textured overrides fall back to `0` so fragment shaders sample `@group(3)`.
#[inline]
#[must_use]
pub(crate) fn primitive_instance_material_index(
    overrides: &[ae_plugin_api::PbrMaterial],
    material_id: u32,
    override_tex: Option<crate::asset::AssetHandle>,
) -> ae_pbr::InstanceMaterialIndex {
    primitive_instance_material_index_mapped(overrides, material_id, override_tex, |mat_id, _| {
        mat_id
    })
}

/// Resolved pipeline and `@group(3)` binding state shared across a coalesced primitive draw run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PrimitiveBatchSpec {
    /// Local reflection probe index (`0` = global sky IBL).
    pub probe_id: u32,
    /// Negative-determinant winding indicator (`FrontFace::Cw` when `true`).
    pub is_mirrored: bool,
    /// Disables backface culling when `true`.
    pub double_sided: bool,
    /// `true` when per-instance scalars resolve via `material_palette[material_idx]`.
    pub palette_eligible: bool,
    /// `@group(3)` material override ID (`0` when coalesced into palette).
    pub material_id: u32,
    /// `@group(3)` texture override handle (`None` when coalesced into palette).
    pub override_tex: Option<crate::asset::AssetHandle>,
}

impl PrimitiveBatchSpec {
    /// Extracts the canonical draw state for a primitive instance.
    #[inline]
    #[must_use]
    pub(crate) fn from_item(
        item: &RenderInstanceItem,
        overrides: &[ae_plugin_api::PbrMaterial],
    ) -> Self {
        let palette_eligible =
            is_primitive_palette_eligible(overrides, item.material_id, item.texture);
        let double_sided = is_override_double_sided(overrides, item.material_id);
        Self {
            probe_id: item.probe_id,
            is_mirrored: item.is_mirrored,
            double_sided,
            palette_eligible,
            material_id: if palette_eligible {
                0
            } else {
                item.material_id
            },
            override_tex: if palette_eligible { None } else { item.texture },
        }
    }

    /// Returns `true` when `item` can merge into the same GPU `draw` call without changing
    /// pipeline, `@group(3)` material bind group, or (when `compare_probe` is `true`) `@group(1)` probe.
    #[inline]
    #[must_use]
    pub(crate) fn same_draw_batch(
        self,
        item: &RenderInstanceItem,
        overrides: &[ae_plugin_api::PbrMaterial],
        compare_probe: bool,
    ) -> bool {
        let other = Self::from_item(item, overrides);
        let probe_ok = !compare_probe || self.probe_id == other.probe_id;
        probe_ok
            && self.is_mirrored == other.is_mirrored
            && self.double_sided == other.double_sided
            && self.palette_eligible == other.palette_eligible
            && self.material_id == other.material_id
            && self.override_tex == other.override_tex
    }
}

/// Selected shading strategy for forward geometry within a single frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum ForwardShadingMode {
    /// Normal PBR Lit + Cutout + Transparent solid passes.
    Lit,
    /// Unshaded triangle wireframe pass replacing solid PBR fill passes.
    Wireframe,
}

/// Resolves whether solid Lit passes should be replaced by unshaded Wireframe rendering.
///
/// Falls back to [`ForwardShadingMode::Lit`] when the active GPU device lacks
/// `POLYGON_MODE_LINE` support so geometry never disappears silently.
#[inline]
pub(crate) const fn resolve_forward_shading_mode(
    wireframe_enabled: bool,
    has_wireframe_pipeline: bool,
) -> ForwardShadingMode {
    if wireframe_enabled && has_wireframe_pipeline {
        ForwardShadingMode::Wireframe
    } else {
        ForwardShadingMode::Lit
    }
}

/// Records batched/instanced draw statistics for a single GPU draw call.
#[inline]
pub(crate) fn record_draw_stats(
    stats: &mut FrameRenderStats,
    instance_count: u32,
    triangles_per_instance: u64,
    vertices_per_instance: u64,
) {
    if instance_count == 0 {
        return;
    }
    stats.draw_calls += 1;
    if instance_count > 1 {
        stats.instanced_draw_calls += 1;
    } else {
        stats.batched_draw_calls += 1;
    }
    stats.triangles += triangles_per_instance * instance_count as u64;
    stats.vertices += vertices_per_instance * instance_count as u64;
    stats.entities_rendered += instance_count;
}
