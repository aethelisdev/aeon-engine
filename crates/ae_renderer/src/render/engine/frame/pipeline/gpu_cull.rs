// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-driven compute frustum and previous-frame `MAX` Hi-Z occlusion culling integration for [`RenderState`].

use crate::asset::AssetManager;
use crate::render::engine::Render3DState;
use crate::render::engine::frame::forward::{PreparedModelBatch, TransparentSubmeshDraw};
use crate::render::engine::frame::forward_types::{
    ForwardShadingMode, is_item_indirect_eligible, primitive_instance_material_index_mapped,
    resolve_forward_shading_mode,
};
use crate::render::gpu_scene::{GpuCullingInputs, MAX_CULL_SHADOW_CASCADES};
use crate::render::types::RenderScene;
use ae_camera::{Camera, Frustum};

/// Per-frame staging offsets produced by [`Render3DState::stage_frame_geometry`].
pub(super) struct StagedGeometryOffsets {
    pub use_gpu_indirect: bool,
    pub tri_start: usize,
    pub cube_start: usize,
    pub sphere_start: usize,
    pub cylinder_start: usize,
    pub capsule_start: usize,
    pub torus_start: usize,
    pub sprite_start: usize,
}

/// Grouped arguments passed into [`Render3DState::stage_frame_geometry`].
pub(super) struct StageGeometryParams<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub shadow_res: u32,
    pub scene: &'a RenderScene,
    pub camera: &'a Camera,
    pub asset_manager: &'a AssetManager,
    pub shading_mode: ForwardShadingMode,
}

impl Render3DState {
    /// Returns `true` when GPU-driven compute culling and indirect draw paths will execute on the
    /// upcoming frame for `wireframe_enabled`, without requiring prior full CPU scene extraction.
    ///
    /// Evaluates the exact same hardware feature, indirect-count, shading mode, and clean-probe
    /// conditions checked by [`Self::stage_frame_geometry`].
    #[must_use]
    pub fn can_use_gpu_indirect(
        &self,
        device: &wgpu::Device,
        shadow_res: u32,
        wireframe_enabled: bool,
    ) -> bool {
        let shading_mode = resolve_forward_shading_mode(
            wireframe_enabled,
            self.pipelines.wireframe_pipeline.is_some(),
        );
        self.can_use_gpu_indirect_with_probes(
            device,
            shading_mode,
            self.gpu_scene.tracker.reflection_probes(),
            shadow_res,
        )
    }

    #[inline]
    pub(super) fn can_use_gpu_indirect_with_probes(
        &self,
        device: &wgpu::Device,
        shading_mode: ForwardShadingMode,
        probes: &[crate::render::types::ExtractedReflectionProbe],
        shadow_res: u32,
    ) -> bool {
        shading_mode == ForwardShadingMode::Lit
            && device
                .features()
                .contains(wgpu::Features::INDIRECT_FIRST_INSTANCE)
            && self.gpu_scene.tracker.indirect_eligible_total() > 0
            && !self.has_dirty_probes(probes, shadow_res)
    }

