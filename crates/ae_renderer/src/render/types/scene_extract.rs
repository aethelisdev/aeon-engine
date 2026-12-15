// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Parallel Worker-Bucket Render Scene Extraction
//!
//! Splits archetype batches and spatial entity slices across `rayon` worker threads using
//! pre-allocated retained [`WorkerExtractBucket`] storage (`0` steady-state allocations), merging
//! results into [`super::scene::RenderScene`] and skipping redundant sorts on uniform buckets.

use super::scene::{ExtractedReflectionProbe, PbrMaterialKey, RenderScene};
use super::scene_sort::{
    BucketRunTracker, SortOutcome, batch_sort_key, primitive_batch_sort_key, sort_bucket_if_needed,
    sort_primitive_bucket_if_needed,
};
use ae_pbr::{Instance, RenderInstanceItem};
use std::collections::{HashMap, HashSet};

pub(super) const PARALLEL_ENTITY_THRESHOLD: usize = 512;
pub(super) const ARCHETYPE_BATCH_SIZE: u32 = 2048;

pub(crate) type TransformComponents<'a> = (
    &'a ae_plugin_api::Position,
    Option<&'a ae_plugin_api::Rotation>,
    Option<&'a ae_plugin_api::Scale>,
    Option<&'a ae_plugin_api::GlobalTransform>,
);

pub(crate) type AppearanceComponents<'a> = (
    Option<&'a ae_plugin_api::Color>,
    Option<&'a ae_plugin_api::Emissive>,
    Option<&'a ae_plugin_api::ModelId>,
    Option<&'a ae_plugin_api::Shape>,
    Option<&'a ae_plugin_api::SpriteId>,
    Option<&'a ae_plugin_api::SpriteRenderer>,
    Option<&'a ae_plugin_api::LodGroup>,
    Option<&'a ae_plugin_api::PbrMaterial>,
);

pub(crate) type CullingMetaComponents<'a> = (
    Option<&'a ae_plugin_api::BoundingRadius>,
    Option<&'a ae_plugin_api::CharacterController>,
    Option<&'a ae_plugin_api::PlayerTag>,
    ae_ecs::Without<ae_plugin_api::Hidden>,
);

/// Computes the world-space conservative bounding sphere radius used for frustum and GPU culling.
#[inline]
pub(crate) fn compute_culling_bounding_radius(
    asset_manager: &crate::asset::AssetManager,
    bounding_radius: Option<&ae_plugin_api::BoundingRadius>,
    model_id: Option<&ae_plugin_api::ModelId>,
    scale: [f32; 3],
) -> f32 {
    let base_radius = if let Some(r) = bounding_radius {
        if r.0.is_finite() && r.0 > 0.0 {
            r.0
        } else {
            1.0
        }
    } else if let Some(m_handle) = model_id.map(|m| m.0) {
        asset_manager
            .models
            .get(m_handle)
            .map(|asset| asset.bounding_radius())
            .unwrap_or(1.0)
    } else {
        1.0
    };
    let sx = if scale[0].is_finite() {
        scale[0].abs()
    } else {
        1.0
    };
    let sy = if scale[1].is_finite() {
        scale[1].abs()
    } else {
        1.0
    };
    let sz = if scale[2].is_finite() {
        scale[2].abs()
    } else {
        1.0
    };
    let scale_extent = sx.max(sy).max(sz).max(1.0);
    (base_radius * scale_extent * 1.25 + 0.5).max(1.5)
}

pub(crate) type ParallelSceneQuery<'a> = (
    ae_ecs::Entity,
    TransformComponents<'a>,
    AppearanceComponents<'a>,
    CullingMetaComponents<'a>,
);

pub(super) type SingleEntitySceneQuery<'a> = (TransformComponents<'a>, AppearanceComponents<'a>);

pub(super) type SingleEntityFullQuery<'a> = (
    TransformComponents<'a>,
    AppearanceComponents<'a>,
    CullingMetaComponents<'a>,
);

