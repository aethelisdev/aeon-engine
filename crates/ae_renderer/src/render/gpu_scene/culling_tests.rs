// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    CullFrameUniform, CullFrustum, DrawIndexedIndirectCmd, DrawIndirectCmd, GpuSceneSyncParams,
    GpuSceneTracker, MAX_CULL_SHADOW_CASCADES, MeshCullPlanOutput, MeshCullPlanParams,
    MeshCullRoute, NUM_PRIMITIVE_CULL_ROUTES, build_mesh_cull_plan, cpu_is_sphere_in_frustum,
    cpu_is_sphere_visible_in_prev_hiz, cpu_project_sphere_hiz_bounds,
};
use crate::asset::{AssetHandle, AssetManager};
use crate::render::gpu_scene::types::GpuSceneDeltaBatch;
use ae_camera::{Camera, Frustum, ProjectionMode};
use ae_ecs::World;
use ae_plugin_api::{Hidden, ModelId, Position, Shape, TransformDirty, VisualDirty};
use ae_transform::SpatialGrid;
use std::collections::HashSet;

fn test_camera() -> Camera {
    Camera {
        position: cgmath::Point3::new(0.0, 0.0, 0.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 16.0 / 9.0,
        fovy: 60.0,
        znear: 0.5,
        zfar: 100.0,
        mode: ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, -10.0),
    }
}

#[test]
fn test_gpu_culling_abi_sizes_and_wgsl_contracts() {
    assert_eq!(std::mem::size_of::<CullFrustum>(), 96);
    assert_eq!(std::mem::size_of::<CullFrameUniform>(), 592);
    assert_eq!(std::mem::size_of::<CullFrameUniform>() % 16, 0);
    assert_eq!(std::mem::size_of::<MeshCullRoute>(), 16);
    assert_eq!(
        std::mem::size_of::<DrawIndirectCmd>(),
        std::mem::size_of::<wgpu::util::DrawIndirectArgs>()
    );
    assert_eq!(
        std::mem::size_of::<DrawIndexedIndirectCmd>(),
        std::mem::size_of::<wgpu::util::DrawIndexedIndirectArgs>()
    );

    let culling_src = include_str!("../../shaders/gpu_culling.wgsl");
    let hiz_copy_src = include_str!("../../shaders/gpu_hiz_max_copy.wgsl");
    let hiz_down_src = include_str!("../../shaders/gpu_hiz_max.wgsl");

    for (name, src) in [
        ("gpu_culling.wgsl", culling_src),
        ("gpu_hiz_max_copy.wgsl", hiz_copy_src),
        ("gpu_hiz_max.wgsl", hiz_down_src),
    ] {
        assert!(
            src.starts_with("// SPDX-License-Identifier: MPL-2.0"),
            "{name} missing SPDX header"
        );
        assert!(src.lines().count() <= 800, "{name} exceeded 800 lines");
    }

    for entry in [
        "fn cs_reset_cull_args(",
        "fn cs_cull_main(",
        "fn cs_cull_shadow_0(",
        "fn cs_cull_shadow_1(",
        "fn cs_cull_shadow_2(",
        "fn cs_cull_shadow_3(",
    ] {
        assert!(
            culling_src.contains(entry),
            "gpu_culling.wgsl missing entry {entry}"
        );
    }
    assert!(hiz_copy_src.contains("fn cs_hiz_max_copy("));
    assert!(hiz_down_src.contains("fn cs_hiz_max_downsample("));
}

#[test]
fn test_cpu_frustum_culling_handles_visible_culled_tangent_and_nan_inputs() {
    let cam = test_camera();
    let frustum = CullFrustum {
        planes: Frustum::from_matrix(cam.build_view_projection_matrix()).to_array(),
    };

    // Visible directly in front of camera inside [0.5, 100.0].
    assert!(cpu_is_sphere_in_frustum(&frustum, [0.0, 0.0, -15.0, 1.0]));
    // Behind camera eye.
    assert!(!cpu_is_sphere_in_frustum(&frustum, [0.0, 0.0, 5.0, 1.0]));
    // Past far clip plane (z = -100 - radius 1.0 -> -102 is completely outside).
    assert!(!cpu_is_sphere_in_frustum(&frustum, [0.0, 0.0, -103.0, 1.0]));
    // Far to the right outside 60 deg FOV at distance 10.
    assert!(!cpu_is_sphere_in_frustum(&frustum, [30.0, 0.0, -10.0, 0.5]));
    // Tangent to near plane from outside (z = -0.5 + 1.0 = +0.5 touches z = -0.5).
    assert!(cpu_is_sphere_in_frustum(&frustum, [0.0, 0.0, 0.4, 1.0]));

    // Negative / malformed inputs must reject or clamp safely without panics.
    assert!(!cpu_is_sphere_in_frustum(
        &frustum,
        [f32::NAN, 0.0, -10.0, 1.0]
    ));
    assert!(!cpu_is_sphere_in_frustum(
        &frustum,
        [20.0, 0.0, -10.0, -5.0]
    ));
    assert!(cpu_is_sphere_in_frustum(
        &frustum,
        [0.0, 0.0, -10.0, f32::NAN]
    ));
}

