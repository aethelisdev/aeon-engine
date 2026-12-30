// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit and headless WGPU validation tests for the split read-only-depth transparent pass,
//! unified linear `Model` / `Sprite` / `Line` sorting, and bind-group restoration tracking.

use super::super::forward::{ForwardPassContext, ForwardShadingMode};
use super::super::forward_types::{
    RenderDrawKind, RenderPassTracker, TransparentSubmeshDraw, UnifiedTransparentItem,
    UnifiedTransparentKind, build_unified_transparent_queue,
};
use super::super::shadow::PrepareLineShadowsDesc;
use crate::asset::{AssetHandle, AssetManager};
use crate::graphics_settings::GraphicsSettings;
use crate::render::engine::Render3DCreateParams;
use crate::render::engine::Render3DState;
use crate::render::engine::state::RenderOptions;
use crate::render::line::{
    LineColorDraw, LineDepthMode, LineDepthTargetKey, LineDrawBindGroupKey, LinePipelineKey,
    LineSamplerMode, LineViewId, extract_lines_from_world, line_view_params_from_camera,
    resolve_line_draw_sort_key,
};
use crate::render::types::{ModelAsset, RenderScene, TextureAsset};
use ae_camera::{Camera, ProjectionMode};
use ae_line::LineProjection;
use ae_mesh::{ModelSubmesh, MorphTargetSet, SubmeshAlphaMode, Vertex};
use ae_pbr::Instance;
use ae_plugin_api::{EntityGuid, LineRenderMode, LineRenderer, LineSpace, PbrMaterial};
use glam::Vec3;
use wgpu::util::DeviceExt;

fn dummy_line_draw(sort_key: f32) -> LineColorDraw {
    LineColorDraw {
        entity_id: 1,
        view_id: LineViewId::Main,
        pipeline_key: LinePipelineKey::for_color(
            &LineRenderer::default(),
            wgpu::TextureFormat::Rgba16Float,
            1,
            false,
        ),
        custom_shader_key: None,
        is_lit: false,
        is_cutout: false,
        linear_distance: sort_key,
        sort_key,
        bg_key: LineDrawBindGroupKey {
            entity_id: 1,
            view_id: LineViewId::Main,
            depth_mode: LineDepthMode::SingleSample,
            sampler_mode: LineSamplerMode::ClampUV,
            uv1_sampler_mode: LineSamplerMode::ClampUV,
            texture_revs: [(None, 0); 6],
        },
        prepass_bg_key: None,
    }
}

#[test]
fn test_unified_transparent_queue_linear_distance_and_world_space_aabb_fudge() {
    let cam = Vec3::ZERO;
    // Entity transform is at (0, 0, 0), while world-space line geometry sits around z = -100.
    let (far_dist, far_fudge_key) =
        resolve_line_draw_sort_key(Vec3::new(0.0, 0.0, -100.0), cam, 5.0);
    assert!((far_dist - 100.0).abs() < 1e-4);
    assert!((far_fudge_key - 105.0).abs() < 1e-4);

    // Negative fudge shifts linearly at both 1 m and 100 m without quadratic distortion.
    let (_, near_fudge_key) = resolve_line_draw_sort_key(Vec3::new(0.0, 0.0, -1.0), cam, -10.0);
    let (_, far_neg_key) = resolve_line_draw_sort_key(Vec3::new(0.0, 0.0, -100.0), cam, -10.0);
    assert!((near_fudge_key - (-9.0)).abs() < 1e-4);
    assert!((far_neg_key - 90.0).abs() < 1e-4);

    let handle = AssetHandle::default();
    let models = [TransparentSubmeshDraw {
        sort_key: 100.0,
        handle,
        submesh_index: 0,
        buffer_offset: 0,
        instance_index: 0,
        override_tex: None,
        material_id: 0,
        probe_id: 0,
    }];
    let sprites = [
        (10.0_f32, handle, Instance::default()),
        (95.0_f32, handle, Instance::default()),
    ];
    let lines = [
        dummy_line_draw(far_fudge_key), // 105.0 -> farthest
        dummy_line_draw(far_neg_key),   // 90.0  -> between sprite(95) and sprite(10)
        dummy_line_draw(f32::NAN),      // sanitized -> 0.0
        dummy_line_draw(f32::INFINITY), // sanitized -> 0.0
    ];

    let mut queue: Vec<UnifiedTransparentItem> = Vec::new();
    build_unified_transparent_queue(&models, &sprites, &lines, &mut queue);
    let order: Vec<UnifiedTransparentKind> = queue.iter().map(|i| i.kind).collect();
    assert_eq!(queue.len(), 7);
    assert_eq!(order[0], UnifiedTransparentKind::Line(0)); // 105.0
    assert_eq!(order[1], UnifiedTransparentKind::ModelSubmesh(0)); // 100.0
    assert_eq!(order[2], UnifiedTransparentKind::Sprite(1)); // 95.0
    assert_eq!(order[3], UnifiedTransparentKind::Line(1)); // 90.0
    assert_eq!(order[4], UnifiedTransparentKind::Sprite(0)); // 10.0
    // Last two are sanitized non-finite line entries (sort_key == 0.0).
    assert_eq!(queue[5].sort_key, 0.0);
    assert_eq!(queue[6].sort_key, 0.0);

    // Negative / empty boundary: clearing and rebuilding reuses capacity cleanly.
    let cap = queue.capacity();
    build_unified_transparent_queue(&[], &[], &[], &mut queue);
    assert!(queue.is_empty());
    assert_eq!(queue.capacity(), cap);
}

