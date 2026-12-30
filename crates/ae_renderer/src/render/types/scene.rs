// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # ECS Render Scene Extraction & Culling
//!
//! Extracts visible entities from the ECS World into GPU-ready instances, applying spatial-partitioned frustum culling.

use ae_light::{LightUniform, MAX_POINT_LIGHTS, PointLightUniform};
use ae_pbr::{Instance, RenderInstanceItem};
use rayon::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PbrMaterialKey {
    shading_model: u8,
    base_color: [u32; 4],
    scalars: [u32; 8],
    emissive_color: [u32; 3],
    uv_tiling: [u32; 2],
    uv_offset: [u32; 2],
    clear_coat_and_detail: [u32; 5],
    flags: [bool; 2],
    textures: [Option<ae_plugin_api::AssetHandle>; 7],
}

impl PbrMaterialKey {
    pub(crate) fn from_component(m: &ae_plugin_api::PbrMaterial) -> Self {
        Self {
            shading_model: m.shading_model as u8,
            base_color: m.base_color.map(f32::to_bits),
            scalars: [
                m.metallic.to_bits(),
                m.roughness.to_bits(),
                m.reflectance.to_bits(),
                m.ao_strength.to_bits(),
                m.normal_scale.to_bits(),
                m.emissive_intensity.to_bits(),
                m.alpha_cutoff.to_bits(),
                0,
            ],
            emissive_color: m.emissive_color.map(f32::to_bits),
            uv_tiling: m.uv_tiling.map(f32::to_bits),
            uv_offset: m.uv_offset.map(f32::to_bits),
            clear_coat_and_detail: [
                m.clear_coat.to_bits(),
                m.clear_coat_roughness.to_bits(),
                m.anisotropy.to_bits(),
                m.detail_uv_scale.to_bits(),
                m.detail_normal_strength.to_bits(),
            ],
            flags: [m.double_sided, m.override_submesh_pbr],
            textures: [
                m.albedo_texture,
                m.normal_texture,
                m.metallic_roughness_texture,
                m.ao_texture,
                m.emissive_texture,
                m.detail_albedo_texture,
                m.detail_normal_texture,
            ],
        }
    }
}

/// Reusable scratch buffers avoiding per-frame heap allocations during [`RenderScene`] extraction.
#[derive(Default)]
pub struct RenderSceneScratch {
    visible_set: super::entity_stamp_set::EntityStampSet,
    entity_id_map: std::collections::HashMap<ae_ecs::Entity, f32>,
    material_dedup: std::collections::HashMap<PbrMaterialKey, u32>,
    model_vec_pool: Vec<Vec<RenderInstanceItem>>,
    worker_buckets: Vec<super::scene_extract::WorkerExtractBucket>,
    model_trackers:
        std::collections::HashMap<crate::asset::AssetHandle, super::scene_sort::BucketRunTracker>,
    mat_remap: Vec<u32>,
    point_light_scratch: Vec<(f32, PointLightUniform)>,
    last_sorted_buckets_count: u32,
    last_skipped_sort_buckets_count: u32,
}

impl RenderSceneScratch {
    /// Returns how many non-trivial (`len > 1`) heterogeneous buckets required sorting during the
    /// most recent [`RenderScene::extract_into_with_scratch`] call.
    #[must_use]
    #[inline]
    pub const fn sorted_buckets_count(&self) -> u32 {
        self.last_sorted_buckets_count
    }

    /// Returns how many non-trivial (`len > 1`) buckets skipped sorting in `O(1)` during the most
    /// recent [`RenderScene::extract_into_with_scratch`] call because draw keys were already grouped.
    #[must_use]
    #[inline]
    pub const fn skipped_sort_buckets_count(&self) -> u32 {
        self.last_skipped_sort_buckets_count
    }
}

/// Active world-space reflection probe volume collected during scene extraction.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ExtractedReflectionProbe {
    /// Unique ECS entity identifier bits keying persistent GPU cubemap cache slots.
    pub entity_bits: u64,
    /// World-space capture origin `[x, y, z]`.
    pub center: [f32; 3],
    /// Sanitized local reflection probe parameters.
    pub probe: ae_plugin_api::ReflectionProbe,
}