#[test]
fn test_prev_frame_hiz_projection_and_occlusion_guards_edge_cases() {
    let cam = test_camera();
    let vp: [[f32; 4]; 4] = cam.build_view_projection_matrix().into();

    // Small object far away (-50) occluded by an occluder wall at depth 0.5 (closer to camera).
    let far_proj = cpu_project_sphere_hiz_bounds(&vp, [0.0, 0.0, -50.0, 0.5], 1280, 720, 11)
        .expect("In-view far sphere should yield valid Hi-Z bounds");
    assert!(far_proj.min_z > 0.9 && far_proj.min_z < 1.0);
    assert!(far_proj.uv_min[0] >= 0.4 && far_proj.uv_max[0] <= 0.6);
    assert!(!cpu_is_sphere_visible_in_prev_hiz(Some(far_proj), 0.50));

    // Closer object than occluder stays visible cleanly.
    let near_proj = cpu_project_sphere_hiz_bounds(&vp, [0.0, 0.0, -2.0, 0.25], 1280, 720, 11)
        .expect("In-view near sphere should yield valid Hi-Z bounds");
    assert!(near_proj.min_z < 0.9);
    assert!(cpu_is_sphere_visible_in_prev_hiz(Some(near_proj), 0.95));

    // Near-plane crossing, behind camera, off-screen edges, and 0x0 Hi-Z must fall back to visible.
    assert!(cpu_project_sphere_hiz_bounds(&vp, [0.0, 0.0, -0.3, 1.0], 1280, 720, 11).is_none());
    assert!(cpu_project_sphere_hiz_bounds(&vp, [0.0, 0.0, 10.0, 1.0], 1280, 720, 11).is_none());
    assert!(cpu_project_sphere_hiz_bounds(&vp, [15.0, 0.0, -10.0, 2.0], 1280, 720, 11).is_none());
    assert!(cpu_project_sphere_hiz_bounds(&vp, [0.0, 0.0, -10.0, 1.0], 0, 0, 1).is_none());
    assert!(cpu_is_sphere_visible_in_prev_hiz(None, 0.0));
    assert!(cpu_is_sphere_visible_in_prev_hiz(Some(far_proj), f32::NAN));
}

#[test]
fn test_gpu_scene_tracker_maintains_exact_mesh_counts_and_disjoint_cull_plan() {
    let mut world = World::new();
    let mut assets = AssetManager::new();
    let mut sm = slotmap::SlotMap::<AssetHandle, ()>::with_key();
    let _dummy_key = sm.insert(());
    let model_a = AssetHandle::default();
    let _ = &mut assets;

    let mut grid = SpatialGrid::new(128.0);
    let selected = HashSet::new();
    let mut tracker = GpuSceneTracker::default();
    let mut delta = GpuSceneDeltaBatch::default();

    let c0 = world.spawn((Position::new(0.0, 0.0, -10.0), Shape::Cube));
    let _c1 = world.spawn((Position::new(2.0, 0.0, -10.0), Shape::Cube));
    let s0 = world.spawn((Position::new(-2.0, 0.0, -10.0), Shape::Sphere));
    let _m0 = world.spawn((Position::new(4.0, 0.0, -10.0), ModelId(model_a)));
    grid.sync_with_physics_active(&world, false);

    tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );

    assert_eq!(*tracker.primitive_mesh_counts(), [0, 2, 1, 0, 0, 0]);
    assert_eq!(tracker.model_mesh_counts(), &[1]);
    assert_eq!(tracker.model_handles(), &[model_a]);

    // Morph cube `c0` -> Sphere via VisualDirty and hide `s0` cleanly.
    assert!(
        world
            .mutate::<Shape, _>(c0, |sh| *sh = Shape::Sphere)
            .is_ok()
    );
    let _ = world.insert_one(c0, VisualDirty);
    let _ = world.insert_one(s0, Hidden);
    tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );

    // Expect 1 Cube, 1 Sphere (`c0` replaced `s0`), 1 Model.
    assert_eq!(*tracker.primitive_mesh_counts(), [0, 1, 1, 0, 0, 0]);
    assert_eq!(tracker.model_mesh_counts(), &[1]);

    // Clear dirty markers cleanly without drifting counts.
    let _ = world.remove_one::<TransformDirty>(c0);
    let _ = world.remove_one::<VisualDirty>(c0);
    tracker.acknowledge_marker_cleanup(world.structural_revision());

    let mut routes = Vec::new();
    let mut prim_cmds = Vec::new();
    let mut model_cmds = Vec::new();
    let (stride, prim_routes, model_routes) = build_mesh_cull_plan(
        &MeshCullPlanParams {
            primitive_vertex_counts: [3, 36, 120, 96, 120, 96],
            primitive_counts: *tracker.primitive_mesh_counts(),
            model_counts: tracker.model_mesh_counts(),
            model_index_counts: &[240],
            cascade_count: MAX_CULL_SHADOW_CASCADES,
        },
        MeshCullPlanOutput {
            routes: &mut routes,
            prim_cmds: &mut prim_cmds,
            model_cmds: &mut model_cmds,
        },
    );

    assert_eq!(stride, 3);
    assert_eq!(prim_routes, NUM_PRIMITIVE_CULL_ROUTES as u32);
    assert_eq!(model_routes, 1);
    assert_eq!(routes.len(), NUM_PRIMITIVE_CULL_ROUTES + 1);
    assert_eq!(prim_cmds.len(), 5 * NUM_PRIMITIVE_CULL_ROUTES);
    assert_eq!(model_cmds.len(), 5);

    // Main pass cube (route 1 -> offset 0, max 1), sphere (route 2 -> offset 1, max 1), model (offset 2, max 1).
    assert_eq!(prim_cmds[1].vertex_count, 36);
    assert_eq!(prim_cmds[1].first_instance, 0);
    assert_eq!(prim_cmds[2].first_instance, 1);
    assert_eq!(model_cmds[0].index_count, 240);
    assert_eq!(model_cmds[0].first_instance, 2);
    // Shadow cascade 3 (pass 4) starts at offset 4 * stride (= 12).
    assert_eq!(
        prim_cmds[4 * NUM_PRIMITIVE_CULL_ROUTES + 1].first_instance,
        12
    );
    assert_eq!(model_cmds[4].first_instance, 14);

    // Empty scene edge case produces stride 1 and 1 dummy model command.
    let (empty_stride, _, _) = build_mesh_cull_plan(
        &MeshCullPlanParams {
            primitive_vertex_counts: [3, 36, 120, 96, 120, 96],
            primitive_counts: [0; NUM_PRIMITIVE_CULL_ROUTES],
            model_counts: &[],
            model_index_counts: &[],
            cascade_count: 0,
        },
        MeshCullPlanOutput {
            routes: &mut routes,
            prim_cmds: &mut prim_cmds,
            model_cmds: &mut model_cmds,
        },
    );
    assert_eq!(empty_stride, 1);
    assert_eq!(model_cmds.len(), 1);
}