#[test]
fn test_render_pass_tracker_restores_groups_across_model_sprite_line_switches() {
    let mut tracker = RenderPassTracker::default();
    tracker.mark_scene_groups_bound();

    // Model -> Model (no redundant rebinds).
    let p0 = tracker.plan_draw_kind_transition(RenderDrawKind::Model);
    assert!(!p0.rebind_shadow_group_2);
    assert!(!p0.rebind_global_light_group_1);
    let p0_repeat = tracker.plan_draw_kind_transition(RenderDrawKind::Model);
    assert!(!p0_repeat.invalidated_material_and_buffers);

    // Model -> Sprite (sprite clobbers @group(1) and @group(2)).
    let p1 = tracker.plan_draw_kind_transition(RenderDrawKind::Sprite);
    assert!(p1.invalidated_material_and_buffers);
    assert!(!p1.rebind_shadow_group_2);

    // Sprite -> Line (MUST restore both @group(1) global light and @group(2) shadow map).
    let p2 = tracker.plan_draw_kind_transition(RenderDrawKind::Line);
    assert!(p2.rebind_shadow_group_2);
    assert!(p2.rebind_global_light_group_1);
    assert!(p2.invalidated_material_and_buffers);

    // Line -> Model (invalidates @group(3) & buffers; keeps @group(2) shadow map).
    let p3 = tracker.plan_draw_kind_transition(RenderDrawKind::Model);
    assert!(!p3.rebind_shadow_group_2);
    assert!(p3.invalidated_material_and_buffers);

    // Model -> Line -> Sprite -> Model (full cycle restores @group(2) after Sprite).
    let p4 = tracker.plan_draw_kind_transition(RenderDrawKind::Line);
    assert!(p4.invalidated_material_and_buffers);
    let p5 = tracker.plan_draw_kind_transition(RenderDrawKind::Sprite);
    assert!(p5.invalidated_material_and_buffers);
    let p6 = tracker.plan_draw_kind_transition(RenderDrawKind::Model);
    assert!(p6.rebind_shadow_group_2);
    assert!(p6.invalidated_material_and_buffers);
}

fn test_camera(pos: cgmath::Point3<f32>, mode: ProjectionMode, ortho_scale: f32) -> Camera {
    Camera {
        position: pos,
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 1.0,
        fovy: 60.0,
        znear: 0.1,
        zfar: 1000.0,
        mode,
        ortho_scale,
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
    }
}

