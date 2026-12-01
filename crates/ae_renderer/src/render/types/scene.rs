// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # ECS Render Scene Extraction & Culling
//!
//! Extracts visible entities from the ECS World into GPU-ready instances, applying spatial-partitioned frustum culling.

use ae_light::{LightUniform, MAX_POINT_LIGHTS, PointLightUniform};
use ae_pbr::{Instance, RenderInstanceItem};

/// Reusable scratch buffers avoiding per-frame heap allocations during [`RenderScene`] extraction.
#[derive(Default)]
pub struct RenderSceneScratch {
    visible_set: std::collections::HashSet<ae_ecs::Entity>,
    entity_id_map: std::collections::HashMap<ae_ecs::Entity, f32>,
    model_vec_pool: Vec<Vec<RenderInstanceItem>>,
    point_light_scratch: Vec<(f32, PointLightUniform)>,
}

/// Abstract representation of the scene to decouple RenderState from ECS.
///
/// Constructed by `extract()` or reused in place via `extract_into_with_scratch()` each frame —
/// performs frustum culling and sorts transparent objects back-to-front for correct alpha blending.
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
    /// List of entity IDs that were determined to be visible within the camera's frustum during the culling pass.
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
        self.visible_entities.clear();
        self.culled_entities_count = 0;
    }

    /// Helper method to collect candidate visible entities using SpatialGrid cell-frustum culling,
    /// player tag guarantees, and ground safeguards without per-frame `Vec`/`HashSet` reallocations.
    fn collect_visible_entities_into(
        world: &ae_ecs::World,
        camera: &ae_camera::Camera,
        selected_entities: &std::collections::HashSet<ae_ecs::Entity>,
        spatial_grid: &ae_transform::SpatialGrid,
        frustum: &ae_camera::Frustum,
        visible_set: &mut std::collections::HashSet<ae_ecs::Entity>,
        visible_entities: &mut Vec<ae_ecs::Entity>,
    ) {
        visible_entities.clear();
        if spatial_grid.cells.is_empty() {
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

        for &selected in selected_entities {
            if visible_set.insert(selected) {
                visible_entities.push(selected);
            }
        }

        // Guaranteed Player Visibility: Controlled entities are never culled by SpatialGrid
        for (ent, _ctrl) in world
            .query::<(ae_ecs::Entity, &ae_plugin_api::CharacterController)>()
            .iter()
        {
            if visible_set.insert(ent) {
                visible_entities.push(ent);
            }
        }
        for (ent, _tag) in world
            .query::<(ae_ecs::Entity, &ae_plugin_api::PlayerTag)>()
            .iter()
        {
            if visible_set.insert(ent) {
                visible_entities.push(ent);
            }
        }

        // Ground & Large Entity Safeguard: Ensures Ground Plane and large environment platforms (Static RigidBody, large scale, or Ground/Floor/Zemin/Plane names) are ALWAYS visible
        let mut ground_query = world.query::<(
            ae_ecs::Entity,
            Option<&ae_plugin_api::Name>,
            Option<&ae_plugin_api::RigidBody>,
            Option<&ae_plugin_api::Scale>,
        )>();
        for (ent, name, rb, scale) in ground_query.iter() {
            let is_static_body = rb
                .map(|r| r.body_type == ae_plugin_api::RigidBodyType::Static)
                .unwrap_or(false);
            let is_large_scale = scale.map(|s| s.x >= 20.0 || s.z >= 20.0).unwrap_or(false);
            let is_ground_name = name
                .map(|n| {
                    let s = n.0.as_bytes();
                    s.windows(6).any(|w| w.eq_ignore_ascii_case(b"ground"))
                        || s.windows(5).any(|w| w.eq_ignore_ascii_case(b"floor"))
                        || s.windows(5).any(|w| w.eq_ignore_ascii_case(b"zemin"))
                        || s.windows(5).any(|w| w.eq_ignore_ascii_case(b"plane"))
                })
                .unwrap_or(false);

            if (is_static_body || is_large_scale || is_ground_name) && visible_set.insert(ent) {
                visible_entities.push(ent);
            }
        }

        // Filter out explicitly hidden entities
        visible_entities.retain(|&e| !world.has::<ae_plugin_api::Hidden>(e));
    }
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
        scratch.entity_id_map.clear();
        for (idx, &e) in selected_entities.iter().enumerate() {
            scratch
                .entity_id_map
                .insert(e, ((idx % 250) + 1) as f32 / 255.0);
        }

        // Use dedicated culling matrix (shorter zfar=400) to aggressively cull distant objects
        // on the CPU. The actual render matrix uses zfar=2000 for visual depth quality.
        let frustum = ae_camera::Frustum::from_matrix(camera.build_culling_matrix());
        if !spatial_grid.cells.is_empty() {
            Self::collect_visible_entities_into(
                world,
                camera,
                selected_entities,
                spatial_grid,
                &frustum,
                &mut scratch.visible_set,
                &mut self.visible_entities,
            );
        } else {
            let mut query = world.query::<(
                ae_ecs::Entity,
                &ae_plugin_api::Position,
                Option<&ae_plugin_api::ModelId>,
                Option<&ae_plugin_api::BoundingRadius>,
                Option<&ae_plugin_api::GlobalTransform>,
                Option<&ae_plugin_api::Scale>,
                Option<&ae_plugin_api::CharacterController>,
                Option<&ae_plugin_api::PlayerTag>,
            )>();
            for (
                entity,
                pos,
                model_id,
                bounding_radius,
                global_transform,
                scale,
                kcc,
                player_tag,
            ) in query.iter()
            {
                if world.has::<ae_plugin_api::Hidden>(entity) {
                    continue;
                }

                let (p_world, [sx, sy, sz]) = ae_transform::extract_world_position_and_scale(
                    global_transform,
                    Some(pos),
                    scale,
                );

                let is_exempt = kcc.is_some() || player_tag.is_some() || sx > 10.0 || sz > 10.0;

                if !is_exempt {
                    let base_radius = if let Some(r) = bounding_radius {
                        r.0
                    } else if let Some(m_handle) = model_id.map(|m| m.0) {
                        asset_manager
                            .models
                            .get(m_handle)
                            .map(|asset| asset.bounding_radius())
                            .unwrap_or(1.0)
                    } else {
                        1.0
                    };

                    let scale_extent = sx.max(sy).max(sz).max(1.0);
                    let raw_radius = base_radius * scale_extent;
                    let culling_radius = (raw_radius * 1.25 + 0.5).max(1.5);

                    if !frustum.is_sphere_visible(p_world, culling_radius) {
                        continue;
                    }
                }
                self.visible_entities.push(entity);
            }
        }

        // Unified Instance Processing Loop (reusing scratch/scene storage without per-frame heap allocs)
        for &entity in &self.visible_entities {
            let mut q = world.query_one::<(
                &ae_plugin_api::Position,
                Option<&ae_plugin_api::Rotation>,
                Option<&ae_plugin_api::Scale>,
                Option<&ae_plugin_api::Color>,
                Option<&ae_plugin_api::Emissive>,
                Option<&ae_plugin_api::ModelId>,
                Option<&ae_plugin_api::Shape>,
                Option<&ae_plugin_api::SpriteId>,
                Option<&ae_plugin_api::SpriteRenderer>,
                Option<&ae_plugin_api::GlobalTransform>,
                Option<&ae_plugin_api::LodGroup>,
                Option<&ae_plugin_api::PbrMaterial>,
            )>(entity);

            if let Ok((
                pos,
                rot,
                scale,
                color,
                emissive,
                model_id,
                shape,
                sprite_id,
                sprite_renderer,
                global_transform,
                lod_group,
                pbr_material,
            )) = q.get()
            {
                let model_matrix =
                    ae_transform::resolve_world_matrix(global_transform, Some(pos), rot, scale);
                let p_world =
                    cgmath::Vector3::new(model_matrix.w.x, model_matrix.w.y, model_matrix.w.z);

                let base_color = color
                    .map(|c| [c.r, c.g, c.b, c.a])
                    .unwrap_or([1.0, 1.0, 1.0, 1.0]);
                let is_selected = selected_entities.contains(&entity);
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
                    let cam_pos = camera.position_vec3();
                    let dist = (p_world - cam_pos).magnitude();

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
                    let is_primary = active_entity == Some(entity);
                    let sel_level = if is_primary { 1.0 } else { 0.5 };
                    let entity_id = scratch.entity_id_map.get(&entity).copied().unwrap_or(0.1);
                    sel_instance.color = [sel_level, entity_id, 0.0, 1.0];

                    if let Some(m_handle) = active_model_handle {
                        self.selected_model_instances.push((m_handle, sel_instance));
                    } else if let Some(s) = shape {
                        self.selected_primitive_instances.push((*s, sel_instance));
                    }
                }

                let material_id = match pbr_material {
                    Some(mat) => {
                        self.material_overrides.push(*mat);
                        self.material_overrides.len() as u32
                    }
                    None => 0,
                };

                if let Some(m_handle) = active_model_handle {
                    let tex_handle = sprite_id.map(|s_id| s_id.0);
                    let is_mirrored = if let Some(s) = scale {
                        (s.x * s.y * s.z) < 0.0
                    } else {
                        instance.is_mirrored()
                    };
                    let render_item = RenderInstanceItem {
                        instance,
                        world_position: [p_world.x, p_world.y, p_world.z],
                        texture: tex_handle,
                        is_mirrored,
                        material_id,
                    };
                    self.model_instance_data
                        .entry(m_handle)
                        .or_insert_with(|| scratch.model_vec_pool.pop().unwrap_or_default())
                        .push(render_item);
                } else if let Some(s) = shape {
                    let tex_handle = sprite_id.map(|s_id| s_id.0);
                    let is_mirrored = if let Some(s) = scale {
                        (s.x * s.y * s.z) < 0.0
                    } else {
                        instance.is_mirrored()
                    };
                    let render_item = RenderInstanceItem {
                        instance,
                        world_position: [p_world.x, p_world.y, p_world.z],
                        texture: tex_handle,
                        is_mirrored,
                        material_id,
                    };
                    match s {
                        ae_plugin_api::Shape::Cube => self.cube_instances.push(render_item),
                        ae_plugin_api::Shape::Triangle => self.triangle_instances.push(render_item),
                        ae_plugin_api::Shape::Sphere => self.sphere_instances.push(render_item),
                        ae_plugin_api::Shape::Cylinder => self.cylinder_instances.push(render_item),
                        ae_plugin_api::Shape::Capsule => self.capsule_instances.push(render_item),
                        ae_plugin_api::Shape::Torus => self.torus_instances.push(render_item),
                    }
                } else if let Some(tex_handle) = sprite_id
                    .map(|s_id| s_id.0)
                    .or_else(|| sprite_renderer.and_then(|sr| sr.texture))
                {
                    use cgmath::InnerSpace;
                    let cam_pos = camera.position_vec3();
                    let dist = (p_world - cam_pos).magnitude();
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

        self.culled_entities_count = total_ents.saturating_sub(self.visible_entities.len()) as u32;
        Self::collect_point_lights_into(
            world,
            camera,
            &mut scratch.point_light_scratch,
            &mut self.light_uniform,
        );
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
mod tests {
    use super::*;
    use crate::asset::AssetStorage;

    #[test]
    fn test_render_scene_extract_supports_sprite_renderer_and_skips_hidden_or_empty() {
        let mut handles = AssetStorage::<()>::new();
        let tex_handle = handles.insert(());

        let mut world = ae_ecs::World::new();
        let visible_ent = world.spawn((
            ae_plugin_api::Position::new(0.0, 1.0, 0.0),
            ae_plugin_api::SpriteRenderer {
                texture: Some(tex_handle),
                tint: [0.4, 0.6, 0.8, 0.9],
                ..Default::default()
            },
        ));
        let _hidden_ent = world.spawn((
            ae_plugin_api::Position::new(1.0, 1.0, 0.0),
            ae_plugin_api::Hidden,
            ae_plugin_api::SpriteRenderer {
                texture: Some(tex_handle),
                ..Default::default()
            },
        ));
        let _untextured_ent = world.spawn((
            ae_plugin_api::Position::new(2.0, 1.0, 0.0),
            ae_plugin_api::SpriteRenderer::default(),
        ));

        let camera = ae_camera::Camera {
            position: cgmath::Point3::new(0.0, 1.0, 5.0),
            yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
            pitch: cgmath::Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ae_camera::ProjectionMode::Perspective,
            ortho_scale: 10.0,
            target: cgmath::Point3::new(0.0, 1.0, 0.0),
        };
        let assets = crate::asset::AssetManager::new();
        let selected = std::collections::HashSet::new();
        let grid = ae_transform::SpatialGrid::new(128.0);

        let scene = RenderScene::extract(&world, &camera, &assets, &selected, None, &grid);
        assert!(scene.visible_entities.contains(&visible_ent));
        assert_eq!(
            scene.transparent_objs.len(),
            1,
            "SpriteRenderer with texture must extract into 3D transparent_objs even without SpriteId"
        );
        assert_eq!(scene.transparent_objs[0].1, tex_handle);
        assert_eq!(scene.transparent_objs[0].2.color, [0.4, 0.6, 0.8, 0.9]);
    }

    #[test]
    fn test_extract_into_with_scratch_reuses_buffers_and_clears_stale_items() {
        let mut handles = AssetStorage::<()>::new();
        let tex_handle = handles.insert(());
        let camera = ae_camera::Camera {
            position: cgmath::Point3::new(0.0, 1.0, 5.0),
            yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
            pitch: cgmath::Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ae_camera::ProjectionMode::Perspective,
            ortho_scale: 10.0,
            target: cgmath::Point3::new(0.0, 1.0, 0.0),
        };
        let assets = crate::asset::AssetManager::new();
        let selected = std::collections::HashSet::new();
        let grid = ae_transform::SpatialGrid::new(128.0);

        let mut world = ae_ecs::World::new();
        let ent = world.spawn((
            ae_plugin_api::Position::new(0.0, 1.0, 0.0),
            ae_plugin_api::SpriteRenderer {
                texture: Some(tex_handle),
                ..Default::default()
            },
        ));

        let mut scene = RenderScene::default();
        let mut scratch = RenderSceneScratch::default();
        let params = RenderSceneExtractParams {
            world: &world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
        };

        scene.extract_into_with_scratch(&params, &mut scratch);
        assert_eq!(scene.transparent_objs.len(), 1);
        assert!(scene.visible_entities.contains(&ent));
        let ptr_first = scene.transparent_objs.as_ptr();
        let cap_first = scene.transparent_objs.capacity();

        // Re-extracting into the same scene preserves buffer allocation & yields identical state.
        scene.extract_into_with_scratch(&params, &mut scratch);
        assert_eq!(scene.transparent_objs.len(), 1);
        assert_eq!(scene.transparent_objs.as_ptr(), ptr_first);
        assert_eq!(scene.transparent_objs.capacity(), cap_first);

        // Negative / empty world boundary must wipe prior frame entries without panicking.
        let empty_world = ae_ecs::World::new();
        let empty_params = RenderSceneExtractParams {
            world: &empty_world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
        };
        scene.extract_into_with_scratch(&empty_params, &mut scratch);
        assert!(scene.transparent_objs.is_empty());
        assert!(scene.visible_entities.is_empty());
        assert_eq!(scene.transparent_objs.capacity(), cap_first);
    }

    #[test]
    fn test_extract_emissive_and_nearest_point_lights_skip_hidden_or_disabled() {
        let camera = ae_camera::Camera {
            position: cgmath::Point3::new(0.0, 1.0, 0.0),
            yaw: cgmath::Rad(0.0),
            pitch: cgmath::Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ae_camera::ProjectionMode::Perspective,
            ortho_scale: 10.0,
            target: cgmath::Point3::new(1.0, 1.0, 0.0),
        };
        let assets = crate::asset::AssetManager::new();
        let selected = std::collections::HashSet::new();
        let grid = ae_transform::SpatialGrid::new(128.0);

        let mut world = ae_ecs::World::new();
        world.spawn((
            ae_plugin_api::Position::new(2.0, 1.0, 0.0),
            ae_plugin_api::Shape::Cube,
            ae_plugin_api::Emissive::new([0.2, 0.8, 1.0], 5.0),
        ));
        // Spawn 10 lights + 1 hidden + 1 zero-intensity -> must pick nearest 8 valid entries.
        world.spawn((
            ae_plugin_api::Position::new(1.0, 1.0, 0.0),
            ae_plugin_api::Hidden,
            ae_light::Light {
                intensity: 10.0,
                ..Default::default()
            },
        ));
        world.spawn((
            ae_plugin_api::Position::new(1.5, 1.0, 0.0),
            ae_light::Light {
                intensity: 0.0,
                ..Default::default()
            },
        ));
        for i in 1..=10_u32 {
            world.spawn((
                ae_plugin_api::Position::new(i as f32 * 2.0, 1.0, 0.0),
                ae_light::Light {
                    color: [1.0, 0.5, 0.0],
                    intensity: i as f32,
                    range: 20.0,
                    ..Default::default()
                },
            ));
        }

        let mut scene = RenderScene::default();
        let mut scratch = RenderSceneScratch::default();
        scene.extract_into_with_scratch(
            &RenderSceneExtractParams {
                world: &world,
                camera: &camera,
                asset_manager: &assets,
                selected_entities: &selected,
                active_entity: None,
                spatial_grid: &grid,
            },
            &mut scratch,
        );

        assert_eq!(scene.cube_instances.len(), 1);
        assert_eq!(
            scene.cube_instances[0].instance.emissive,
            [1.0, 4.0, 5.0, 1.0]
        );
        assert_eq!(
            scene.light_uniform.point_light_count,
            MAX_POINT_LIGHTS as u32
        );
        // Nearest valid light at x = 2.0 (intensity = 1.0) must come first.
        assert_eq!(scene.light_uniform.point_lights[0].position_range[0], 2.0);
        assert_eq!(scene.light_uniform.point_lights[0].color_intensity[3], 1.0);
    }
}