/// Input descriptor for extracting a single entity into [`WorkerExtractBucket`].
pub(super) struct EntityExtractRequest<'a> {
    pub entity: ae_ecs::Entity,
    pub transforms: TransformComponents<'a>,
    pub appearance: AppearanceComponents<'a>,
    pub culling: Option<(
        Option<&'a ae_plugin_api::BoundingRadius>,
        Option<&'a ae_plugin_api::CharacterController>,
        Option<&'a ae_plugin_api::PlayerTag>,
    )>,
    pub record_visible: bool,
    pub mode: ExtractEmitMode,
}

/// Read-only shared context broadcast to all extraction workers without locking or cloning.
pub(super) struct ExtractWorkerContext<'a> {
    pub camera_pos: cgmath::Vector3<f32>,
    pub frustum: &'a ae_camera::Frustum,
    pub asset_manager: &'a crate::asset::AssetManager,
    pub selected_entities: &'a HashSet<ae_ecs::Entity>,
    pub entity_id_map: &'a HashMap<ae_ecs::Entity, f32>,
    pub active_entity: Option<ae_ecs::Entity>,
    pub spatial_grid: &'a ae_transform::SpatialGrid,
    pub use_spatial_exempt_lookup: bool,
    pub reflection_probes: &'a [ExtractedReflectionProbe],
    pub perform_frustum_cull: bool,
}

/// Retained thread-local accumulation bucket reused across frames with zero steady-state allocs.
#[derive(Default)]
pub(super) struct WorkerExtractBucket {
    pub visible_entities: Vec<ae_ecs::Entity>,
    pub triangle_instances: Vec<RenderInstanceItem>,
    pub cube_instances: Vec<RenderInstanceItem>,
    pub sphere_instances: Vec<RenderInstanceItem>,
    pub cylinder_instances: Vec<RenderInstanceItem>,
    pub capsule_instances: Vec<RenderInstanceItem>,
    pub torus_instances: Vec<RenderInstanceItem>,
    pub transparent_objs: Vec<(f32, crate::asset::AssetHandle, Instance)>,
    pub model_instance_data: HashMap<crate::asset::AssetHandle, Vec<RenderInstanceItem>>,
    pub selected_primitive_instances: Vec<(ae_plugin_api::Shape, Instance)>,
    pub selected_model_instances: Vec<(crate::asset::AssetHandle, Instance)>,
    pub material_overrides: Vec<ae_plugin_api::PbrMaterial>,
    pub material_dedup: HashMap<PbrMaterialKey, u32>,
    tri_tracker: BucketRunTracker,
    cube_tracker: BucketRunTracker,
    sphere_tracker: BucketRunTracker,
    cyl_tracker: BucketRunTracker,
    cap_tracker: BucketRunTracker,
    torus_tracker: BucketRunTracker,
    model_trackers: HashMap<crate::asset::AssetHandle, BucketRunTracker>,
}

/// Controls whether entity extraction emits full forward/shadow instances or selection outlines only.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum ExtractEmitMode {
    /// Emits selection outlines (when selected) and full forward/shadow geometry instances.
    Full,
    /// Emits strictly selection outline entries for indirect-rendered selected entities.
    OutlineOnly,
}

impl WorkerExtractBucket {
    pub fn clear_for_reuse(&mut self) {
        self.visible_entities.clear();
        self.triangle_instances.clear();
        self.cube_instances.clear();
        self.sphere_instances.clear();
        self.cylinder_instances.clear();
        self.capsule_instances.clear();
        self.torus_instances.clear();
        self.transparent_objs.clear();
        for list in self.model_instance_data.values_mut() {
            list.clear();
        }
        self.selected_primitive_instances.clear();
        self.selected_model_instances.clear();
        self.material_overrides.clear();
        self.material_dedup.clear();
        self.tri_tracker.clear();
        self.cube_tracker.clear();
        self.sphere_tracker.clear();
        self.cyl_tracker.clear();
        self.cap_tracker.clear();
        self.torus_tracker.clear();
        for tracker in self.model_trackers.values_mut() {
            tracker.clear();
        }
    }