#[test]
fn test_gpu_scene_tracker_tracks_indirect_eligibility_and_canonical_materials() {
    use ae_plugin_api::{PbrMaterial, Scale};

    let cull_wgsl = include_str!("../../shaders/gpu_culling.wgsl");
    assert!(cull_wgsl.contains(&format!(
        "const GPU_FLAG_INDIRECT_ELIGIBLE: u32 = {}u;",
        super::GPU_FLAG_INDIRECT_ELIGIBLE
    )));

    let mut world = World::new();
    let assets = AssetManager::new();
    let mut grid = SpatialGrid::new(128.0);
    let selected = HashSet::new();
    let mut tracker = GpuSceneTracker::default();
    let mut delta = GpuSceneDeltaBatch::default();

    let red = PbrMaterial::metallic([1.0, 0.0, 0.0], 0.0, 0.4);
    let double_blue = PbrMaterial {
        double_sided: true,
        ..PbrMaterial::metallic([0.0, 0.0, 1.0], 0.0, 0.4)
    };
    let e_indirect = world.spawn((Position::new(0.0, 0.0, -5.0), Shape::Cube, red));
    let _e_mirrored = world.spawn((
        Position::new(2.0, 0.0, -5.0),
        Scale::new(-1.0, 1.0, 1.0),
        Shape::Cube,
        red,
    ));
    let _e_double = world.spawn((Position::new(4.0, 0.0, -5.0), Shape::Cube, double_blue));
    let _e_unloaded_model = world.spawn((
        Position::new(6.0, 0.0, -5.0),
        ModelId(AssetHandle::default()),
    ));
    grid.sync_with_physics_active(&world, false);

    tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );

    assert_eq!(*tracker.primitive_mesh_counts(), [0, 3, 0, 0, 0, 0]);
    assert_eq!(*tracker.indirect_primitive_counts(), [0, 1, 0, 0, 0, 0]);
    assert_eq!(tracker.indirect_model_counts(), &[0]);
    assert_eq!(tracker.indirect_eligible_total(), 1);
    assert!(tracker.lookup_material_id(&red) > 0);
    assert_eq!(
        tracker.lookup_material_id(&PbrMaterial::metallic([0.5, 0.5, 0.5], 0.1, 0.9)),
        0
    );

    // Flip `e_indirect` mirrored via Scale -> must drop indirect count cleanly to 0.
    let _ = world.insert_one(e_indirect, Scale::new(-1.0, 1.0, 1.0));
    let _ = world.insert_one(e_indirect, TransformDirty);
    tracker.sync_from_world(
        &GpuSceneSyncParams {
            world: &world,
            asset_manager: &assets,
            selected_entities: &selected,
            active_entity: None,
            spatial_grid: &grid,
            extra_dirty_entities: &[],
        },
        &mut delta,
    );

    assert_eq!(*tracker.primitive_mesh_counts(), [0, 3, 0, 0, 0, 0]);
    assert_eq!(*tracker.indirect_primitive_counts(), [0, 0, 0, 0, 0, 0]);
    assert_eq!(tracker.indirect_eligible_total(), 0);
}