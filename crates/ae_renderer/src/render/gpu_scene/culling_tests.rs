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
fn test_compute_2d_dispatch_dims_and_scaled_capacity_handle_10m_plus() {
    use super::culling_math::{
        MAX_COMPUTE_WORKGROUPS_PER_DIM, compute_2d_dispatch_dims, compute_scaled_buffer_capacity,
    };

    // Exact 65535 * 64 boundary fits inside 1D row.
    assert_eq!(
        compute_2d_dispatch_dims(65_535 * 64, 64, MAX_COMPUTE_WORKGROUPS_PER_DIM),
        (65_535, 1)
    );
    // Crossing 4,194,240 spills safely to 2D Y axis without exceeding 65535.
    assert_eq!(
        compute_2d_dispatch_dims(65_535 * 64 + 1, 64, MAX_COMPUTE_WORKGROUPS_PER_DIM),
        (65_535, 2)
    );
    // Exact 10,000,004 crash case (`div_ceil(64) = 156_251`) maps to (65535, 3).
    let (gx, gy) = compute_2d_dispatch_dims(10_000_004, 64, MAX_COMPUTE_WORKGROUPS_PER_DIM);
    assert_eq!((gx, gy), (65_535, 3));
    assert!(u64::from(gx) * u64::from(gy) * 64 >= 10_000_004);

    // Negative / degenerate inputs never zero-divide or exceed bounds.
    assert_eq!(compute_2d_dispatch_dims(0, 0, 0), (1, 1));

    // Large capacity avoids power-of-two jump (10M -> 12.51M instead of 16.77M) and clamps to device limit.
    let cap_10m = compute_scaled_buffer_capacity(10_000_004, 256, 20_000_000);
    assert_eq!(cap_10m, 12_517_376);
    assert_eq!(
        compute_scaled_buffer_capacity(10_000_004, 256, 8_000_000),
        8_000_000
    );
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
    let e_mirrored = world.spawn((
        Position::new(2.0, 0.0, -5.0),
        Scale::new(-1.0, 1.0, 1.0),
        Shape::Cube,
        red,
    ));
    let e_double = world.spawn((Position::new(4.0, 0.0, -5.0), Shape::Cube, double_blue));
    let e_unloaded_model = world.spawn((
        Position::new(6.0, 0.0, -5.0),
        ModelId(AssetHandle::default()),
    ));
    let e_lod = world.spawn((
        Position::new(8.0, 0.0, -5.0),
        ae_plugin_api::LodGroup {
            lod_0: AssetHandle::default(),
            lod_1: None,
            lod_2: None,
            threshold_1: 15.0,
            threshold_2: 40.0,
        },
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
    assert_eq!(tracker.non_indirect_entities().len(), 4);
    assert!(!tracker.non_indirect_entities().contains(&e_indirect));
    assert!(tracker.non_indirect_entities().contains(&e_mirrored));
    assert!(tracker.non_indirect_entities().contains(&e_double));
    assert!(tracker.non_indirect_entities().contains(&e_unloaded_model));
    assert!(tracker.non_indirect_entities().contains(&e_lod));
    assert!(tracker.lookup_material_id(&red) > 0);
    assert_eq!(
        tracker.lookup_material_id(&PbrMaterial::metallic([0.5, 0.5, 0.5], 0.1, 0.9)),
        0
    );

    // Flip `e_indirect` mirrored via Scale -> must drop indirect count cleanly to 0 and track it as non-indirect.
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
    assert_eq!(tracker.non_indirect_entities().len(), 5);
    assert!(tracker.non_indirect_entities().contains(&e_indirect));

    // Restore positive scale on `e_indirect` and hide/despawn `e_double` -> must remove both from non_indirect_entities cleanly.
    let _ = world.insert_one(e_indirect, Scale::new(1.0, 1.0, 1.0));
    let _ = world.insert_one(e_indirect, TransformDirty);
    let _ = world.insert_one(e_double, ae_plugin_api::Hidden);
    let _ = world.despawn(e_mirrored);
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
    assert_eq!(tracker.indirect_eligible_total(), 1);
    assert_eq!(tracker.non_indirect_entities().len(), 2);
    assert!(!tracker.non_indirect_entities().contains(&e_indirect));
    assert!(!tracker.non_indirect_entities().contains(&e_double));
    assert!(!tracker.non_indirect_entities().contains(&e_mirrored));
    assert!(tracker.non_indirect_entities().contains(&e_unloaded_model));
    assert!(tracker.non_indirect_entities().contains(&e_lod));
}

#[test]
fn test_real_gpu_indirect_shaders_and_pipelines_validate() {
    for (name, src) in [
        (
            "gpu_culling.wgsl",
            include_str!("../../shaders/gpu_culling.wgsl"),
        ),
        (
            "pbr_bindings.wgsl",
            include_str!("../../../../ae_pbr/src/shaders/pbr_bindings.wgsl"),
        ),
        (
            "prepass.wgsl",
            include_str!("../../../../ae_pbr/src/shaders/prepass.wgsl"),
        ),
        (
            "shadow.wgsl",
            include_str!("../../../../ae_pbr/src/shaders/shadow.wgsl"),
        ),
        (
            "shadow_indirect.wgsl",
            include_str!("../../../../ae_pbr/src/shaders/shadow_indirect.wgsl"),
        ),
    ] {
        assert!(
            !src.contains("let meta ") && !src.contains("let meta:"),
            "{name} must never declare identifier `meta` (reserved WGSL keyword)"
        );
    }

    fn block_immediate<F: std::future::Future>(fut: F) -> F::Output {
        let mut fut = std::pin::pin!(fut);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        match fut.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(out) => out,
            std::task::Poll::Pending => {
                panic!("wgpu synchronous adapter/device future stayed pending")
            }
        }
    }

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        flags: wgpu::InstanceFlags::from_build_config(),
        backend_options: wgpu::BackendOptions::default(),
        display: Default::default(),
        memory_budget_thresholds: Default::default(),
    });
    let Ok(adapter) = block_immediate(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    })) else {
        return;
    };

    let Ok((device, queue)) = block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Indirect Shader Validation Device"),
        required_features: adapter.features() & wgpu::Features::INDIRECT_FIRST_INSTANCE,
        required_limits: adapter.limits(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: Default::default(),
    })) else {
        return;
    };

    let guard = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut culling = super::GpuCullingSystem::new(&device, &queue);
    let mut uniforms = ae_pbr::SceneUniforms::new(&device, &queue, &test_camera());
    let shadow_cfg = crate::graphics_settings::GraphicsSettings::default().to_cascade_config();
    let mut shadow =
        ae_pbr::ShadowSystem::new(&device, &shadow_cfg, &uniforms.material_bind_group_layout);
    let pipelines = ae_pbr::PipelineManager::new(
        &device,
        &ae_pbr::PipelineConfigParams {
            camera_bgl: &uniforms.camera_bind_group_layout,
            light_bgl: &uniforms.light_bind_group_layout,
            shadow_bgl: &shadow.shadow_bind_group_layout,
            material_bgl: &uniforms.material_bind_group_layout,
            texture_bgl: &uniforms.texture_bind_group_layout,
            sky_bgl: &uniforms.sky_bind_group_layout,
            scene_format: wgpu::TextureFormat::Rgba16Float,
            msaa_samples: 1,
        },
    );
    let mat_cache = crate::render::resources::PbrMaterialCache::new(
        &device,
        &queue,
        &uniforms.material_bind_group_layout,
    );
    let geom = crate::render::primitives::GeometrySystem::new(&device);

    // Regression: rebuilding or releasing the Hi-Z pyramid inside the same unsubmitted encoder
    // after `gpu_culling.record_passes` must never trigger a destroyed-texture Queue::submit panic.
    let mut world = World::new();
    let assets = AssetManager::new();
    let mut grid = SpatialGrid::new(128.0);
    world.spawn((Position::new(0.0, 0.0, -5.0), Shape::Cube));
    grid.sync_with_physics_active(&world, false);
    let mut gpu_scene = super::GpuSceneBuffer::new(&device);
    let selected = HashSet::new();
    gpu_scene.sync_delta(&GpuSceneSyncParams {
        world: &world,
        asset_manager: &assets,
        selected_entities: &selected,
        active_entity: None,
        spatial_grid: &grid,
        extra_dirty_entities: &[],
    });
    gpu_scene.stage_pending_uploads(&device, &queue);

    let make_depth = |w: u32, h: u32| {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Test Prepass Depth"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    };

    let depth_64 = make_depth(64, 64);
    let depth_128 = make_depth(128, 128);
    let cam = test_camera();
    let vp: [[f32; 4]; 4] = cam.build_view_projection_matrix().into();
    let cam_frustum = Frustum::from_matrix(cam.build_view_projection_matrix()).to_array();

    // Frame 1: build 64x64 Hi-Z pyramid.
    culling.prepare_frame(
        &device,
        &queue,
        &super::GpuCullingInputs {
            gpu_scene: &gpu_scene,
            camera_frustum: cam_frustum,
            shadow_frustums: &[],
            primitive_vertex_counts: [3, 36, 120, 96, 120, 96],
            model_index_counts: &[],
        },
    );
    let mut enc1 = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let scatter_dispatches = gpu_scene.record_scatter_pass(&mut enc1);
    assert!(scatter_dispatches <= 1);
    assert_eq!(culling.record_passes(&mut enc1), 2);
    // Clear `depth_64` to 0.25 (opaque near wall filling screen) so subsequent far cubes are Hi-Z occluded.
    {
        let _rpass = enc1.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Fill Prepass Near Depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_64,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.25),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
    }
    let hiz_dispatches_64 =
        culling
            .hiz
            .record_build(&device, &mut enc1, Some((&depth_64, 64, 64, 1)), vp);
    assert_eq!(hiz_dispatches_64, 7);
    queue.submit(std::iter::once(enc1.finish()));
    culling.hiz.flush_retired();

    // Add 1 frustum-culled cube behind camera (+20) and 1 Hi-Z-occluded cube far ahead (-50, depth ~0.98 > 0.25).
    world.spawn((Position::new(0.0, 0.0, 20.0), Shape::Cube));
    world.spawn((Position::new(0.0, 0.0, -50.0), Shape::Cube));
    grid.sync_with_physics_active(&world, false);
    gpu_scene.sync_delta(&GpuSceneSyncParams {
        world: &world,
        asset_manager: &assets,
        selected_entities: &selected,
        active_entity: None,
        spatial_grid: &grid,
        extra_dirty_entities: &[],
    });
    gpu_scene.stage_pending_uploads(&device, &queue);

    // Frame 2: culling reads 64x64 Hi-Z (occluding z=-50 and frustum-culling z=+20), copies readback stats,
    // then SAME encoder resizes Hi-Z to 128x128 before submit.
    culling.prepare_frame(
        &device,
        &queue,
        &super::GpuCullingInputs {
            gpu_scene: &gpu_scene,
            camera_frustum: cam_frustum,
            shadow_frustums: &[],
            primitive_vertex_counts: [3, 36, 120, 96, 120, 96],
            model_index_counts: &[],
        },
    );
    let readback_slot = culling.poll_and_reserve_readback(&device, true);
    assert!(readback_slot.is_some());
    let gen_key = (
        gpu_scene.buffer_generation(),
        culling.visible_ids_generation(),
    );
    uniforms.bind_indirect_scene(
        &device,
        &gpu_scene.instance_buffer,
        &gpu_scene.meta_buffer,
        culling.visible_ids_buffer(),
        gen_key,
    );
    shadow.update_indirect_sources(
        &device,
        &gpu_scene.instance_buffer,
        culling.visible_ids_buffer(),
        gen_key,
    );
    let mut enc2 = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    assert!(gpu_scene.record_scatter_pass(&mut enc2) <= 1);
    assert_eq!(culling.record_passes(&mut enc2), 2);
    culling.record_readback_copy(&mut enc2, readback_slot);
    shadow.execute_pass(&mut enc2, true, 1, true, |cp| {
        cp.begin_indirect_opaque_stage();
        cp.draw_indirect(
            geom.cube_vertex_buffer.slice(..),
            &culling.prim_indirect_buffer,
            16,
        );
    });
    let hdr_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Test HDR Target"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let hdr_view = hdr_tex.create_view(&wgpu::TextureViewDescriptor::default());
    {
        let mut fpass = enc2.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Test Indirect Forward Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &hdr_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_64,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        fpass.set_pipeline(&pipelines.render_pipeline_indirect);
        fpass.set_bind_group(0, &uniforms.camera_bind_group, &[]);
        fpass.set_bind_group(1, &uniforms.light_bind_group, &[]);
        fpass.set_bind_group(2, &shadow.shadow_bind_group, &[]);
        fpass.set_bind_group(3, mat_cache.default_bind_group(), &[]);
        fpass.set_vertex_buffer(0, geom.cube_vertex_buffer.slice(..));
        fpass.draw_indirect(&culling.prim_indirect_buffer, 16);
    }
    culling
        .hiz
        .record_build(&device, &mut enc2, Some((&depth_128, 128, 128, 2)), vp);
    queue.submit(std::iter::once(enc2.finish()));
    culling.hiz.flush_retired();
    culling.begin_readback(readback_slot);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let _ = culling.poll_and_reserve_readback(&device, false);
    let rb = culling
        .latest_readback()
        .expect("GPU culling readback must populate after wait poll");
    assert_eq!(rb.main_frustum_culled, 1);
    assert!(rb.main_hiz_culled >= 1);
    assert_eq!(
        rb.main_visible + rb.main_frustum_culled + rb.main_hiz_culled,
        3
    );
    assert_eq!(rb.prim_survived_counts[1], rb.main_visible);

    // Frame 3: verify 2D multi-row compute dispatch (`gid.y > 0`) processes slots > 128 on real GPU.
    for _ in 0..129 {
        world.spawn((Position::new(0.0, 0.0, -5.0), Shape::Cube));
    }
    grid.sync_with_physics_active(&world, false);
    gpu_scene.sync_delta(&GpuSceneSyncParams {
        world: &world,
        asset_manager: &assets,
        selected_entities: &selected,
        active_entity: None,
        spatial_grid: &grid,
        extra_dirty_entities: &[],
    });
    gpu_scene.stage_pending_uploads(&device, &queue);
    culling.hiz.invalidate_history();
    culling.prepare_frame(
        &device,
        &queue,
        &super::GpuCullingInputs {
            gpu_scene: &gpu_scene,
            camera_frustum: cam_frustum,
            shadow_frustums: &[],
            primitive_vertex_counts: [3, 36, 120, 96, 120, 96],
            model_index_counts: &[],
        },
    );
    let slot_2d = culling.poll_and_reserve_readback(&device, true);
    let mut enc3 = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = gpu_scene.record_scatter_pass(&mut enc3);
    assert_eq!(culling.record_passes_with_limit(&mut enc3, 2), 2);
    culling.record_readback_copy(&mut enc3, slot_2d);
    queue.submit(std::iter::once(enc3.finish()));
    culling.begin_readback(slot_2d);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let _ = culling.poll_and_reserve_readback(&device, false);
    let rb_2d = culling
        .latest_readback()
        .expect("2D multi-row GPU culling readback must populate");
    assert_eq!(rb_2d.main_visible, 131);
    assert_eq!(rb_2d.main_frustum_culled, 1);
    assert_eq!(rb_2d.prim_survived_counts[1], 131);

    if let Some(err) = block_immediate(guard.pop()) {
        panic!("WGSL/WGPU validation failed for indirect pipelines or Hi-Z lifetime: {err}");
    }
}