/// Abstract representation of the scene to decouple RenderState from ECS.
/// Constructed by `extract()` or reused in place via `extract_into_with_scratch()` each frame.
#[derive(Default)]
pub struct RenderScene {
    pub light_uniform: LightUniform,
    pub triangle_instances: Vec<RenderInstanceItem>,
    pub cube_instances: Vec<RenderInstanceItem>,
    pub sphere_instances: Vec<RenderInstanceItem>,
    pub cylinder_instances: Vec<RenderInstanceItem>,
    pub capsule_instances: Vec<RenderInstanceItem>,
    pub torus_instances: Vec<RenderInstanceItem>,
    pub transparent_objs: Vec<(f32, crate::asset::AssetHandle, Instance)>,
    pub model_instance_data:
        std::collections::HashMap<crate::asset::AssetHandle, Vec<RenderInstanceItem>>,
    pub selected_primitive_instances: Vec<(ae_plugin_api::Shape, Instance)>,
    pub selected_model_instances: Vec<(crate::asset::AssetHandle, Instance)>,
    /// Per-entity ECS [`ae_plugin_api::PbrMaterial`] overrides indexed by `RenderInstanceItem::material_id - 1`.
    pub material_overrides: Vec<ae_plugin_api::PbrMaterial>,
    /// Active local [`ae_plugin_api::ReflectionProbe`] volumes indexed by `RenderInstanceItem::probe_id - 1`.
    pub reflection_probes: Vec<ExtractedReflectionProbe>,
    /// Enabled [`ae_plugin_api::LineRenderer`] entities extracted for shadow/forward rendering.
    pub lines: Vec<crate::render::line::ExtractedLineItem>,
    /// Visible entity IDs surviving camera frustum culling during extraction.
    pub visible_entities: Vec<ae_ecs::Entity>,
    /// Total number of world entities culled from the camera frustum during extraction.
    pub culled_entities_count: u32,
}

impl RenderScene {
    /// Clears all extracted instance buffers while preserving allocated heap capacity in `self`
    /// and returning inner model batch vectors to `scratch.model_vec_pool`.
    pub fn clear_for_reuse(&mut self, scratch: &mut RenderSceneScratch) {
        self.light_uniform = LightUniform::default();
        self.triangle_instances.clear();
        self.cube_instances.clear();
        self.sphere_instances.clear();
        self.cylinder_instances.clear();
        self.capsule_instances.clear();
        self.torus_instances.clear();
        self.transparent_objs.clear();
        for (_, mut list) in self.model_instance_data.drain() {
            list.clear();
            scratch.model_vec_pool.push(list);
        }
        self.selected_primitive_instances.clear();
        self.selected_model_instances.clear();
        self.material_overrides.clear();
        self.reflection_probes.clear();
        self.lines.clear();
        self.visible_entities.clear();
        self.culled_entities_count = 0;
    }

    /// Helper method to collect candidate visible entities using SpatialGrid cell-frustum culling,
    /// retained always-visible safeguards, and a hash-free generation-stamped `EntityStampSet`.
    fn collect_visible_entities_into(
        world: &ae_ecs::World,
        camera: &ae_camera::Camera,
        selected_entities: &std::collections::HashSet<ae_ecs::Entity>,
        spatial_grid: &ae_transform::SpatialGrid,
        frustum: &ae_camera::Frustum,
        visible_set: &mut super::entity_stamp_set::EntityStampSet,
        visible_entities: &mut Vec<ae_ecs::Entity>,
    ) {
        visible_entities.clear();
        if spatial_grid.cells.is_empty() && spatial_grid.always_visible_entities().is_empty() {
            return;
        }

        let cam_pos_vec =
            cgmath::Vector3::new(camera.position.x, camera.position.y, camera.position.z);
        let view_distance = 450.0_f32;
        let cell_size = spatial_grid.cell_size;
        visible_set.clear();

        spatial_grid.for_each_cell_near_camera(
            cam_pos_vec,
            view_distance,
            |cx, cy, cz, entities| {
                let cell_min = cgmath::Vector3::new(
                    cx as f32 * cell_size,
                    cy as f32 * cell_size,
                    cz as f32 * cell_size,
                );
                let cell_max = cgmath::Vector3::new(
                    (cx as f32 + 1.0) * cell_size,
                    (cy as f32 + 1.0) * cell_size,
                    (cz as f32 + 1.0) * cell_size,
                );

                if frustum.is_aabb_visible(cell_min, cell_max) {
                    for &e in entities {
                        if visible_set.insert(e) {
                            visible_entities.push(e);
                        }
                    }
                }
            },
        );

        for &always_vis in spatial_grid.always_visible_entities() {
            if visible_set.insert(always_vis) {
                visible_entities.push(always_vis);
            }
        }

        for &selected in selected_entities {
            if !world.has::<ae_plugin_api::Hidden>(selected) && visible_set.insert(selected) {
                visible_entities.push(selected);
            }
        }
    }
}