    pub fn push_entity_components(
        &mut self,
        ctx: &ExtractWorkerContext<'_>,
        entity: ae_ecs::Entity,
        transforms: TransformComponents<'_>,
        appearance: AppearanceComponents<'_>,
        culling: Option<(
            Option<&ae_plugin_api::BoundingRadius>,
            Option<&ae_plugin_api::CharacterController>,
            Option<&ae_plugin_api::PlayerTag>,
        )>,
        record_visible: bool,
    ) {
        self.push_entity_with_request(
            ctx,
            EntityExtractRequest {
                entity,
                transforms,
                appearance,
                culling,
                record_visible,
                mode: ExtractEmitMode::Full,
            },
        );
    }

    pub fn push_entity_with_request(
        &mut self,
        ctx: &ExtractWorkerContext<'_>,
        req: EntityExtractRequest<'_>,
    ) {
        let EntityExtractRequest {
            entity,
            transforms,
            appearance,
            culling,
            record_visible,
            mode,
        } = req;
        let is_selected =
            !ctx.selected_entities.is_empty() && ctx.selected_entities.contains(&entity);
        if mode == ExtractEmitMode::OutlineOnly && !is_selected {
            return;
        }
        let (pos, rot, scale, global_transform) = transforms;
        let (color, emissive, model_id, shape, sprite_id, sprite_renderer, lod_group, pbr_material) =
            appearance;

        if global_transform.is_none()
            && (!pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite())
        {
            return;
        }
        let model_matrix =
            ae_transform::resolve_world_matrix(global_transform, Some(pos), rot, scale);
        let p_world = cgmath::Vector3::new(model_matrix.w.x, model_matrix.w.y, model_matrix.w.z);
        if !p_world.x.is_finite() || !p_world.y.is_finite() || !p_world.z.is_finite() {
            return;
        }

        if ctx.perform_frustum_cull {
            let (bounding_radius, kcc, player_tag) = culling.unwrap_or((None, None, None));
            let [sx, sy, sz] = scale.map_or([1.0, 1.0, 1.0], |s| [s.x, s.y, s.z]);
            let is_exempt =
                kcc.is_some() || player_tag.is_some() || sx > 10.0 || sz > 10.0 || is_selected;

            if !is_exempt {
                let culling_radius = compute_culling_bounding_radius(
                    ctx.asset_manager,
                    bounding_radius,
                    model_id,
                    [sx, sy, sz],
                );
                let culled = !ctx.frustum.is_sphere_visible(p_world, culling_radius)
                    && !(ctx.use_spatial_exempt_lookup
                        && ctx.spatial_grid.is_always_visible(entity));
                if culled {
                    return;
                }
            }
        }

        if record_visible {
            self.visible_entities.push(entity);
        }

        let base_color = color
            .map(|c| [c.r, c.g, c.b, c.a])
            .unwrap_or([1.0, 1.0, 1.0, 1.0]);
        let final_color = if is_selected {
            [
                (base_color[0] * 1.1 + 0.1).min(1.0),
                (base_color[1] * 1.1 + 0.15).min(1.0),
                (base_color[2] * 1.1 + 0.2).min(1.0),
                base_color[3],
            ]
        } else {
            base_color
        };
        let emissive_rgb = emissive.map_or([0.0; 3], |em| em.hdr_color());
        let instance = Instance {
            model_matrix: Into::<[[f32; 4]; 4]>::into(model_matrix),
            color: final_color,
            emissive: [emissive_rgb[0], emissive_rgb[1], emissive_rgb[2], 1.0],
        };

        let mut active_model_handle = model_id.map(|m| m.0);
        if let Some(lod) = lod_group {
            use cgmath::InnerSpace;
            let dist = (p_world - ctx.camera_pos).magnitude();
            if dist < lod.threshold_1 {
                active_model_handle = Some(lod.lod_0);
            } else if dist < lod.threshold_2 {
                active_model_handle = lod.lod_1.or(Some(lod.lod_0));
            } else {
                active_model_handle = lod.lod_2.or(lod.lod_1).or(Some(lod.lod_0));
            }
        }

        if is_selected {
            let mut sel_instance = instance;
            let sel_level = if ctx.active_entity == Some(entity) {
                1.0
            } else {
                0.5
            };
            let entity_id = ctx.entity_id_map.get(&entity).copied().unwrap_or(0.1);
            sel_instance.color = [sel_level, entity_id, 0.0, 1.0];
            if let Some(m_handle) = active_model_handle {
                self.selected_model_instances.push((m_handle, sel_instance));
            } else if let Some(s) = shape {
                self.selected_primitive_instances.push((*s, sel_instance));
            }
        }
        if mode == ExtractEmitMode::OutlineOnly {
            return;
        }

        let probe_id = if ctx.reflection_probes.is_empty() {
            0
        } else {
            RenderScene::select_probe_for_point(
                ctx.reflection_probes,
                [p_world.x, p_world.y, p_world.z],
            )
        };
        let material_id = match pbr_material {
            Some(mat) => {
                let key = PbrMaterialKey::from_component(mat);
                *self.material_dedup.entry(key).or_insert_with(|| {
                    self.material_overrides.push(*mat);
                    self.material_overrides.len() as u32
                })
            }
            None => 0,
        };

        if let Some(m_handle) = active_model_handle {
            let render_item =
                build_render_item(instance, p_world, sprite_id, scale, material_id, probe_id);
            let key = batch_sort_key(&render_item);
            self.model_instance_data
                .entry(m_handle)
                .or_default()
                .push(render_item);
            self.model_trackers
                .entry(m_handle)
                .or_default()
                .record_key(key);
        } else if let Some(s) = shape {
            let render_item =
                build_render_item(instance, p_world, sprite_id, scale, material_id, probe_id);
            let key = primitive_batch_sort_key(&render_item, &self.material_overrides);
            match s {
                ae_plugin_api::Shape::Cube => {
                    self.cube_instances.push(render_item);
                    self.cube_tracker.record_key(key);
                }
                ae_plugin_api::Shape::Triangle => {
                    self.triangle_instances.push(render_item);
                    self.tri_tracker.record_key(key);
                }
                ae_plugin_api::Shape::Sphere => {
                    self.sphere_instances.push(render_item);
                    self.sphere_tracker.record_key(key);
                }
                ae_plugin_api::Shape::Cylinder => {
                    self.cylinder_instances.push(render_item);
                    self.cyl_tracker.record_key(key);
                }
                ae_plugin_api::Shape::Capsule => {
                    self.capsule_instances.push(render_item);
                    self.cap_tracker.record_key(key);
                }
                ae_plugin_api::Shape::Torus => {
                    self.torus_instances.push(render_item);
                    self.torus_tracker.record_key(key);
                }
            }
        } else if let Some(tex_handle) = sprite_id
            .map(|s_id| s_id.0)
            .or_else(|| sprite_renderer.and_then(|sr| sr.texture))
            .filter(|_| !sprite_renderer.is_some_and(|sr| !sr.enabled))
        {
            use cgmath::InnerSpace;
            let dist = (p_world - ctx.camera_pos).magnitude();
            let mut sprite_instance = instance;
            if let Some(sr) = sprite_renderer {
                sprite_instance.color = [
                    instance.color[0] * sr.tint[0],
                    instance.color[1] * sr.tint[1],
                    instance.color[2] * sr.tint[2],
                    instance.color[3] * sr.tint[3],
                ];
            }
            self.transparent_objs
                .push((dist, tex_handle, sprite_instance));
        }
    }
}

