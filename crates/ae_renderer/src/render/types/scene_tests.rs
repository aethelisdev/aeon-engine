// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for ECS [`super::RenderScene`] extraction, culling, scratch reuse, and probe assignment.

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
    let _disabled_ent = world.spawn((
        ae_plugin_api::Position::new(1.5, 1.0, 0.0),
        ae_plugin_api::SpriteRenderer {
            enabled: false,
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
fn test_extract_emissive_nearest_lights_and_reflection_probe_priority() {
    let camera = ae_camera::Camera {
        position: cgmath::Point3::new(0.0, 1.0, -5.0),
        yaw: cgmath::Rad(std::f32::consts::FRAC_PI_2),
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
    // Low-priority outer probe & high-priority inner probe overlapping at origin.
    world.spawn((
        ae_plugin_api::Position::new(0.0, 1.0, 0.0),
        ae_plugin_api::ReflectionProbe {
            extents: [20.0, 20.0, 20.0],
            priority: 1,
            ..Default::default()
        },
    ));
    let inner_probe = world.spawn((
        ae_plugin_api::Position::new(0.0, 1.0, 0.0),
        ae_plugin_api::ReflectionProbe {
            extents: [5.0, 5.0, 5.0],
            priority: 10,
            ..Default::default()
        },
    ));
    world.spawn((
        ae_plugin_api::Position::new(2.0, 1.0, 0.0),
        ae_plugin_api::Shape::Cube,
        ae_plugin_api::Emissive::new([0.2, 0.8, 1.0], 5.0),
    ));
    // Hidden + zero-intensity lights must be ignored cleanly.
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

    let scene = RenderScene::extract(&world, &camera, &assets, &selected, None, &grid);
    assert_eq!(scene.cube_instances.len(), 1);
    assert_eq!(
        scene.cube_instances[0].instance.emissive,
        [1.0, 4.0, 5.0, 1.0]
    );
    assert_eq!(scene.reflection_probes.len(), 2);
    assert_eq!(
        scene.reflection_probes[0].entity_bits,
        inner_probe.to_bits().get()
    );
    assert_eq!(scene.cube_instances[0].probe_id, 1);
    assert_eq!(
        scene.light_uniform.point_light_count,
        MAX_POINT_LIGHTS as u32
    );
    assert_eq!(scene.light_uniform.point_lights[0].position_range[0], 2.0);
    assert_eq!(scene.light_uniform.point_lights[0].color_intensity[3], 1.0);
}

#[test]
fn test_render_scene_deduplicates_pbr_materials_and_sorts_instances_for_hw_instancing() {
    let mut world = ae_ecs::World::new();
    let grid = ae_transform::SpatialGrid::new(128.0);
    let assets = crate::asset::AssetManager::new();
    let mut dummy_handles = AssetStorage::<()>::new();
    let tex_a = dummy_handles.insert(());
    let tex_b = dummy_handles.insert(());
    let selected = std::collections::HashSet::new();
    let camera = ae_camera::Camera {
        position: cgmath::Point3::new(0.0, 2.0, 12.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 16.0 / 9.0,
        fovy: 45.0,
        znear: 0.1,
        zfar: 1000.0,
        mode: ae_camera::ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
    };
    let mat_a = ae_plugin_api::PbrMaterial {
        base_color: [0.9, 0.2, 0.4, 1.0],
        metallic: 0.2,
        roughness: 0.35,
        ..Default::default()
    };
    let mat_b = ae_plugin_api::PbrMaterial {
        base_color: [0.1, 0.7, 0.9, 1.0],
        metallic: 0.8,
        roughness: 0.15,
        ..Default::default()
    };

    // Interleave untextured Mat A / Mat B across 40 spheres: palette indexing keeps them in
    // 1 coalesced GPU draw batch without CPU sorting.
    for i in 0..40_u32 {
        world.spawn((
            ae_plugin_api::Position::new((i % 8) as f32 - 3.5, 0.0, (i / 8) as f32 - 2.0),
            ae_plugin_api::Shape::Sphere,
            if i % 2 == 0 { mat_a } else { mat_b },
        ));
    }

    let scene = RenderScene::extract(&world, &camera, &assets, &selected, None, &grid);
    assert_eq!(scene.sphere_instances.len(), 40);
    assert_eq!(
        scene.material_overrides.len(),
        2,
        "Identical PbrMaterial components must deduplicate to 2 overrides for GPU instancing"
    );

    let batch_runs = scene
        .sphere_instances
        .windows(2)
        .filter(|w| {
            !crate::render::engine::frame::forward_types::PrimitiveBatchSpec::from_item(
                &w[0],
                &scene.material_overrides,
            )
            .same_draw_batch(&w[1], &scene.material_overrides, true)
        })
        .count()
        + 1;
    assert_eq!(
        batch_runs, 1,
        "Untextured multi-material spheres must coalesce into 1 GPU palette draw batch"
    );

    // Textured overrides require distinct @group(3) bindings and must still sort into 2 runs.
    let mut textured_world = ae_ecs::World::new();
    let tex_mat_a = ae_plugin_api::PbrMaterial {
        albedo_texture: Some(tex_a),
        ..mat_a
    };
    let tex_mat_b = ae_plugin_api::PbrMaterial {
        albedo_texture: Some(tex_b),
        ..mat_b
    };
    for i in 0..40_u32 {
        textured_world.spawn((
            ae_plugin_api::Position::new((i % 8) as f32 - 3.5, 0.0, (i / 8) as f32 - 2.0),
            ae_plugin_api::Shape::Sphere,
            if i % 2 == 0 { tex_mat_a } else { tex_mat_b },
        ));
    }
    let tex_scene = RenderScene::extract(&textured_world, &camera, &assets, &selected, None, &grid);
    let tex_runs = tex_scene
        .sphere_instances
        .windows(2)
        .filter(|w| {
            !crate::render::engine::frame::forward_types::PrimitiveBatchSpec::from_item(
                &w[0],
                &tex_scene.material_overrides,
            )
            .same_draw_batch(&w[1], &tex_scene.material_overrides, true)
        })
        .count()
        + 1;
    assert_eq!(tex_runs, 2);
}

#[test]
fn test_render_scene_spatial_grid_uses_always_visible_cache_and_excludes_hidden() {
    let mut world = ae_ecs::World::new();
    let near_cube = world.spawn((
        ae_plugin_api::Position::new(0.0, 1.0, 0.0),
        ae_plugin_api::Shape::Cube,
    ));
    // Outside 450m view_distance, regular cube is culled, while always-visible ground & player stay.
    let far_culled_cube = world.spawn((
        ae_plugin_api::Position::new(0.0, 1.0, -900.0),
        ae_plugin_api::Shape::Cube,
    ));
    let far_ground = world.spawn((
        ae_plugin_api::Name("Ground_Far".to_string()),
        ae_plugin_api::Position::new(0.0, -1.0, -900.0),
        ae_plugin_api::Shape::Cube,
    ));
    let far_player = world.spawn((
        ae_plugin_api::PlayerTag,
        ae_plugin_api::Position::new(0.0, 1.0, -900.0),
        ae_plugin_api::Shape::Capsule,
    ));
    let hidden_ground = world.spawn((
        ae_plugin_api::Name("HiddenFloor".to_string()),
        ae_plugin_api::Position::new(0.0, -1.0, 0.0),
        ae_plugin_api::Shape::Cube,
        ae_plugin_api::Hidden,
    ));

    let mut grid = ae_transform::SpatialGrid::new(64.0);
    grid.sync_with_physics_active(&world, false);

    let camera = ae_camera::Camera {
        position: cgmath::Point3::new(0.0, 2.0, 12.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 16.0 / 9.0,
        fovy: 45.0,
        znear: 0.1,
        zfar: 1000.0,
        mode: ae_camera::ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
    };
    let assets = crate::asset::AssetManager::new();
    let mut selected = std::collections::HashSet::new();
    // Selecting a Hidden entity must still exclude it from visible_entities.
    selected.insert(hidden_ground);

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

    assert!(scene.visible_entities.contains(&near_cube));
    assert!(scene.visible_entities.contains(&far_ground));
    assert!(scene.visible_entities.contains(&far_player));
    assert!(!scene.visible_entities.contains(&far_culled_cube));
    assert!(!scene.visible_entities.contains(&hidden_ground));
    assert_eq!(scene.cube_instances.len(), 2);
    assert_eq!(scene.capsule_instances.len(), 1);
}

#[test]
fn test_parallel_archetype_and_sparse_spatial_extraction_handles_materials_and_nan_faults() {
    let mut world = ae_ecs::World::new();
    let mat_a = ae_plugin_api::PbrMaterial {
        base_color: [0.8, 0.1, 0.2, 1.0],
        roughness: 0.25,
        ..Default::default()
    };
    let mat_b = ae_plugin_api::PbrMaterial {
        base_color: [0.1, 0.8, 0.3, 1.0],
        metallic: 0.9,
        ..Default::default()
    };

    // 2,500 visible in-frustum cubes spanning multiple QueryBatches (> 2048) & mixed PbrMaterials.
    for i in 0..2500_u32 {
        let pos = ae_plugin_api::Position::new(
            (i % 50) as f32 * 0.4 - 10.0,
            0.0,
            -((i / 50) as f32 * 0.4),
        );
        match i % 3 {
            0 => world.spawn((pos, ae_plugin_api::Shape::Cube, mat_a)),
            1 => world.spawn((pos, ae_plugin_api::Shape::Cube, mat_b)),
            _ => world.spawn((pos, ae_plugin_api::Shape::Cube)),
        };
    }

    // 3,500 far cubes beyond both view_distance (450m) and culling zfar (400m) -> sparse ratio < 0.5.
    for i in 0..3500_u32 {
        world.spawn((
            ae_plugin_api::Position::new((i % 70) as f32, 0.0, -900.0 - (i / 70) as f32),
            ae_plugin_api::Shape::Cube,
        ));
    }

    // Negative / fault-injection entities: Hidden entities + NaN/Infinity positions must not leak.
    for _ in 0..16 {
        world.spawn((
            ae_plugin_api::Position::new(0.0, 0.0, -5.0),
            ae_plugin_api::Shape::Cube,
            ae_plugin_api::Hidden,
        ));
    }
    world.spawn((
        ae_plugin_api::Position::new(f32::NAN, 0.0, -5.0),
        ae_plugin_api::Shape::Cube,
    ));
    world.spawn((
        ae_plugin_api::Position::new(0.0, f32::INFINITY, -5.0),
        ae_plugin_api::Shape::Cube,
    ));

    let camera = ae_camera::Camera {
        position: cgmath::Point3::new(0.0, 2.0, 12.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 16.0 / 9.0,
        fovy: 60.0,
        znear: 0.1,
        zfar: 1000.0,
        mode: ae_camera::ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, -10.0),
    };
    let assets = crate::asset::AssetManager::new();
    let selected = std::collections::HashSet::new();
    let mut scene = RenderScene::default();
    let mut scratch = RenderSceneScratch::default();

    // 1. Dense / Unindexed Parallel QueryBatch Path (empty SpatialGrid).
    let empty_grid = ae_transform::SpatialGrid::new(64.0);
    scene.extract_into_with_scratch(
        &RenderSceneExtractParams {
            world: &world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &empty_grid,
        },
        &mut scratch,
    );
    assert_eq!(scene.cube_instances.len(), 2500);
    assert_eq!(scene.material_overrides.len(), 2);
    assert!(
        scene
            .cube_instances
            .iter()
            .all(|it| it.world_position.iter().all(|c| c.is_finite()))
    );
    let runs = scene
        .cube_instances
        .windows(2)
        .filter(|w| {
            !crate::render::engine::frame::forward_types::PrimitiveBatchSpec::from_item(
                &w[0],
                &scene.material_overrides,
            )
            .same_draw_batch(&w[1], &scene.material_overrides, true)
        })
        .count()
        + 1;
    assert_eq!(runs, 1);
    assert_eq!(scratch.sorted_buckets_count(), 0);

    // 2. Sparse SpatialGrid Parallel Extraction Path (<50% candidates near camera).
    let mut synced_grid = ae_transform::SpatialGrid::new(64.0);
    synced_grid.sync_with_physics_active(&world, false);
    scene.extract_into_with_scratch(
        &RenderSceneExtractParams {
            world: &world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &synced_grid,
        },
        &mut scratch,
    );
    assert_eq!(scene.cube_instances.len(), 2500);
    assert_eq!(scene.material_overrides.len(), 2);
}

#[test]
fn test_multi_archetype_contiguous_buckets_skip_sort_while_interleaved_sorts() {
    let mut handles = AssetStorage::<()>::new();
    let tex_ground = handles.insert(());
    let assets = crate::asset::AssetManager::new();
    let selected = std::collections::HashSet::new();
    let grid = ae_transform::SpatialGrid::new(128.0);
    let camera = ae_camera::Camera {
        position: cgmath::Point3::new(0.0, 2.0, 14.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 16.0 / 9.0,
        fovy: 45.0,
        znear: 0.1,
        zfar: 1000.0,
        mode: ae_camera::ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
    };

    // 1. Multi-archetype scene: 1200 textured ground cubes (key with texture > None) spawned before
    // 1200 plain cubes (default key), forming descending contiguous runs across archetypes.
    let mut contiguous_world = ae_ecs::World::new();
    for i in 0..1200_u32 {
        contiguous_world.spawn((
            ae_plugin_api::Position::new(
                (i % 30) as f32 * 0.4 - 6.0,
                -1.0,
                -((i / 30) as f32) * 0.4,
            ),
            ae_plugin_api::Shape::Cube,
            ae_plugin_api::SpriteId(tex_ground),
        ));
    }
    for i in 0..1200_u32 {
        contiguous_world.spawn((
            ae_plugin_api::Position::new(
                (i % 30) as f32 * 0.4 - 6.0,
                0.5,
                -((i / 30) as f32) * 0.4,
            ),
            ae_plugin_api::Shape::Cube,
        ));
    }

    let mut scene = RenderScene::default();
    let mut scratch = RenderSceneScratch::default();
    scene.extract_into_with_scratch(
        &RenderSceneExtractParams {
            world: &contiguous_world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
        },
        &mut scratch,
    );
    assert_eq!(scene.cube_instances.len(), 2400);
    assert_eq!(
        scratch.sorted_buckets_count(),
        0,
        "Contiguous multi-archetype runs must skip sorting in O(1)"
    );
    assert!(scratch.skipped_sort_buckets_count() >= 1);

    // 2. Interleaved heterogeneous entities in the same archetype must still sort cleanly into 2 runs.
    let mut interleaved_world = ae_ecs::World::new();
    let mat_a = ae_plugin_api::PbrMaterial {
        base_color: [0.9, 0.2, 0.1, 1.0],
        ..Default::default()
    };
    let mat_b = ae_plugin_api::PbrMaterial {
        base_color: [0.1, 0.3, 0.9, 1.0],
        ..Default::default()
    };
    for i in 0..64_u32 {
        interleaved_world.spawn((
            ae_plugin_api::Position::new((i % 8) as f32 - 3.5, 0.0, -((i / 8) as f32)),
            ae_plugin_api::Shape::Cube,
            if i % 2 == 0 { mat_a } else { mat_b },
        ));
    }
    // Negative boundary: NaN position in the same archetype must be safely ignored.
    interleaved_world.spawn((
        ae_plugin_api::Position::new(f32::NAN, 0.0, 0.0),
        ae_plugin_api::Shape::Cube,
        mat_a,
    ));

    scene.extract_into_with_scratch(
        &RenderSceneExtractParams {
            world: &interleaved_world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
        },
        &mut scratch,
    );
    assert_eq!(scene.cube_instances.len(), 64);
    assert_eq!(
        scratch.sorted_buckets_count(),
        0,
        "Interleaved untextured multi-material primitives must skip CPU sorting via GPU material palette"
    );
    let coalesced_runs = scene
        .cube_instances
        .windows(2)
        .filter(|w| {
            !crate::render::engine::frame::forward_types::PrimitiveBatchSpec::from_item(
                &w[0],
                &scene.material_overrides,
            )
            .same_draw_batch(&w[1], &scene.material_overrides, true)
        })
        .count()
        + 1;
    assert_eq!(coalesced_runs, 1);

    // 3. Interleaved custom-textured materials still trigger CPU sort cleanly into 2 @group(3) runs.
    let mut tex_interleaved_world = ae_ecs::World::new();
    let tex_mat_a = ae_plugin_api::PbrMaterial {
        albedo_texture: Some(handles.insert(())),
        ..mat_a
    };
    let tex_mat_b = ae_plugin_api::PbrMaterial {
        albedo_texture: Some(handles.insert(())),
        ..mat_b
    };
    for i in 0..64_u32 {
        tex_interleaved_world.spawn((
            ae_plugin_api::Position::new((i % 8) as f32 - 3.5, 0.0, -((i / 8) as f32)),
            ae_plugin_api::Shape::Cube,
            if i % 2 == 0 { tex_mat_a } else { tex_mat_b },
        ));
    }
    scene.extract_into_with_scratch(
        &RenderSceneExtractParams {
            world: &tex_interleaved_world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
        },
        &mut scratch,
    );
    assert_eq!(scene.cube_instances.len(), 64);
    assert_eq!(scratch.sorted_buckets_count(), 1);
    let runs = scene
        .cube_instances
        .windows(2)
        .filter(|w| w[0].material_id != w[1].material_id || w[0].texture != w[1].texture)
        .count()
        + 1;
    assert_eq!(runs, 2);
}

#[test]
fn test_extract_non_indirect_skips_indirect_preserves_outlines_lights_and_probes() {
    let mut handles: slotmap::SlotMap<crate::asset::AssetHandle, ()> = slotmap::SlotMap::default();
    let sprite_tex = handles.insert(());
    let mut world = ae_ecs::World::new();
    for i in 0..64_u32 {
        world.spawn((
            ae_plugin_api::Position::new((i % 8) as f32 - 3.5, 0.0, -5.0 - (i / 8) as f32),
            ae_plugin_api::Shape::Cube,
        ));
    }
    let selected_indirect = world.spawn((
        ae_plugin_api::Position::new(0.0, 2.0, -6.0),
        ae_plugin_api::Shape::Cube,
    ));
    let hidden_selected_indirect = world.spawn((
        ae_plugin_api::Position::new(0.0, 3.0, -6.0),
        ae_plugin_api::Shape::Cube,
        ae_plugin_api::Hidden,
    ));
    let mirrored_double_selected = world.spawn((
        ae_plugin_api::Position::new(1.5, 1.0, -6.0),
        ae_plugin_api::Scale::new(-1.0, 1.0, 1.0),
        ae_plugin_api::Shape::Cube,
        ae_plugin_api::PbrMaterial {
            double_sided: true,
            ..ae_plugin_api::PbrMaterial::default()
        },
    ));
    let culled_mirrored = world.spawn((
        ae_plugin_api::Position::new(0.0, 0.0, 500.0),
        ae_plugin_api::Scale::new(-1.0, 1.0, 1.0),
        ae_plugin_api::Shape::Cube,
    ));
    let sprite_ent = world.spawn((
        ae_plugin_api::Position::new(-1.5, 1.0, -6.0),
        ae_plugin_api::SpriteId(sprite_tex),
    ));
    world.spawn((
        ae_plugin_api::Position::new(2.0, 4.0, -4.0),
        ae_light::Light {
            color: [1.0, 0.8, 0.6],
            intensity: 3.0,
            range: 20.0,
            ..Default::default()
        },
    ));
    let probe_ent = world.spawn((
        ae_plugin_api::Position::new(0.0, 1.0, -6.0),
        ae_plugin_api::ReflectionProbe::default(),
    ));

    let assets = crate::asset::AssetManager::new();
    let grid = ae_transform::SpatialGrid::new(128.0);
    let camera = ae_camera::Camera {
        position: cgmath::Point3::new(0.0, 0.0, 5.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 16.0 / 9.0,
        fovy: 45.0,
        znear: 0.1,
        zfar: 1000.0,
        mode: ae_camera::ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
    };
    let mut selected = std::collections::HashSet::new();
    selected.insert(selected_indirect);
    selected.insert(hidden_selected_indirect);
    selected.insert(mirrored_double_selected);

    let non_indirect_entities = [mirrored_double_selected, culled_mirrored, sprite_ent];
    let cached_probes = [super::ExtractedReflectionProbe {
        entity_bits: probe_ent.to_bits().get(),
        center: [0.0, 1.0, -6.0],
        probe: ae_plugin_api::ReflectionProbe::default(),
    }];

    let mut scene = RenderScene::default();
    let mut scratch = RenderSceneScratch::default();
    scene.extract_non_indirect_with_scratch(
        &RenderSceneExtractParams {
            world: &world,
            camera: &camera,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: Some(selected_indirect),
            spatial_grid: &grid,
        },
        &non_indirect_entities,
        &cached_probes,
        &mut scratch,
    );

    assert_eq!(scene.cube_instances.len(), 1);
    assert!(scene.cube_instances[0].is_mirrored);
    assert_eq!(scene.transparent_objs.len(), 1);
    assert_eq!(scene.selected_primitive_instances.len(), 2);
    assert_eq!(scene.light_uniform.point_light_count, 1);
    assert_eq!(scene.reflection_probes.len(), 1);
    assert_eq!(scene.culled_entities_count, 1);
    assert!(!scene.visible_entities.contains(&hidden_selected_indirect));
}
