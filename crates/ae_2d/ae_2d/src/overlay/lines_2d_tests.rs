// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::*;
use crate::overlay::Sprite2DSystem;
use ae_camera::ProjectionMode;
use ae_plugin_api::LineWidthMode;
use ae_plugin_api::{LineShadowMode, LineSpace, Position, Scale};

fn ortho_cam(ortho_scale: f32) -> Camera {
    Camera {
        position: cgmath::Point3::new(0.0, 0.0, 10.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 1.0,
        fovy: 45.0,
        znear: 0.1,
        zfar: 100.0,
        mode: ProjectionMode::Orthographic,
        ortho_scale,
        target: cgmath::Point3::new(0.0, 0.0, 0.0),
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
    block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ae_2d Faz 6 Test Device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()
}

#[test]
fn test_interleaved_2d_queue_orders_sprites_meshes_and_lines_by_layer_and_order() {
    let sprites = [
        SpriteBatch {
            sort_layer_order: (-1, 5),
            texture_id: 0,
            start_instance: 0,
            instance_count: 1,
        },
        SpriteBatch {
            sort_layer_order: (0, 1),
            texture_id: 0,
            start_instance: 1,
            instance_count: 1,
        },
        SpriteBatch {
            sort_layer_order: (1, -5),
            texture_id: 0,
            start_instance: 2,
            instance_count: 1,
        },
    ];
    let meshes = [Mesh2DBatch {
        sort_layer_order: (0, 10),
        texture_id: 0,
        first_index: 0,
        index_count: 3,
    }];
    let lines = [
        Line2DBatch {
            sort_layer_order: (0, 5),
            entity_id: 2,
            uniform_slot: 0,
            blend_mode: Line2DBlendMode::Alpha,
            first_index: 6,
            index_count: 6,
        },
        Line2DBatch {
            sort_layer_order: (0, 0),
            entity_id: 1,
            uniform_slot: 0,
            blend_mode: Line2DBlendMode::Opaque,
            first_index: 0,
            index_count: 6,
        },
    ];
    let mut queue = Vec::new();
    build_interleaved_2d_queue(&sprites, &meshes, &lines, &mut queue);

    let kinds: Vec<Interleaved2DKind> = queue.iter().map(|i| i.kind).collect();
    assert_eq!(
        kinds,
        vec![
            Interleaved2DKind::SpriteBatch(0),
            Interleaved2DKind::LineBatch(1),
            Interleaved2DKind::SpriteBatch(1),
            Interleaved2DKind::LineBatch(0),
            Interleaved2DKind::MeshBatch(0),
            Interleaved2DKind::SpriteBatch(2),
        ]
    );

    // Exact tie breaks deterministically: Sprite (0) < Mesh (1) < Line (2).
    let tie_s = [SpriteBatch {
        sort_layer_order: (0, 3),
        texture_id: 0,
        start_instance: 0,
        instance_count: 1,
    }];
    let tie_m = [Mesh2DBatch {
        sort_layer_order: (0, 3),
        texture_id: 0,
        first_index: 0,
        index_count: 3,
    }];
    let tie_l = [Line2DBatch {
        sort_layer_order: (0, 3),
        entity_id: 7,
        uniform_slot: 0,
        blend_mode: Line2DBlendMode::Additive,
        first_index: 0,
        index_count: 6,
    }];
    build_interleaved_2d_queue(&tie_s, &tie_m, &tie_l, &mut queue);
    assert_eq!(
        queue.iter().map(|i| i.kind).collect::<Vec<_>>(),
        vec![
            Interleaved2DKind::SpriteBatch(0),
            Interleaved2DKind::MeshBatch(0),
            Interleaved2DKind::LineBatch(0),
        ]
    );
}

#[test]
fn test_line_2d_filtering_transform_split_basis_and_nan_sanitization() {
    let mut line = LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        space: LineSpace::Local,
        alignment: LineAlignment::FixedNormal([0.0, 0.0, 1.0]),
        scale_width_with_transform: false,
        texture_scale: [f32::NAN, 2.0],
        uv_scroll: [f32::INFINITY, -1.5],
        edge_softness_px: -3.0,
        emissive_intensity: f32::NEG_INFINITY,
        render_mode: LineRenderMode::Cutout { alpha_cutoff: 0.35 },
        ..Default::default()
    };
    assert!(is_renderable_2d_line(&line, false));
    assert!(!is_renderable_2d_line(&line, true));
    assert!(is_static_cacheable_2d(&line));

    line.width_mode = LineWidthMode::ScreenPixels;
    assert!(!is_static_cacheable_2d(&line));
    line.width_mode = LineWidthMode::World;
    line.min_screen_width_px = 1.25;
    assert!(!is_static_cacheable_2d(&line));
    line.min_screen_width_px = 0.0;
    line.alignment = LineAlignment::View;
    assert!(!is_static_cacheable_2d(&line));
    line.alignment = LineAlignment::FixedNormal([0.0, 0.0, 1.0]);

    line.shadow_mode = LineShadowMode::ShadowsOnly;
    assert!(!is_renderable_2d_line(&line, false));
    line.shadow_mode = LineShadowMode::Off;

    line.enabled = false;
    assert!(!is_renderable_2d_line(&line, false));
    line.enabled = true;

    line.points.pop();
    assert!(!is_renderable_2d_line(&line, false));
    line.points.push([2.0, 0.0, 0.0]);

    let uniform = Mat4::from_translation(Vec3::new(3.0, 4.0, 0.0));
    assert_eq!(
        split_line_2d_transform(&line, uniform),
        (Mat4::IDENTITY, uniform)
    );

    let non_uniform = Mat4::from_scale(Vec3::new(2.0, 1.0, 1.0));
    assert_eq!(
        split_line_2d_transform(&line, non_uniform),
        (non_uniform, Mat4::IDENTITY)
    );

    line.space = LineSpace::World;
    assert_eq!(
        split_line_2d_transform(&line, uniform),
        (uniform, Mat4::IDENTITY)
    );

    let u =
        line_2d_uniform_from_component(&line, f32::NAN, Mat4::from_scale(Vec3::splat(f32::NAN)));
    assert_eq!(u.uv_transform, [1.0, 2.0, 0.0, -1.5]);
    assert_eq!(u.render_params, [0.0, 0.0, 1.0, 0.35]);
    assert_eq!(u.mode_flags, [1.0, 1.0, 0.0, 0.0]);
    assert_eq!(u.model_matrix, Mat4::IDENTITY.to_cols_array_2d());

    // Rotated camera derives its actual forward/up basis rather than hardcoding -Z/+Y.
    let mut rotated_cam = ortho_cam(f32::NAN);
    rotated_cam.position = cgmath::Point3::new(10.0, 0.0, 0.0);
    let view = line_2d_view_params(&rotated_cam, 0);
    assert_eq!(view.viewport_height_px, 1.0);
    assert_eq!(
        view.projection,
        LineProjection::Orthographic { ortho_height: 10.0 }
    );
    assert!((view.camera_forward.x + 1.0).abs() < 1e-5);
    assert!(view.camera_up.y.abs() > 0.99);

    // Degenerate target == position falls back cleanly to (-Z, +Y).
    let mut degen_cam = ortho_cam(10.0);
    degen_cam.target = degen_cam.position;
    let degen_view = line_2d_view_params(&degen_cam, 720);
    assert_eq!(degen_view.camera_forward, Vec3::NEG_Z);
    assert_eq!(degen_view.camera_up, Vec3::Y);
}

#[test]
fn test_collect_world_lines_2d_static_cache_hits_misses_and_screen_pixels() {
    let Some((device, queue)) = try_create_test_device() else {
        return;
    };
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut sys = Sprite2DSystem::new(&device, &queue, format);
    let textures = AssetStorage::<TextureAsset>::new();
    let cam = ortho_cam(10.0);
    let view = line_2d_view_params(&cam, 1000);

    let mut world = World::new();
    let static_line = LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        space: LineSpace::Local,
        alignment: LineAlignment::FixedNormal([0.0, 0.0, 1.0]),
        width_mode: LineWidthMode::World,
        min_screen_width_px: 0.0,
        ..Default::default()
    };
    let e_static = world.spawn((Position::new(0.0, 0.0, 0.0), Scale::one(), static_line));

    let screen_line = LineRenderer {
        points: vec![[0.0, 1.0, 0.0], [2.0, 1.0, 0.0]],
        space: LineSpace::World,
        alignment: LineAlignment::View,
        width_mode: LineWidthMode::ScreenPixels,
        width_multiplier: 20.0,
        ..Default::default()
    };
    world.spawn((screen_line,));
    // Hidden and ShadowsOnly must be excluded from color collection.
    world.spawn((LineRenderer {
        points: vec![[0.0, 2.0, 0.0], [1.0, 2.0, 0.0]],
        shadow_mode: LineShadowMode::ShadowsOnly,
        ..Default::default()
    },));
    world.spawn((
        Hidden,
        LineRenderer {
            points: vec![[0.0, 3.0, 0.0], [1.0, 3.0, 0.0]],
            ..Default::default()
        },
    ));

    let mut scratch = LineScratchBuffer::default();
    let mut static_cache = Line2DStaticCache::default();

    // Frame 1: static misses once; screen_line bypasses static cache (2 submitted total).
    sys.line_batcher.begin_frame();
    let count1 = collect_world_lines_2d_cached(
        &mut sys.line_batcher,
        &world,
        &textures,
        &view,
        0.0,
        &mut scratch,
        &mut static_cache,
    );
    assert_eq!(count1, 2);
    assert_eq!(static_cache.last_misses(), 1);
    assert_eq!(static_cache.last_hits(), 0);

    // Frame 2: moving rigid local static entity still hits cache (0 CPU tessellation!).
    if let Ok(pos) = world.get_mut::<Position>(e_static) {
        pos.x = 5.0;
    }
    sys.line_batcher.begin_frame();
    let count2 = collect_world_lines_2d_cached(
        &mut sys.line_batcher,
        &world,
        &textures,
        &view,
        0.5,
        &mut scratch,
        &mut static_cache,
    );
    assert_eq!(count2, 2);
    assert_eq!(static_cache.last_hits(), 1);
    assert_eq!(static_cache.last_misses(), 0);

    // Frame 3: bumping geometry_revision invalidates the static cache entry.
    if let Ok(lr) = world.get_mut::<LineRenderer>(e_static) {
        lr.set_width_multiplier(0.5);
    }
    sys.line_batcher.begin_frame();
    let _ = collect_world_lines_2d_cached(
        &mut sys.line_batcher,
        &world,
        &textures,
        &view,
        0.5,
        &mut scratch,
        &mut static_cache,
    );
    assert_eq!(static_cache.last_misses(), 1);
    assert_eq!(static_cache.last_hits(), 0);

    // Pause (dt = 0) freezes elapsed time; rebuild() preserves accumulated elapsed time.
    let _ = sys.prepare_overlays_with_params(
        &device,
        &queue,
        &world,
        &cam,
        &textures,
        crate::overlay::Prepare2DFrameParams {
            grid_scale: None,
            delta_time: 1.25,
            viewport_height_px: 1000,
        },
    );
    assert!((sys.line_elapsed_time() - 1.25).abs() < 1e-6);
    let _ = sys.prepare_overlays_with_params(
        &device,
        &queue,
        &world,
        &cam,
        &textures,
        crate::overlay::Prepare2DFrameParams {
            grid_scale: None,
            delta_time: 0.0,
            viewport_height_px: 1000,
        },
    );
    assert!((sys.line_elapsed_time() - 1.25).abs() < 1e-6);
    sys.rebuild(&device, &queue, format);
    assert!((sys.line_elapsed_time() - 1.25).abs() < 1e-6);

    // Verify ScreenPixels orthographic world width: 20 px on 1000 px / 10.0 ortho_height = 0.2 world.
    let mut sp_scratch = LineScratchBuffer::default();
    let sp_line = LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        width_mode: LineWidthMode::ScreenPixels,
        width_multiplier: 20.0,
        min_screen_width_px: 0.0,
        ..Default::default()
    };
    let stats = ae_line::tessellate_line_renderer(&sp_line, Mat4::IDENTITY, &view, &mut sp_scratch);
    let height = stats.aabb.max.y - stats.aabb.min.y;
    assert!(
        (height - 0.2).abs() < 1e-3,
        "expected 0.2 world height, got {height}"
    );
}
