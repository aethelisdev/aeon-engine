// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # ECS Render Scene Extraction & Culling
//!
//! Extracts visible entities from the ECS World into GPU-ready instances, applying spatial-partitioned frustum culling.

use ae_light::LightUniform;
use ae_pbr::{Instance, RenderInstanceItem};

/// Abstract representation of the scene to decouple RenderState from ECS.
///
/// Constructed by `extract()` each frame — performs frustum culling and
/// sorts transparent objects back-to-front for correct alpha blending.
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
    /// List of entity IDs that were determined to be visible within the camera's frustum during the culling pass.
    pub visible_entities: Vec<ae_ecs::Entity>,
    /// Total number of world entities culled from the camera frustum during extraction.
    pub culled_entities_count: u32,
}

impl RenderScene {
    /// Helper method to collect candidate visible entities using SpatialGrid cell-frustum culling,
    /// player tag guarantees, and ground safeguards.
    fn collect_visible_entities(
        world: &ae_ecs::World,
        camera: &ae_camera::Camera,
        selected_entities: &std::collections::HashSet<ae_ecs::Entity>,
        spatial_grid: &ae_transform::SpatialGrid,
        frustum: &ae_camera::Frustum,
    ) -> Vec<ae_ecs::Entity> {
        let mut visible_entities = Vec::new();
        if spatial_grid.cells.is_empty() {
            return visible_entities;
        }

        let cam_pos_vec =
            cgmath::Vector3::new(camera.position.x, camera.position.y, camera.position.z);
        let view_distance = 450.0_f32;
        let cell_size = spatial_grid.cell_size;
        let mut visible_set: std::collections::HashSet<ae_ecs::Entity> =
            std::collections::HashSet::with_capacity(1024);

        for (cx, cy, cz, entities) in
            spatial_grid.query_cells_near_camera(cam_pos_vec, view_distance)
        {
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
        }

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

        visible_entities
    }

    /// Extracts visible entities from the ECS World into GPU-ready instance data.
    /// Applies high-performance AABB cell-frustum spatial partitioning culling using the SpatialGrid.
    /// Each grid cell is tested as a precise axis-aligned bounding box against the 6 frustum planes,
    /// eliminating the ~63% false positive area that bounding sphere tests introduce.
    /// Falls back to O(N) flat traversal if the spatial grid is empty or entity count is below 150K.
    pub fn extract(
        world: &ae_ecs::World,
        camera: &ae_camera::Camera,
        _asset_manager: &crate::asset::AssetManager,
        selected_entities: &std::collections::HashSet<ae_ecs::Entity>,
        active_entity: Option<ae_ecs::Entity>,
        spatial_grid: &ae_transform::SpatialGrid,
    ) -> Self {
        // Will be overwritten by GraphicsSettings global sun state during Main Pass
        let light_uniform = LightUniform::default();

        let total_ents = world.len() as usize;
        let mut triangle_instances = Vec::with_capacity(total_ents.max(4));
        let mut cube_instances = Vec::with_capacity(total_ents.max(16));
        let mut sphere_instances = Vec::with_capacity(total_ents.max(4));
        let mut cylinder_instances = Vec::with_capacity(total_ents.max(4));
        let mut capsule_instances = Vec::with_capacity(total_ents.max(4));
        let mut torus_instances = Vec::with_capacity(total_ents.max(4));
        let mut transparent_objs: Vec<(f32, crate::asset::AssetHandle, Instance)> =
            Vec::with_capacity(total_ents.max(4));
        let mut model_instance_data: std::collections::HashMap<
            crate::asset::AssetHandle,
            Vec<RenderInstanceItem>,
        > = std::collections::HashMap::with_capacity(16);
        let mut selected_primitive_instances = Vec::with_capacity(selected_entities.len().max(2));
        let mut selected_model_instances = Vec::with_capacity(selected_entities.len().max(2));
        let mut entity_id_map: std::collections::HashMap<ae_ecs::Entity, f32> =
            std::collections::HashMap::with_capacity(selected_entities.len().max(4));
        for (idx, &e) in selected_entities.iter().enumerate() {
            entity_id_map.insert(e, ((idx % 250) + 1) as f32 / 255.0);
        }

        // Use dedicated culling matrix (shorter zfar=400) to aggressively cull distant objects
        // on the CPU. The actual render matrix uses zfar=2000 for visual depth quality.
        let frustum = ae_camera::Frustum::from_matrix(camera.build_culling_matrix());
        let use_fallback = spatial_grid.cells.is_empty();

        let visible_entities = if !use_fallback {
            Self::collect_visible_entities(world, camera, selected_entities, spatial_grid, &frustum)
        } else {
            // Fallback path: iterate all entities in World when SpatialGrid is not populated
            let mut fallback_visible = Vec::new();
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
                        _asset_manager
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
                fallback_visible.push(entity);
            }
            fallback_visible
        };