/// Internal state bundle passed into `RenderScene::finalize_worker_merge_and_lights`.
struct FinalizeMergeParams<'a> {
    world: &'a ae_ecs::World,
    camera: &'a ae_camera::Camera,
    scratch: &'a mut RenderSceneScratch,
    reflection_probes: Vec<ExtractedReflectionProbe>,
    active_workers: usize,
    append_visible_entities: bool,
    cull_source_count: usize,
}

/// Input references passed to [`RenderScene::extract_into_with_scratch`].
pub struct RenderSceneExtractParams<'a> {
    /// Active ECS world containing entities and transform/render components.
    pub world: &'a ae_ecs::World,
    /// Active camera used for frustum culling and sprite distance sorting.
    pub camera: &'a ae_camera::Camera,
    /// Loaded asset storage resolving mesh bounding volumes and material defaults.
    pub asset_manager: &'a crate::asset::AssetManager,
    /// Currently selected entity handles highlighted in editor outlines.
    pub selected_entities: &'a std::collections::HashSet<ae_ecs::Entity>,
    /// Primary active entity highlighted with the active gizmo tint, if any.
    pub active_entity: Option<ae_ecs::Entity>,
    /// Spatial acceleration grid used for cell-level frustum culling.
    pub spatial_grid: &'a ae_transform::SpatialGrid,
}

impl RenderScene {
    /// Extracts visible entities into a newly allocated [`RenderScene`].
    pub fn extract(
        world: &ae_ecs::World,
        camera: &ae_camera::Camera,
        asset_manager: &crate::asset::AssetManager,
        selected_entities: &std::collections::HashSet<ae_ecs::Entity>,
        active_entity: Option<ae_ecs::Entity>,
        spatial_grid: &ae_transform::SpatialGrid,
    ) -> Self {
        let mut scene = Self::default();
        let mut scratch = RenderSceneScratch::default();
        scene.extract_into_with_scratch(
            &RenderSceneExtractParams {
                world,
                camera,
                asset_manager,
                selected_entities,
                active_entity,
                spatial_grid,
            },
            &mut scratch,
        );
        scene
    }