#[test]
fn test_line_view_params_sanitizes_projection_and_zero_viewport() {
    let mut cam = test_camera(
        cgmath::Point3::new(0.0, 0.0, 0.0),
        ProjectionMode::Orthographic,
        f32::NAN,
    );
    let ortho = line_view_params_from_camera(&cam, 0);
    assert_eq!(ortho.viewport_height_px, 1.0);
    assert_eq!(
        ortho.projection,
        LineProjection::Orthographic { ortho_height: 10.0 }
    );

    cam.mode = ProjectionMode::Perspective;
    cam.fovy = 60.0;
    let persp = line_view_params_from_camera(&cam, 720);
    assert_eq!(persp.viewport_height_px, 720.0);
    match persp.projection {
        LineProjection::Perspective { fov_y_rad } => {
            assert!((fov_y_rad - 60.0_f32.to_radians()).abs() < 1e-5);
        }
        LineProjection::Orthographic { .. } => panic!("expected perspective projection"),
    }
}

fn block_immediate<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    match fut.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(out) => out,
        std::task::Poll::Pending => panic!("wgpu synchronous future stayed pending"),
    }
}

fn try_create_test_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_immediate(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .ok()?;
    let optional_features =
        adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
    block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("LineRenderer Phase 5 Test Device"),
        required_features: optional_features,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()
}

fn make_white_sprite_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
) -> TextureAsset {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Test Sprite Tex"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        tex.as_image_copy(),
        &[255, 255, 255, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Test Sprite BG"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    TextureAsset {
        view,
        sampler,
        bind_group,
        revision: 1,
        source_path: String::from("test_sprite"),
        width: 1,
        height: 1,
    }
}