    /// Flattens either full direct geometry or strictly non-indirect fallback geometry into
    /// `self.frame_scratch`, uploads dirty dynamic instance/palette buffers, and returns staging offsets.
    ///
    /// On Lit frames with indirect-eligible meshes and clean reflection probes, buckets whose
    /// indirect count equals their total slot count skip CPU iteration and GPU upload completely.
    pub(super) fn stage_frame_geometry(
        &mut self,
        params: StageGeometryParams<'_>,
    ) -> StagedGeometryOffsets {
        let StageGeometryParams {
            device,
            queue,
            shadow_res,
            scene,
            camera,
            asset_manager,
            shading_mode,
        } = params;
        let use_gpu_indirect = self.can_use_gpu_indirect_with_probes(
            device,
            shading_mode,
            &scene.reflection_probes,
            shadow_res,
        );
        let tracker = &self.gpu_scene.tracker;

        let scratch = &mut self.frame_scratch;
        scratch.clear();

        let scene_prims: [&[ae_pbr::RenderInstanceItem]; 6] = [
            &scene.triangle_instances,
            &scene.cube_instances,
            &scene.sphere_instances,
            &scene.cylinder_instances,
            &scene.capsule_instances,
            &scene.torus_instances,
        ];

        let mut prim_starts = [0_usize; 6];
        if use_gpu_indirect {
            scratch.populate_material_palette(tracker.materials());
            let ind_prim = *tracker.indirect_primitive_counts();
            let tot_prim = *tracker.primitive_mesh_counts();
            for (shape_idx, items) in scene_prims.iter().enumerate() {
                if ind_prim[shape_idx] == tot_prim[shape_idx] {
                    continue;
                }
                for item in *items {
                    if !is_item_indirect_eligible(item, &scene.material_overrides) {
                        scratch.fallback_primitives[shape_idx].push(*item);
                    }
                }
                if !scratch.fallback_primitives[shape_idx].is_empty() {
                    prim_starts[shape_idx] = scratch.all_instances.len();
                    for item in &scratch.fallback_primitives[shape_idx] {
                        scratch.all_instances.push(item.instance);
                        scratch.all_instance_materials.push(
                            primitive_instance_material_index_mapped(
                                &scene.material_overrides,
                                item.material_id,
                                item.texture,
                                |_, mat| tracker.lookup_material_id(mat),
                            ),
                        );
                    }
                }
            }
        } else {
            let total_primitive_instances: usize =
                scene_prims.iter().map(|s| s.len()).sum::<usize>() + scene.transparent_objs.len();
            let total_model_instances: usize =
                scene.model_instance_data.values().map(Vec::len).sum();
            scratch
                .all_instances
                .reserve(total_primitive_instances + total_model_instances);
            scratch
                .all_instance_materials
                .reserve(total_primitive_instances + total_model_instances);
            scratch.populate_material_palette(&scene.material_overrides);
            for (shape_idx, items) in scene_prims.iter().enumerate() {
                prim_starts[shape_idx] = scratch.push_primitives(items, &scene.material_overrides);
            }
        }

        let sprite_start = scratch.all_instances.len();
        scratch
            .all_instances
            .extend(scene.transparent_objs.iter().map(|(_, _, i)| *i));
        scratch.all_instance_materials.extend(std::iter::repeat_n(
            ae_pbr::InstanceMaterialIndex::FALLBACK,
            scene.transparent_objs.len(),
        ));

        let cam_pos = camera.position_vec3();
        for (handle, insts) in &scene.model_instance_data {
            if insts.is_empty() {
                continue;
            }
            let Some(model) = asset_manager.models.get(*handle) else {
                continue;
            };
            let indirect_model_capable = model.num_indices > 0
                && model.submeshes.is_empty()
                && model.default_texture.is_none();
            let model_slot_idx = if use_gpu_indirect && indirect_model_capable {
                tracker.model_index(*handle)
            } else {
                None
            };
            let ind_count = model_slot_idx
                .and_then(|i| tracker.indirect_model_counts().get(i).copied())
                .unwrap_or(0);
            let tot_count = model_slot_idx
                .and_then(|i| tracker.model_mesh_counts().get(i).copied())
                .unwrap_or(0);

            if use_gpu_indirect && indirect_model_capable && ind_count == tot_count {
                continue;
            }

            let filter_indirect = use_gpu_indirect && indirect_model_capable && ind_count > 0;
            let buffer_offset = scratch.all_instances.len();
            let instance_start = scratch.model_instances.len();
            if filter_indirect {
                for item in insts {
                    if !is_item_indirect_eligible(item, &scene.material_overrides) {
                        scratch.all_instances.push(item.instance);
                        scratch
                            .all_instance_materials
                            .push(ae_pbr::InstanceMaterialIndex::FALLBACK);
                        scratch.model_instances.push(*item);
                    }
                }
            } else {
                scratch.model_starts.insert(*handle, buffer_offset);
                scratch
                    .all_instances
                    .extend(insts.iter().map(|item| item.instance));
                scratch.all_instance_materials.extend(std::iter::repeat_n(
                    ae_pbr::InstanceMaterialIndex::FALLBACK,
                    insts.len(),
                ));
                scratch.model_instances.extend_from_slice(insts);
            }

            let instance_count = scratch.model_instances.len() - instance_start;
            if instance_count == 0 {
                continue;
            }
            if filter_indirect {
                scratch.model_starts.insert(*handle, buffer_offset);
            }
            scratch.model_batches.push(PreparedModelBatch {
                handle: *handle,
                instance_start,
                instance_count,
                buffer_offset,
            });

            if model
                .submeshes
                .iter()
                .any(|s| s.alpha_mode == ae_mesh::SubmeshAlphaMode::Blend)
            {
                for (inst_idx, item) in insts.iter().enumerate() {
                    let dx = item.world_position[0] - cam_pos.x;
                    let dy = item.world_position[1] - cam_pos.y;
                    let dz = item.world_position[2] - cam_pos.z;
                    let dist_sq = dx * dx + dy * dy + dz * dz;
                    let linear_dist = dist_sq.sqrt();

                    for (submesh_index, submesh) in model.submeshes.iter().enumerate() {
                        if submesh.alpha_mode == ae_mesh::SubmeshAlphaMode::Blend {
                            scratch
                                .transparent_model_draws
                                .push(TransparentSubmeshDraw {
                                    sort_key: linear_dist,
                                    handle: *handle,
                                    submesh_index,
                                    buffer_offset,
                                    instance_index: inst_idx,
                                    override_tex: item.texture,
                                    material_id: item.material_id,
                                    probe_id: item.probe_id,
                                });
                        }
                    }
                }
            }
        }

        scratch.sort_transparent_model_draws();
        self.geometry.update_instances_with_materials(
            device,
            queue,
            &self.frame_scratch.all_instances,
            &self.frame_scratch.all_instance_materials,
        );
        self.uniforms
            .update_material_palette(device, queue, &self.frame_scratch.material_palette);

        StagedGeometryOffsets {
            use_gpu_indirect,
            tri_start: prim_starts[0],
            cube_start: prim_starts[1],
            sphere_start: prim_starts[2],
            cylinder_start: prim_starts[3],
            capsule_start: prim_starts[4],
            torus_start: prim_starts[5],
            sprite_start,
        }
    }