    /// Extracts visible entities from the ECS World directly into `self`, reusing all vector and
    /// map allocations across frames via `scratch`.
    pub fn extract_into_with_scratch(
        &mut self,
        params: &RenderSceneExtractParams<'_>,
        scratch: &mut RenderSceneScratch,
    ) {
        self.clear_for_reuse(scratch);
        let world = params.world;
        let camera = params.camera;
        let asset_manager = params.asset_manager;
        let selected_entities = params.selected_entities;
        let active_entity = params.active_entity;
        let spatial_grid = params.spatial_grid;

        let total_ents = world.len() as usize;
        Self::collect_reflection_probes_into(world, &mut self.reflection_probes);
        Self::populate_entity_id_map(selected_entities, &mut scratch.entity_id_map);
        scratch.material_dedup.clear();

        // Use dedicated culling matrix (shorter zfar=400) to aggressively cull distant objects
        // on the CPU. The actual render matrix uses zfar=2000 for visual depth quality.
        let frustum = ae_camera::Frustum::from_matrix(camera.build_culling_matrix());
        let has_spatial =
            !spatial_grid.cells.is_empty() || !spatial_grid.always_visible_entities().is_empty();
        let use_sparse_spatial_path = if has_spatial && total_ents > 4096 {
            let candidate_count = Self::count_spatial_candidates(camera, spatial_grid, &frustum);
            candidate_count.saturating_mul(2) < total_ents
        } else {
            false
        };

        let reflection_probes = std::mem::take(&mut self.reflection_probes);
        let active_workers = if use_sparse_spatial_path {
            Self::collect_visible_entities_into(
                world,
                camera,
                selected_entities,
                spatial_grid,
                &frustum,
                &mut scratch.visible_set,
                &mut self.visible_entities,
            );
            let worker_ctx = super::scene_extract::ExtractWorkerContext {
                camera_pos: camera.position_vec3(),
                frustum: &frustum,
                asset_manager,
                selected_entities,
                entity_id_map: &scratch.entity_id_map,
                active_entity,
                spatial_grid,
                use_spatial_exempt_lookup: has_spatial,
                reflection_probes: &reflection_probes,
                perform_frustum_cull: false,
            };
            Self::extract_sparse_visible_list(
                &worker_ctx,
                world,
                &self.visible_entities,
                &mut scratch.worker_buckets,
                false,
            )
        } else {
            let worker_ctx = super::scene_extract::ExtractWorkerContext {
                camera_pos: camera.position_vec3(),
                frustum: &frustum,
                asset_manager,
                selected_entities,
                entity_id_map: &scratch.entity_id_map,
                active_entity,
                spatial_grid,
                use_spatial_exempt_lookup: has_spatial,
                reflection_probes: &reflection_probes,
                perform_frustum_cull: true,
            };
            Self::extract_parallel_archetype_batches(
                &worker_ctx,
                world,
                total_ents,
                &mut scratch.worker_buckets,
            )
        };

        self.finalize_worker_merge_and_lights(FinalizeMergeParams {
            world,
            camera,
            scratch,
            reflection_probes,
            active_workers,
            append_visible_entities: !use_sparse_spatial_path,
            cull_source_count: total_ents,
        });
    }

    /// Extracts strictly non-indirect fallback geometry, selection outlines for active indirect
    /// entities, point lights, and cloned reflection probes on GPU-indirect-driven frames.
    ///
    /// Skips full-world archetype scans and CPU frustum culling over indirect-eligible entities,
    /// keeping per-frame CPU preparation `O(non_indirect + selected + point_lights)`.
    pub fn extract_non_indirect_with_scratch(
        &mut self,
        params: &RenderSceneExtractParams<'_>,
        non_indirect_entities: &[ae_ecs::Entity],
        cached_probes: &[ExtractedReflectionProbe],
        scratch: &mut RenderSceneScratch,
    ) {
        self.clear_for_reuse(scratch);
        self.reflection_probes.extend_from_slice(cached_probes);
        Self::populate_entity_id_map(params.selected_entities, &mut scratch.entity_id_map);
        scratch.material_dedup.clear();

        let frustum = ae_camera::Frustum::from_matrix(params.camera.build_culling_matrix());
        let has_spatial = !params.spatial_grid.cells.is_empty()
            || !params.spatial_grid.always_visible_entities().is_empty();
        let reflection_probes = std::mem::take(&mut self.reflection_probes);
        let worker_ctx = super::scene_extract::ExtractWorkerContext {
            camera_pos: params.camera.position_vec3(),
            frustum: &frustum,
            asset_manager: params.asset_manager,
            selected_entities: params.selected_entities,
            entity_id_map: &scratch.entity_id_map,
            active_entity: params.active_entity,
            spatial_grid: params.spatial_grid,
            use_spatial_exempt_lookup: has_spatial,
            reflection_probes: &reflection_probes,
            perform_frustum_cull: true,
        };

        let mut active_workers = Self::extract_sparse_visible_list(
            &worker_ctx,
            params.world,
            non_indirect_entities,
            &mut scratch.worker_buckets,
            true,
        );

        if !params.selected_entities.is_empty() {
            scratch.visible_set.clear();
            for &entity in non_indirect_entities {
                scratch.visible_set.insert(entity);
            }
            if active_workers == 0 {
                super::scene_extract::prepare_worker_buckets(&mut scratch.worker_buckets, 1);
                active_workers = 1;
            }
            let bucket = &mut scratch.worker_buckets[0];
            for &sel in params.selected_entities {
                if !scratch.visible_set.insert(sel) {
                    continue;
                }
                let mut query = params
                    .world
                    .query_one::<super::scene_extract::SingleEntityFullQuery<'_>>(sel);
                if let Ok((transforms, appearance, (r, kcc, tag, _))) = query.get() {
                    bucket.push_entity_with_request(
                        &worker_ctx,
                        super::scene_extract::EntityExtractRequest {
                            entity: sel,
                            transforms,
                            appearance,
                            culling: Some((r, kcc, tag)),
                            record_visible: false,
                            mode: super::scene_extract::ExtractEmitMode::OutlineOnly,
                        },
                    );
                }
            }
        }

        self.finalize_worker_merge_and_lights(FinalizeMergeParams {
            world: params.world,
            camera: params.camera,
            scratch,
            reflection_probes,
            active_workers,
            append_visible_entities: true,
            cull_source_count: non_indirect_entities.len(),
        });
    }