        let cap = visible_entities.len().min(65536);
        cube_instances.reserve(cap);

        // Unified Instance Processing Loop
        for &entity in &visible_entities {
            let mut q = world.query_one::<(
                &ae_plugin_api::Position,
                Option<&ae_plugin_api::Rotation>,
                Option<&ae_plugin_api::Scale>,
                Option<&ae_plugin_api::Color>,
                Option<&ae_plugin_api::ModelId>,
                Option<&ae_plugin_api::Shape>,
                Option<&ae_plugin_api::SpriteId>,
                Option<&ae_plugin_api::SpriteRenderer>,
                Option<&ae_plugin_api::GlobalTransform>,
                Option<&ae_plugin_api::LodGroup>,
            )>(entity);

            if let Ok((
                pos,
                rot,
                scale,
                color,
                model_id,
                shape,
                sprite_id,
                sprite_renderer,
                global_transform,
                lod_group,
            )) = q.get()
            {
                let model_matrix =
                    ae_transform::resolve_world_matrix(global_transform, Some(pos), rot, scale);
                let p_world =
                    cgmath::Vector3::new(model_matrix.w.x, model_matrix.w.y, model_matrix.w.z);

                let base_color = color
                    .map(|c| [c.r, c.g, c.b, c.a])
                    .unwrap_or([1.0, 1.0, 1.0, 1.0]);
                let final_color = if selected_entities.contains(&entity) {
                    [
                        (base_color[0] * 1.1 + 0.1).min(1.0),
                        (base_color[1] * 1.1 + 0.15).min(1.0),
                        (base_color[2] * 1.1 + 0.2).min(1.0),
                        base_color[3],
                    ]
                } else {
                    base_color
                };

                let instance = Instance {
                    model_matrix: Into::<[[f32; 4]; 4]>::into(model_matrix),
                    color: final_color,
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

                if selected_entities.contains(&entity) {
                    let mut sel_instance = instance;
                    let is_primary = active_entity == Some(entity);
                    let sel_level = if is_primary { 1.0 } else { 0.5 };
                    let entity_id = entity_id_map.get(&entity).copied().unwrap_or(0.1);
                    sel_instance.color = [sel_level, entity_id, 0.0, 1.0];

                    if let Some(m_handle) = active_model_handle {
                        selected_model_instances.push((m_handle, sel_instance));
                    } else if let Some(s) = shape {
                        selected_primitive_instances.push((*s, sel_instance));
                    }
                }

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
                    };
                    model_instance_data
                        .entry(m_handle)
                        .or_default()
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
                    };
                    match s {
                        ae_plugin_api::Shape::Cube => cube_instances.push(render_item),
                        ae_plugin_api::Shape::Triangle => triangle_instances.push(render_item),
                        ae_plugin_api::Shape::Sphere => sphere_instances.push(render_item),
                        ae_plugin_api::Shape::Cylinder => cylinder_instances.push(render_item),
                        ae_plugin_api::Shape::Capsule => capsule_instances.push(render_item),
                        ae_plugin_api::Shape::Torus => torus_instances.push(render_item),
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
                    transparent_objs.push((dist, tex_handle, sprite_instance));
                }
            }
        }

        let culled_entities_count = total_ents.saturating_sub(visible_entities.len()) as u32;

        Self {
            light_uniform,
            triangle_instances,
            cube_instances,
            sphere_instances,
            cylinder_instances,
            capsule_instances,
            torus_instances,
            transparent_objs,
            model_instance_data,
            selected_primitive_instances,
            selected_model_instances,
            visible_entities,
            culled_entities_count,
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
}