    /// Updates GPU compute culling uniforms, mesh routing tables, indirect capacities, and binds
    /// the resulting storage buffers to PBR `@group(0)` and Shadow `@group(1)` indirect passes.
    pub(super) fn prepare_gpu_culling(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &Camera,
        asset_manager: &AssetManager,
        shadows_enabled: bool,
    ) {
        self.frame_scratch.model_index_counts.clear();
        self.frame_scratch.model_index_counts.extend(
            self.gpu_scene.tracker.model_handles().iter().map(|handle| {
                asset_manager
                    .models
                    .get(*handle)
                    .map_or(0, |m| m.num_indices)
            }),
        );

        let cam_frustum = Frustum::from_matrix(camera.build_view_projection_matrix()).to_array();
        let active_cascades = if shadows_enabled {
            self.shadow
                .light_space_uniform
                .cascade_count
                .min(MAX_CULL_SHADOW_CASCADES) as usize
        } else {
            0
        };

        let mut shadow_frustums = [[[0.0_f32; 4]; 6]; MAX_CULL_SHADOW_CASCADES as usize];
        for (dst, &mat) in shadow_frustums
            .iter_mut()
            .zip(self.shadow.light_space_uniform.matrices.iter())
            .take(active_cascades)
        {
            let m = cgmath::Matrix4::from(mat);
            *dst = Frustum::from_matrix(m).to_array();
        }

        let primitive_vertex_counts = [
            self.geometry.triangle_num_vertices,
            36,
            self.geometry.sphere_num_vertices,
            self.geometry.cylinder_num_vertices,
            self.geometry.capsule_num_vertices,
            self.geometry.torus_num_vertices,
        ];

        self.gpu_culling.prepare_frame(
            device,
            queue,
            &GpuCullingInputs {
                gpu_scene: &self.gpu_scene,
                camera_frustum: cam_frustum,
                shadow_frustums: &shadow_frustums[..active_cascades],
                primitive_vertex_counts,
                model_index_counts: &self.frame_scratch.model_index_counts,
            },
        );

        let indirect_gen_key = (
            self.gpu_scene.buffer_generation(),
            self.gpu_culling.visible_ids_generation(),
        );
        self.uniforms.bind_indirect_scene(
            device,
            &self.gpu_scene.instance_buffer,
            &self.gpu_scene.meta_buffer,
            self.gpu_culling.visible_ids_buffer(),
            indirect_gen_key,
        );
        self.shadow.update_indirect_sources(
            device,
            &self.gpu_scene.instance_buffer,
            self.gpu_culling.visible_ids_buffer(),
            indirect_gen_key,
        );
    }
}

/// Rebuilds the conservative `MAX` occlusion Hi-Z pyramid from disjoint `RenderState` fields so
/// `ForwardPassContext` borrows across other subsystems remain conflict-free.
pub(super) fn record_occlusion_hiz_build(
    device: &wgpu::Device,
    hiz: &mut crate::render::gpu_scene::GpuOcclusionHiz,
    prepass_target: Option<(&wgpu::TextureView, u32, u32, u64)>,
    completed_view_proj: [[f32; 4]; 4],
    encoder: &mut wgpu::CommandEncoder,
) -> u32 {
    hiz.record_build(device, encoder, prepass_target, completed_view_proj)
}