    fn populate_entity_id_map(
        selected_entities: &std::collections::HashSet<ae_ecs::Entity>,
        entity_id_map: &mut std::collections::HashMap<ae_ecs::Entity, f32>,
    ) {
        entity_id_map.clear();
        for (idx, &e) in selected_entities.iter().enumerate() {
            entity_id_map.insert(e, ((idx % 250) + 1) as f32 / 255.0);
        }
    }

    fn finalize_worker_merge_and_lights(&mut self, params: FinalizeMergeParams<'_>) {
        let FinalizeMergeParams {
            world,
            camera,
            scratch,
            reflection_probes,
            active_workers,
            append_visible_entities,
            cull_source_count,
        } = params;
        if active_workers > 0 {
            let (sorted_buckets, skipped_sort_buckets) = super::scene_extract::merge_worker_buckets(
                self,
                &mut scratch.worker_buckets,
                active_workers,
                &mut super::scene_extract::MergeBucketScratch {
                    material_dedup: &mut scratch.material_dedup,
                    model_vec_pool: &mut scratch.model_vec_pool,
                    model_trackers: &mut scratch.model_trackers,
                    mat_remap: &mut scratch.mat_remap,
                },
                append_visible_entities,
            );
            scratch.last_sorted_buckets_count = sorted_buckets;
            scratch.last_skipped_sort_buckets_count = skipped_sort_buckets;
        } else {
            scratch.last_sorted_buckets_count = 0;
            scratch.last_skipped_sort_buckets_count = 0;
        }
        self.reflection_probes = reflection_probes;
        self.culled_entities_count =
            cull_source_count.saturating_sub(self.visible_entities.len()) as u32;
        Self::collect_point_lights_into(
            world,
            camera,
            &mut scratch.point_light_scratch,
            &mut self.light_uniform,
        );
        let frustum = ae_camera::Frustum::from_matrix(
            camera.build_projection_matrix() * camera.build_view_matrix(),
        );
        crate::render::line::extract_lines_from_world_culled(
            world,
            Some(&frustum),
            &mut self.lines,
        );
    }

    fn count_spatial_candidates(
        camera: &ae_camera::Camera,
        spatial_grid: &ae_transform::SpatialGrid,
        frustum: &ae_camera::Frustum,
    ) -> usize {
        let cam_pos_vec =
            cgmath::Vector3::new(camera.position.x, camera.position.y, camera.position.z);
        let view_distance = 450.0_f32;
        let cell_size = spatial_grid.cell_size;
        let mut count = spatial_grid.always_visible_entities().len();
        spatial_grid.for_each_cell_near_camera(
            cam_pos_vec,
            view_distance,
            |cx, cy, cz, entities| {
                let cell_min = cgmath::Vector3::new(
                    cx as f32 * cell_size,
                    cy as f32 * cell_size,
                    cz as f32 * cell_size,
                );
                let cell_max = cgmath::Vector3::new(
                    (cx as f32 + 1.0) * cell_size,
                    (cy as f32 + 1.0) * cell_size,
                    (cz as f32 + 1.0) * cell_size,
                );
                if frustum.is_aabb_visible(cell_min, cell_max) {
                    count += entities.len();
                }
            },
        );
        count
    }