#[inline]
fn build_render_item(
    instance: Instance,
    p_world: cgmath::Vector3<f32>,
    sprite_id: Option<&ae_plugin_api::SpriteId>,
    scale: Option<&ae_plugin_api::Scale>,
    material_id: u32,
    probe_id: u32,
) -> RenderInstanceItem {
    let tex_handle = sprite_id.map(|s_id| s_id.0);
    let is_mirrored = if let Some(s) = scale {
        (s.x * s.y * s.z) < 0.0
    } else {
        instance.is_mirrored()
    };
    RenderInstanceItem {
        instance,
        world_position: [p_world.x, p_world.y, p_world.z],
        texture: tex_handle,
        is_mirrored,
        material_id,
        probe_id,
    }
}

/// Ensures `worker_buckets` has `target_len` cleared reusable worker buckets without shrinking.
pub(super) fn prepare_worker_buckets(
    worker_buckets: &mut Vec<WorkerExtractBucket>,
    target_len: usize,
) {
    let clamped_len = target_len.max(1);
    while worker_buckets.len() < clamped_len {
        worker_buckets.push(WorkerExtractBucket::default());
    }
    for bucket in worker_buckets.iter_mut().take(clamped_len) {
        bucket.clear_for_reuse();
    }
}

/// Reusable merge scratch avoiding per-frame `HashMap`/`Vec` allocations during bucket merge.
pub(super) struct MergeBucketScratch<'a> {
    pub material_dedup: &'a mut HashMap<PbrMaterialKey, u32>,
    pub model_vec_pool: &'a mut Vec<Vec<RenderInstanceItem>>,
    pub model_trackers: &'a mut HashMap<crate::asset::AssetHandle, BucketRunTracker>,
    pub mat_remap: &'a mut Vec<u32>,
}