fn run_split_pass_validation(msaa_samples: u32) {
    let Some((device, queue)) = try_create_test_device() else {
        return;
    };
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: wgpu::TextureFormat::Bgra8UnormSrgb,
        width: 16,
        height: 16,
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode: wgpu::CompositeAlphaMode::Opaque,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
        color_space: wgpu::SurfaceColorSpace::Srgb,
    };
    let mut settings = GraphicsSettings {
        msaa_samples,
        ..Default::default()
    };
    settings.shadow_enabled = true;
    let camera = test_camera(
        cgmath::Point3::new(0.0, 0.0, 10.0),
        ProjectionMode::Perspective,
        10.0,
    );
    let mut r3d = Render3DState::new(Render3DCreateParams {
        device: &device,
        queue: &queue,
        config: &config,
        scene_format: wgpu::TextureFormat::Rgba16Float,
        graphics_settings: &settings,
        camera: &camera,
    });

    let mut assets = AssetManager::default();
    let sprite_tex =
        make_white_sprite_texture(&device, &queue, &r3d.uniforms.texture_bind_group_layout);
    let sprite_handle = assets.textures.insert(sprite_tex);

    let mut world = ae_ecs::World::new();
    let src_guid = EntityGuid::from_raw(0xABCD_1234);
    let src_mat = PbrMaterial::metallic([0.2, 0.6, 0.9], 0.5, 0.35);
    world.spawn((src_guid, src_mat));

    let make_line = |mode: LineRenderMode, z: f32, fudge: f32, mat_src: Option<EntityGuid>| {
        let mut line = LineRenderer {
            render_mode: mode,
            space: LineSpace::World,
            depth_fade_distance: 0.5,
            sorting_fudge: fudge,
            material_source: mat_src,
            ..Default::default()
        };
        line.set_points(vec![[-2.0, 0.0, z], [2.0, 0.0, z]]);
        line
    };

    world.spawn((make_line(LineRenderMode::Opaque, -4.0, 0.0, Some(src_guid)),));
    world.spawn((make_line(
        LineRenderMode::Cutout { alpha_cutoff: 0.5 },
        -5.0,
        0.0,
        None,
    ),));
    world.spawn((make_line(LineRenderMode::Alpha, -10.0, 0.0, None),));
    world.spawn((make_line(LineRenderMode::Premultiplied, -12.0, 2.0, None),));
    world.spawn((make_line(LineRenderMode::Additive, -100.0, -5.0, None),));

    let mut scene = RenderScene::default();
    extract_lines_from_world(&world, &mut scene.lines);
    assert_eq!(scene.lines.len(), 5);
    assert!(
        scene
            .lines
            .iter()
            .any(|l| l.line.material_source == Some(src_guid) && l.pbr_material == Some(src_mat))
    );
    scene
        .transparent_objs
        .push((11.0, sprite_handle, Instance::default()));

    // Stage a real blended ModelAsset interleaved inside the unified transparent queue
    // (`Line(105) -> Model(50) -> Line(24) -> Line(20) -> Model(15) -> Sprite(11)`).
    let verts = [
        Vertex {
            position: [-0.5, -0.5, 0.0],
            color: [1.0, 1.0, 1.0],
            uv: [0.0, 0.0],
            uv1: [0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
        Vertex {
            position: [0.5, -0.5, 0.0],
            color: [1.0, 1.0, 1.0],
            uv: [1.0, 0.0],
            uv1: [1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
        Vertex {
            position: [0.0, 0.5, 0.0],
            color: [1.0, 1.0, 1.0],
            uv: [0.5, 1.0],
            uv1: [0.5, 1.0],
            normal: [0.0, 0.0, 1.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
        },
    ];
    let indices: [u32; 3] = [0, 1, 2];
    let model_vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Transparent Model VB"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let model_ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Test Transparent Model IB"),
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    let model_handle = assets.models.insert(ModelAsset {
        vertex_buffer: model_vb,
        index_buffer: model_ib,
        num_indices: 3,
        source_path: String::from("test_transparent_model"),
        min: [-0.5, -0.5, 0.0],
        max: [0.5, 0.5, 0.0],
        raw_vertices: verts.iter().map(|v| v.position).collect(),
        raw_indices: indices.to_vec(),
        raw_skin_vertices: Vec::new(),
        morph_targets: MorphTargetSet::default(),
        gpu_deform: None,
        gpu_vertices: verts.to_vec(),
        skeleton: None,
        animations: Vec::new(),
        default_texture: None,
        embedded_textures: Vec::new(),
        submeshes: vec![ModelSubmesh {
            start_index: 0,
            index_count: 3,
            base_color: [1.0, 1.0, 1.0, 0.5],
            alpha_mode: SubmeshAlphaMode::Blend,
            ..Default::default()
        }],
    });
    let model_draws = [
        TransparentSubmeshDraw {
            sort_key: 50.0,
            handle: model_handle,
            submesh_index: 0,
            buffer_offset: 0,
            instance_index: 0,
            override_tex: None,
            material_id: 0,
            probe_id: 0,
        },
        TransparentSubmeshDraw {
            sort_key: 15.0,
            handle: model_handle,
            submesh_index: 0,
            buffer_offset: 0,
            instance_index: 0,
            override_tex: None,
            material_id: 0,
            probe_id: 0,
        },
    ];

    // Stage sprite instance buffer.
    let mut all_instances = Vec::with_capacity(1);
    let mut all_mats = Vec::with_capacity(1);
    all_instances.push(Instance::default());
    all_mats.push(ae_pbr::InstanceMaterialIndex::FALLBACK);
    r3d.geometry
        .update_instances_with_materials(&device, &queue, &all_instances, &all_mats);

    let options = RenderOptions {
        grid_enabled: false,
        grid_scale: 1.0,
        wireframe_enabled: false,
        scale_factor: 1.0,
        delta_time: 0.016,
        is_2d_mode: false,
    };
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    r3d.frame_scratch
        .transparent_model_draws
        .extend_from_slice(&model_draws);
    r3d.prepare_line_shadows(PrepareLineShadowsDesc {
        device: &device,
        queue: &queue,
        asset_manager: &assets,
        scene: &scene,
        camera: &camera,
        shadow_enabled: false,
        shadow_cascades: 1,
        shadow_res: 256,
        shading_mode: ForwardShadingMode::Lit,
        delta_time: 0.016,
    });
    assert_eq!(r3d.line_color_scratch.opaque_draws.len(), 2);
    assert_eq!(r3d.line_color_scratch.transparent_draws.len(), 3);
    assert_eq!(r3d.frame_scratch.unified_transparent_queue.len(), 6);
    // Verify exact interleaved draw order: Line(105) -> Model(50) -> Line(24) -> Line(20) -> Model(15) -> Sprite(11)
    assert_eq!(
        r3d.frame_scratch.unified_transparent_queue[0].kind,
        UnifiedTransparentKind::Line(2)
    );
    assert_eq!(
        r3d.frame_scratch.unified_transparent_queue[1].kind,
        UnifiedTransparentKind::ModelSubmesh(0)
    );
    assert_eq!(
        r3d.frame_scratch.unified_transparent_queue[2].kind,
        UnifiedTransparentKind::Line(1)
    );
    assert_eq!(
        r3d.frame_scratch.unified_transparent_queue[3].kind,
        UnifiedTransparentKind::Line(0)
    );
    assert_eq!(
        r3d.frame_scratch.unified_transparent_queue[4].kind,
        UnifiedTransparentKind::ModelSubmesh(1)
    );
    assert_eq!(
        r3d.frame_scratch.unified_transparent_queue[5].kind,
        UnifiedTransparentKind::Sprite(0)
    );

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Phase 5 Split Pass Test"),
    });
    let stats = r3d.execute_main_forward_pass(
        &queue,
        wgpu::Color::BLACK,
        &mut encoder,
        ForwardPassContext {
            options: &options,
            indirect: None,
            all_instances_len: 0,
            triangle_instances: &[],
            tri_start: 0,
            cube_instances: &[],
            cube_start: 0,
            sphere_instances: &[],
            sphere_start: 0,
            cylinder_instances: &[],
            cylinder_start: 0,
            capsule_instances: &[],
            capsule_start: 0,
            torus_instances: &[],
            torus_start: 0,
            transparent_objs: &scene.transparent_objs,
            sprite_start: 0,
            model_batches: &[],
            model_instances: &[],
            transparent_model_draws: &r3d.frame_scratch.transparent_model_draws,
            unified_transparent_queue: &r3d.frame_scratch.unified_transparent_queue,
            material_overrides: &[],
            reflection_probes: &[],
            overlays: &[],
            asset_manager: &assets,
        },
    );
    assert!(stats.draw_calls >= 6);
    queue.submit([encoder.finish()]);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    // Transparent bind groups invalidate on every depth-target key field while opaque survive.
    let (_lu, _mu, opaque_before, transp_before) = r3d.line_color_scratch.cache_counts();
    assert_eq!(opaque_before, 2);
    assert_eq!(transp_before, 3);
    let base_key = LineDepthTargetKey {
        width: 16,
        height: 16,
        msaa_samples,
        has_resolved_1x_depth: false,
        prepass_generation: 0,
    };
    r3d.line_color_scratch.sync_depth_target(base_key);
    assert_eq!(r3d.line_color_scratch.cache_counts().3, 3);
    for changed in [
        LineDepthTargetKey {
            width: 32,
            ..base_key
        },
        LineDepthTargetKey {
            msaa_samples: msaa_samples ^ 3,
            ..base_key
        },
        LineDepthTargetKey {
            has_resolved_1x_depth: true,
            ..base_key
        },
        LineDepthTargetKey {
            prepass_generation: 1,
            ..base_key
        },
    ] {
        r3d.line_color_scratch.sync_depth_target(changed);
        let (_, _, opaque_after, transp_after) = r3d.line_color_scratch.cache_counts();
        assert_eq!(opaque_after, 2);
        assert_eq!(transp_after, 0);
    }

    let err = block_immediate(scope.pop());
    assert!(
        err.is_none(),
        "MSAA={msaa_samples} split forward/transparent pass produced WGPU validation error: {err:?}"
    );
}

#[test]
fn test_split_forward_and_readonly_depth_transparent_pass_msaa_1() {
    run_split_pass_validation(1);
}

#[test]
fn test_split_forward_and_readonly_depth_transparent_pass_msaa_4() {
    run_split_pass_validation(4);
}

#[test]
fn test_z_prepass_with_opaque_cutout_lines_and_msaa4_transparent_pass() {
    let Some((device, queue)) = try_create_test_device() else {
        return;
    };
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: wgpu::TextureFormat::Bgra8UnormSrgb,
        width: 16,
        height: 16,
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode: wgpu::CompositeAlphaMode::Opaque,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
        color_space: wgpu::SurfaceColorSpace::Srgb,
    };
    let settings = GraphicsSettings {
        msaa_samples: 4,
        ..Default::default()
    };
    let camera = test_camera(
        cgmath::Point3::new(0.0, 0.0, 10.0),
        ProjectionMode::Perspective,
        10.0,
    );
    let mut r3d = Render3DState::new(Render3DCreateParams {
        device: &device,
        queue: &queue,
        config: &config,
        scene_format: wgpu::TextureFormat::Rgba16Float,
        graphics_settings: &settings,
        camera: &camera,
    });
    let ss_cfg = ae_post_process::ScreenSpaceConfig {
        gtao_enabled: true,
        ssr_enabled: true,
        ..Default::default()
    };
    r3d.post_process.sync_screen_space(&device, ss_cfg);

    let mut world = ae_ecs::World::new();
    let mut opaque_lit = LineRenderer {
        render_mode: LineRenderMode::Opaque,
        lighting_mode: ae_plugin_api::LineLightingMode::Lit,
        ..Default::default()
    };
    opaque_lit.set_points(vec![[-2.0, 0.0, -4.0], [2.0, 0.0, -4.0]]);
    let mut cutout_unlit = LineRenderer {
        render_mode: LineRenderMode::Cutout { alpha_cutoff: 0.4 },
        ..Default::default()
    };
    cutout_unlit.set_points(vec![[-2.0, 1.0, -5.0], [2.0, 1.0, -5.0]]);
    let mut alpha_line = LineRenderer {
        render_mode: LineRenderMode::Alpha,
        depth_fade_distance: 0.5,
        ..Default::default()
    };
    alpha_line.set_points(vec![[-2.0, -1.0, -6.0], [2.0, -1.0, -6.0]]);
    world.spawn((opaque_lit,));
    world.spawn((cutout_unlit,));
    world.spawn((alpha_line,));

    let mut scene = RenderScene::default();
    extract_lines_from_world(&world, &mut scene.lines);
    let assets = AssetManager::default();
    let options = RenderOptions {
        grid_enabled: false,
        grid_scale: 1.0,
        wireframe_enabled: false,
        scale_factor: 1.0,
        delta_time: 0.016,
        is_2d_mode: false,
    };

    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    r3d.prepare_line_shadows(PrepareLineShadowsDesc {
        device: &device,
        queue: &queue,
        asset_manager: &assets,
        scene: &scene,
        camera: &camera,
        shadow_enabled: false,
        shadow_cascades: 1,
        shadow_res: 256,
        shading_mode: ForwardShadingMode::Lit,
        delta_time: 0.016,
    });
    assert_eq!(r3d.line_color_scratch.opaque_draws.len(), 2);
    assert_eq!(r3d.line_color_scratch.transparent_draws.len(), 1);
    assert_eq!(
        r3d.line_color_scratch.transparent_draws[0]
            .pipeline_key
            .depth_mode,
        LineDepthMode::SingleSample
    );

    let fwd_ctx = ForwardPassContext {
        options: &options,
        indirect: None,
        all_instances_len: 0,
        triangle_instances: &[],
        tri_start: 0,
        cube_instances: &[],
        cube_start: 0,
        sphere_instances: &[],
        sphere_start: 0,
        cylinder_instances: &[],
        cylinder_start: 0,
        capsule_instances: &[],
        capsule_start: 0,
        torus_instances: &[],
        torus_start: 0,
        transparent_objs: &[],
        sprite_start: 0,
        model_batches: &[],
        model_instances: &[],
        transparent_model_draws: &[],
        unified_transparent_queue: &r3d.frame_scratch.unified_transparent_queue,
        material_overrides: &[],
        reflection_probes: &[],
        overlays: &[],
        asset_manager: &assets,
    };
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Phase 5 Z-Prepass + MSAA4 Test"),
    });
    let (prepass_depth, prepass_normal) = r3d
        .post_process
        .screen_space
        .prepass_targets()
        .expect("prepass targets enabled");
    r3d.execute_depth_normal_prepass(&mut encoder, prepass_depth, prepass_normal, &fwd_ctx);
    let stats = r3d.execute_main_forward_pass(&queue, wgpu::Color::BLACK, &mut encoder, fwd_ctx);
    assert!(stats.draw_calls >= 3);
    queue.submit([encoder.finish()]);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    let err = block_immediate(scope.pop());
    assert!(
        err.is_none(),
        "MSAA=4 + Z-prepass with Opaque/Cutout lines produced WGPU validation error: {err:?}"
    );
}