    fn push_sparse_entity(
        ctx: &super::scene_extract::ExtractWorkerContext<'_>,
        world: &ae_ecs::World,
        entity: ae_ecs::Entity,
        query_culling_and_record: bool,
        bucket: &mut super::scene_extract::WorkerExtractBucket,
    ) {
        if query_culling_and_record {
            let mut q = world.query_one::<super::scene_extract::SingleEntityFullQuery<'_>>(entity);
            if let Ok((transforms, appearance, (r, kcc, tag, _))) = q.get() {
                bucket.push_entity_components(
                    ctx,
                    entity,
                    transforms,
                    appearance,
                    Some((r, kcc, tag)),
                    true,
                );
            }
        } else {
            let mut q = world.query_one::<super::scene_extract::SingleEntitySceneQuery<'_>>(entity);
            if let Ok((transforms, appearance)) = q.get() {
                bucket.push_entity_components(ctx, entity, transforms, appearance, None, false);
            }
        }
    }

    fn extract_sparse_visible_list(
        ctx: &super::scene_extract::ExtractWorkerContext<'_>,
        world: &ae_ecs::World,
        visible_entities: &[ae_ecs::Entity],
        worker_buckets: &mut Vec<super::scene_extract::WorkerExtractBucket>,
        query_culling_and_record: bool,
    ) -> usize {
        if visible_entities.is_empty() {
            return 0;
        }
        let use_parallel =
            visible_entities.len() >= super::scene_extract::PARALLEL_ENTITY_THRESHOLD;
        let active_workers = if use_parallel {
            rayon::current_num_threads().clamp(1, visible_entities.len())
        } else {
            1
        };
        super::scene_extract::prepare_worker_buckets(worker_buckets, active_workers);

        let chunk_len = visible_entities.len().div_ceil(active_workers).max(1);
        if active_workers == 1 {
            let bucket = &mut worker_buckets[0];
            for &entity in visible_entities {
                Self::push_sparse_entity(ctx, world, entity, query_culling_and_record, bucket);
            }
        } else {
            visible_entities
                .par_chunks(chunk_len)
                .zip(worker_buckets[..active_workers].par_iter_mut())
                .for_each(|(chunk, bucket)| {
                    for &entity in chunk {
                        Self::push_sparse_entity(
                            ctx,
                            world,
                            entity,
                            query_culling_and_record,
                            bucket,
                        );
                    }
                });
        }
        active_workers
    }

    fn extract_parallel_archetype_batches(
        ctx: &super::scene_extract::ExtractWorkerContext<'_>,
        world: &ae_ecs::World,
        total_ents: usize,
        worker_buckets: &mut Vec<super::scene_extract::WorkerExtractBucket>,
    ) -> usize {
        let mut query = world.query::<super::scene_extract::ParallelSceneQuery<'_>>();
        let mut batches: Vec<
            Option<ae_ecs::QueryBatch<'_, super::scene_extract::ParallelSceneQuery<'_>>>,
        > = query
            .iter_batched(super::scene_extract::ARCHETYPE_BATCH_SIZE)
            .map(Some)
            .collect();

        if batches.is_empty() {
            return 0;
        }
        let use_parallel =
            total_ents >= super::scene_extract::PARALLEL_ENTITY_THRESHOLD && batches.len() > 1;
        let active_workers = if use_parallel {
            rayon::current_num_threads().clamp(1, batches.len())
        } else {
            1
        };
        super::scene_extract::prepare_worker_buckets(worker_buckets, active_workers);

        if active_workers == 1 {
            let bucket = &mut worker_buckets[0];
            for batch in batches.into_iter().flatten() {
                for (entity, transforms, appearance, (r, kcc, tag, _)) in batch {
                    bucket.push_entity_components(
                        ctx,
                        entity,
                        transforms,
                        appearance,
                        Some((r, kcc, tag)),
                        true,
                    );
                }
            }
        } else {
            let chunk_len = batches.len().div_ceil(active_workers).max(1);
            batches
                .par_chunks_mut(chunk_len)
                .zip(worker_buckets[..active_workers].par_iter_mut())
                .for_each(|(batch_slice, bucket)| {
                    for slot in batch_slice {
                        if let Some(batch) = slot.take() {
                            for (entity, transforms, appearance, (r, kcc, tag, _)) in batch {
                                bucket.push_entity_components(
                                    ctx,
                                    entity,
                                    transforms,
                                    appearance,
                                    Some((r, kcc, tag)),
                                    true,
                                );
                            }
                        }
                    }
                });
        }
        active_workers
    }