/// Merges `active_workers` into `scene` cleanly, remapping thread-local material IDs only when used,
/// and sorts heterogeneous draw buckets (skipping uniform or contiguous-run buckets in `O(1)`).
///
/// Returns `(sorted_buckets_count, skipped_sort_buckets_count)`.
pub(super) fn merge_worker_buckets(
    scene: &mut RenderScene,
    worker_buckets: &mut [WorkerExtractBucket],
    active_workers: usize,
    scratch: &mut MergeBucketScratch<'_>,
    append_visible_entities: bool,
) -> (u32, u32) {
    let mut tri_tracker = BucketRunTracker::default();
    let mut cube_tracker = BucketRunTracker::default();
    let mut sphere_tracker = BucketRunTracker::default();
    let mut cyl_tracker = BucketRunTracker::default();
    let mut cap_tracker = BucketRunTracker::default();
    let mut torus_tracker = BucketRunTracker::default();
    scratch.model_trackers.clear();

    for bucket in worker_buckets.iter_mut().take(active_workers) {
        let has_mats = !bucket.material_overrides.is_empty();
        if has_mats {
            scratch.mat_remap.clear();
            scratch.mat_remap.push(0);
            for mat in &bucket.material_overrides {
                let key = PbrMaterialKey::from_component(mat);
                let global_id = *scratch.material_dedup.entry(key).or_insert_with(|| {
                    scene.material_overrides.push(*mat);
                    scene.material_overrides.len() as u32
                });
                scratch.mat_remap.push(global_id);
            }
            remap_bucket_materials(bucket, scratch.mat_remap, &scene.material_overrides);
        }

        if append_visible_entities {
            scene
                .visible_entities
                .extend_from_slice(&bucket.visible_entities);
        }
        scene
            .triangle_instances
            .extend_from_slice(&bucket.triangle_instances);
        scene
            .cube_instances
            .extend_from_slice(&bucket.cube_instances);
        scene
            .sphere_instances
            .extend_from_slice(&bucket.sphere_instances);
        scene
            .cylinder_instances
            .extend_from_slice(&bucket.cylinder_instances);
        scene
            .capsule_instances
            .extend_from_slice(&bucket.capsule_instances);
        scene
            .torus_instances
            .extend_from_slice(&bucket.torus_instances);
        scene
            .transparent_objs
            .extend_from_slice(&bucket.transparent_objs);
        scene
            .selected_primitive_instances
            .extend_from_slice(&bucket.selected_primitive_instances);
        scene
            .selected_model_instances
            .extend_from_slice(&bucket.selected_model_instances);

        tri_tracker.merge_other(&bucket.tri_tracker);
        cube_tracker.merge_other(&bucket.cube_tracker);
        sphere_tracker.merge_other(&bucket.sphere_tracker);
        cyl_tracker.merge_other(&bucket.cyl_tracker);
        cap_tracker.merge_other(&bucket.cap_tracker);
        torus_tracker.merge_other(&bucket.torus_tracker);

        for (&handle, list) in &bucket.model_instance_data {
            if list.is_empty() {
                continue;
            }
            scene
                .model_instance_data
                .entry(handle)
                .or_insert_with(|| scratch.model_vec_pool.pop().unwrap_or_default())
                .extend_from_slice(list);
            if let Some(t) = bucket.model_trackers.get(&handle) {
                scratch
                    .model_trackers
                    .entry(handle)
                    .or_default()
                    .merge_other(t);
            }
        }
    }

    let mut sorted_count = 0u32;
    let mut skipped_count = 0u32;
    let mut record_outcome = |outcome: SortOutcome| match outcome {
        SortOutcome::Trivial => {}
        SortOutcome::SkippedContiguous => skipped_count += 1,
        SortOutcome::Sorted => sorted_count += 1,
    };

    record_outcome(sort_primitive_bucket_if_needed(
        &mut scene.triangle_instances,
        &tri_tracker,
        &scene.material_overrides,
    ));
    record_outcome(sort_primitive_bucket_if_needed(
        &mut scene.cube_instances,
        &cube_tracker,
        &scene.material_overrides,
    ));
    record_outcome(sort_primitive_bucket_if_needed(
        &mut scene.sphere_instances,
        &sphere_tracker,
        &scene.material_overrides,
    ));
    record_outcome(sort_primitive_bucket_if_needed(
        &mut scene.cylinder_instances,
        &cyl_tracker,
        &scene.material_overrides,
    ));
    record_outcome(sort_primitive_bucket_if_needed(
        &mut scene.capsule_instances,
        &cap_tracker,
        &scene.material_overrides,
    ));
    record_outcome(sort_primitive_bucket_if_needed(
        &mut scene.torus_instances,
        &torus_tracker,
        &scene.material_overrides,
    ));
    for (handle, insts) in &mut scene.model_instance_data {
        if let Some(tracker) = scratch.model_trackers.get(handle) {
            record_outcome(sort_bucket_if_needed(insts, tracker));
        } else {
            let mut fallback = BucketRunTracker::default();
            for item in insts.iter() {
                fallback.record_key(batch_sort_key(item));
            }
            record_outcome(sort_bucket_if_needed(insts, &fallback));
        }
    }
    (sorted_count, skipped_count)
}