    pub(crate) fn collect_reflection_probes_into(
        world: &ae_ecs::World,
        out_probes: &mut Vec<ExtractedReflectionProbe>,
    ) {
        out_probes.clear();
        for (entity, pos, probe, global_transform, hidden) in world
            .query::<(
                ae_ecs::Entity,
                &ae_plugin_api::Position,
                &ae_plugin_api::ReflectionProbe,
                Option<&ae_plugin_api::GlobalTransform>,
                Option<&ae_plugin_api::Hidden>,
            )>()
            .iter()
        {
            if hidden.is_some() {
                continue;
            }
            let world_matrix =
                ae_transform::resolve_world_matrix(global_transform, Some(pos), None, None);
            out_probes.push(ExtractedReflectionProbe {
                entity_bits: entity.to_bits().get(),
                center: [world_matrix.w.x, world_matrix.w.y, world_matrix.w.z],
                probe: probe.sanitized(),
            });
        }
        if out_probes.len() > 1 {
            out_probes.sort_unstable_by(|a, b| {
                b.probe
                    .priority
                    .cmp(&a.probe.priority)
                    .then_with(|| a.entity_bits.cmp(&b.entity_bits))
            });
        }
    }

    #[inline]
    pub(crate) fn select_probe_for_point(
        probes: &[ExtractedReflectionProbe],
        point: [f32; 3],
    ) -> u32 {
        for (idx, item) in probes.iter().enumerate() {
            if item.probe.contains_point(item.center, point) {
                return (idx + 1) as u32;
            }
        }
        0
    }

    fn collect_point_lights_into(
        world: &ae_ecs::World,
        camera: &ae_camera::Camera,
        scratch: &mut Vec<(f32, PointLightUniform)>,
        out_uniform: &mut LightUniform,
    ) {
        scratch.clear();
        let cam_pos = camera.position_vec3();

        for (pos, light, global_transform, hidden) in world
            .query::<(
                &ae_plugin_api::Position,
                &ae_light::Light,
                Option<&ae_plugin_api::GlobalTransform>,
                Option<&ae_plugin_api::Hidden>,
            )>()
            .iter()
        {
            if hidden.is_some() {
                continue;
            }
            let world_matrix =
                ae_transform::resolve_world_matrix(global_transform, Some(pos), None, None);
            let entity_pos = [world_matrix.w.x, world_matrix.w.y, world_matrix.w.z];
            let Some(gpu_light) = light.sanitized_point_params(entity_pos) else {
                continue;
            };
            let dx = gpu_light.position_range[0] - cam_pos.x;
            let dy = gpu_light.position_range[1] - cam_pos.y;
            let dz = gpu_light.position_range[2] - cam_pos.z;
            let dist_sq = dx * dx + dy * dy + dz * dz;
            scratch.push((dist_sq, gpu_light));
        }

        if scratch.len() > MAX_POINT_LIGHTS {
            scratch.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let count = scratch.len().min(MAX_POINT_LIGHTS);
        out_uniform.point_light_count = count as u32;
        for (slot, (_, entry)) in out_uniform
            .point_lights
            .iter_mut()
            .zip(scratch.iter().take(count))
        {
            *slot = *entry;
        }
    }
}

#[cfg(test)]
#[path = "scene_tests.rs"]
mod tests;