fn remap_bucket_materials(
    bucket: &mut WorkerExtractBucket,
    mat_remap: &[u32],
    material_overrides: &[ae_plugin_api::PbrMaterial],
) {
    let remap_primitive_slice = |items: &mut [RenderInstanceItem],
                                 tracker: &mut BucketRunTracker| {
        tracker.clear();
        for item in items.iter_mut() {
            if item.material_id != 0
                && let Some(&global_id) = mat_remap.get(item.material_id as usize)
            {
                item.material_id = global_id;
            }
            tracker.record_key(primitive_batch_sort_key(item, material_overrides));
        }
    };
    remap_primitive_slice(&mut bucket.triangle_instances, &mut bucket.tri_tracker);
    remap_primitive_slice(&mut bucket.cube_instances, &mut bucket.cube_tracker);
    remap_primitive_slice(&mut bucket.sphere_instances, &mut bucket.sphere_tracker);
    remap_primitive_slice(&mut bucket.cylinder_instances, &mut bucket.cyl_tracker);
    remap_primitive_slice(&mut bucket.capsule_instances, &mut bucket.cap_tracker);
    remap_primitive_slice(&mut bucket.torus_instances, &mut bucket.torus_tracker);
    for (handle, list) in &mut bucket.model_instance_data {
        let tracker = bucket.model_trackers.entry(*handle).or_default();
        tracker.clear();
        for item in list.iter_mut() {
            if item.material_id != 0
                && let Some(&global_id) = mat_remap.get(item.material_id as usize)
            {
                item.material_id = global_id;
            }
            tracker.record_key(batch_sort_key(item));
        }
    }
}
