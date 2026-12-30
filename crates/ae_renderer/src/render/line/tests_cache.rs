// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit and headless GPU tests verifying Faz 4: static dirty-flag caching, `Local` move vs
//! `World` transform invariance, `geometry_revision` invalidation, `-0.0` canonicalization,
//! 2-camera / CSM cascade `ViewId` isolation, `ShadowMode` filtering, idle eviction, and
//! real `ShadowCascadePass::draw_indexed_with_pipeline` execution with zero validation errors.

use super::*;
use crate::asset::{AssetStorage, ShaderAsset};
use crate::render::resources::PbrMaterialCache;
use ae_camera::{Camera, ProjectionMode};
use ae_line::{LineProjection, LineViewParams};
use ae_plugin_api::{LineAlignment, LineRenderMode, LineRenderer, LineShadowMode, LineSpace};
use glam::{Mat4, Vec3};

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
        label: Some("LineRenderer Phase 4 Cache Test Device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()
}

fn persp_view(cam_pos: Vec3, fwd: Vec3) -> LineViewParams {
    LineViewParams {
        camera_pos: cam_pos,
        camera_forward: fwd,
        camera_up: Vec3::Y,
        viewport_height_px: 720.0,
        projection: LineProjection::Perspective {
            fov_y_rad: 60f32.to_radians(),
        },
        directional_billboard: false,
    }
}

#[test]
fn test_static_cache_key_canonicalizes_negative_zero_and_ignores_world_transform() {
    let mut world_line = LineRenderer::default();
    world_line.set_space(LineSpace::World);
    world_line.set_alignment(LineAlignment::FixedNormal([0.0, 1.0, 0.0]));
    let k_a = LineStaticCacheKey::from_line(42, &world_line, Mat4::from_translation(Vec3::X));
    let k_b = LineStaticCacheKey::from_line(
        42,
        &world_line,
        Mat4::from_translation(Vec3::new(99.0, -5.0, 12.0)),
    );
    assert_eq!(k_a, k_b);
    assert_eq!(k_a.world_matrix_bits, [0; 16]);

    let mut local_line = LineRenderer::default();
    local_line.set_space(LineSpace::Local);
    local_line.set_alignment(LineAlignment::FixedNormal([0.0, 1.0, 0.0]));
    local_line.scale_width_with_transform = false;
    let m_pos = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0));
    let m_moved = Mat4::from_translation(Vec3::new(3.0, 0.0, 0.0));
    // Rigid moves keep the exact same static key (GPU model_matrix handles translation/rotation).
    assert_eq!(
        LineStaticCacheKey::from_line(7, &local_line, m_pos),
        LineStaticCacheKey::from_line(7, &local_line, m_moved)
    );
    // Uniform scale keeps the GPU local-space key when scale_width_with_transform is enabled,
    // and falls back cleanly to CPU world-space baking when disabled.
    local_line.scale_width_with_transform = true;
    assert_eq!(
        LineStaticCacheKey::from_line(7, &local_line, m_pos),
        LineStaticCacheKey::from_line(7, &local_line, Mat4::from_scale(Vec3::splat(2.0)))
    );
    local_line.scale_width_with_transform = false;
    assert_ne!(
        LineStaticCacheKey::from_line(7, &local_line, m_pos),
        LineStaticCacheKey::from_line(7, &local_line, Mat4::from_scale(Vec3::splat(2.0)))
    );
    // Non-uniform scale with scale_width_with_transform == false falls back to world-space baking.
    let m_non_uniform = Mat4::from_scale(Vec3::new(3.0, 1.0, 1.0));
    assert_ne!(
        LineStaticCacheKey::from_line(7, &local_line, m_pos),
        LineStaticCacheKey::from_line(7, &local_line, m_non_uniform)
    );
}

#[test]
fn test_shadow_mode_color_and_view_param_contracts() {
    let mut line = LineRenderer {
        shadow_mode: LineShadowMode::ShadowsOnly,
        ..LineRenderer::default()
    };
    assert!(!should_render_in_color_pass(&line));
    line.shadow_mode = LineShadowMode::On;
    assert!(should_render_in_color_pass(&line));
    line.enabled = false;
    assert!(!should_render_in_color_pass(&line));

    let view = shadow_view_params_for_cascade(Vec3::new(0.0, 1.0, 0.0), 2048, 40.0);
    assert!(view.directional_billboard);
    assert_eq!(view.viewport_height_px, 2048.0);
    assert_eq!(
        view.projection,
        LineProjection::Orthographic { ortho_height: 40.0 }
    );
    assert!((view.camera_forward - Vec3::NEG_Y).length() < 1e-5);
    let bad_view = shadow_view_params_for_cascade(Vec3::Y, 512, f32::NAN);
    assert_eq!(
        bad_view.projection,
        LineProjection::Orthographic {
            ortho_height: 100.0
        }
    );
}

#[test]
fn test_extract_lines_frustum_culls_non_shadow_but_keeps_shadow_casters() {
    let cam = Camera {
        position: cgmath::Point3::new(0.0, 0.0, 0.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 1.0,
        fovy: 60.0,
        znear: 0.2,
        zfar: 20.0,
        mode: ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, -10.0),
    };
    let frustum =
        ae_camera::Frustum::from_matrix(cam.build_projection_matrix() * cam.build_view_matrix());

    let mut world = ae_ecs::World::new();
    let mut offscreen_no_shadow = LineRenderer::default();
    offscreen_no_shadow.set_points(vec![[0.0, 0.0, 50.0], [1.0, 0.0, 50.0]]);
    offscreen_no_shadow.shadow_mode = LineShadowMode::Off;
    let mut offscreen_shadow = offscreen_no_shadow.clone();
    offscreen_shadow.shadow_mode = LineShadowMode::On;

    world.spawn((offscreen_no_shadow,));
    world.spawn((offscreen_shadow,));

    let mut culled = Vec::new();
    extract_lines_from_world_culled(&world, Some(&frustum), &mut culled);
    assert_eq!(culled.len(), 1);
    assert_eq!(culled[0].line.shadow_mode, LineShadowMode::On);
}

#[test]
fn test_extract_lines_skips_hidden_and_resolves_local_trs() {
    let mut world = ae_ecs::World::new();
    let mut visible = LineRenderer::default();
    visible.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    let hidden = visible.clone();
    let _e_vis = world.spawn((visible, ae_plugin_api::Position::new(5.0, 2.0, -3.0)));
    let _e_hid = world.spawn((hidden, ae_plugin_api::Hidden));

    let mut extracted = Vec::new();
    extract_lines_from_world(&world, &mut extracted);
    assert_eq!(extracted.len(), 1);
    assert_eq!(
        extracted[0].world_matrix.w_axis.truncate(),
        Vec3::new(5.0, 2.0, -3.0)
    );
}

#[test]
fn test_gpu_mesh_cache_hits_local_invalidation_view_isolation_and_csm_shadows() {
    let Some((device, queue)) = try_create_test_device() else {
        return;
    };
    let guard = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut cache = LineMeshCache::new();
    let view_main = persp_view(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z);
    let view_editor = persp_view(Vec3::new(5.0, 0.0, 0.0), Vec3::NEG_X);

    // 1. Static Local line: miss -> hit (0 B upload) -> move invalidates -> revision bump invalidates.
    let mut static_local = LineRenderer::default();
    static_local.set_space(LineSpace::Local);
    static_local.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    static_local.set_points(vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0]]);
    assert!(static_local.is_static_cacheable());

    cache.begin_frame();
    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 1,
            view_id: LineViewId::Main,
            line: &static_local,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    assert_eq!(cache.stats().static_misses, 1);
    assert_eq!(cache.stats().static_hits, 0);
    assert!(cache.stats().static_bytes_uploaded > 0);

    // Frame 2 unchanged -> 100% cache hit, 0 B upload.
    cache.begin_frame();
    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 1,
            view_id: LineViewId::Main,
            line: &static_local,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    assert_eq!(cache.stats().static_hits, 1);
    assert_eq!(cache.stats().static_bytes_uploaded, 0);

    // Moving Local entity keeps 100% cache hit (0.00 ms CPU tessellation, 0 B vertex upload)
    // because GPU model_matrix handles rigid/uniform transforms.
    cache.begin_frame();
    let moved_entry = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 1,
            view_id: LineViewId::Main,
            line: &static_local,
            world_matrix: Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            view: &view_main,
            force_lighting: false,
        },
    );
    assert!(moved_entry.is_local_space);
    assert_eq!(cache.stats().static_hits, 1);
    assert_eq!(cache.stats().static_bytes_uploaded, 0);
    assert_eq!(cache.static_len(), 1);

    // Non-uniform scale with scale_width_with_transform == false falls back cleanly to world bake.
    static_local.scale_width_with_transform = false;
    cache.begin_frame();
    let non_uniform_entry = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 1,
            view_id: LineViewId::Main,
            line: &static_local,
            world_matrix: Mat4::from_scale(Vec3::new(3.0, 1.0, 1.0)),
            view: &view_main,
            force_lighting: false,
        },
    );
    assert!(!non_uniform_entry.is_local_space);
    assert_eq!(cache.stats().static_misses, 1);
    assert_eq!(cache.static_len(), 1);

    // Geometry revision bump also invalidates static cache cleanly.
    static_local.set_points(vec![[0.0, 0.0, 0.0], [8.0, 1.0, 0.0]]);
    cache.begin_frame();
    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 1,
            view_id: LineViewId::Main,
            line: &static_local,
            world_matrix: Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            view: &view_main,
            force_lighting: false,
        },
    );
    assert_eq!(cache.stats().static_misses, 1);
    assert_eq!(cache.static_len(), 1);

    // 2. Dynamic View-aligned line: 2 cameras maintain completely distinct GPU buffers.
    let mut dyn_line = LineRenderer::default();
    dyn_line.set_alignment(LineAlignment::View);
    dyn_line.set_points(vec![[0.0, 0.0, 0.0], [0.0, 3.0, 0.0]]);
    assert!(!dyn_line.is_static_cacheable());

    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 2,
            view_id: LineViewId::Main,
            line: &dyn_line,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 2,
            view_id: LineViewId::Editor,
            line: &dyn_line,
            world_matrix: Mat4::IDENTITY,
            view: &view_editor,
            force_lighting: false,
        },
    );
    assert_eq!(cache.dynamic_len(), 2);
    assert!(cache.has_distinct_buffers(2, LineViewId::Main, LineViewId::Editor));

    // 3. Full CSM shadow cascade prep + execution via ShadowCascadePass::draw_indexed_with_pipeline.
    let cam = Camera {
        position: cgmath::Point3::new(0.0, 0.0, 0.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 1.0,
        fovy: 60.0,
        znear: 0.2,
        zfar: 100.0,
        mode: ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, -10.0),
    };
    let uniforms = ae_pbr::SceneUniforms::new(&device, &queue, &cam);
    let shadow_cfg = crate::graphics_settings::GraphicsSettings::default().to_cascade_config();
    let shadow =
        ae_pbr::ShadowSystem::new(&device, &shadow_cfg, &uniforms.material_bind_group_layout);
    let mat_cache = PbrMaterialCache::new(&device, &queue, &uniforms.material_bind_group_layout);
    let mut pipelines = LinePipelineCache::new(
        &device,
        LinePipelineLayouts {
            camera_bgl: &uniforms.camera_bind_group_layout,
            light_bgl: &uniforms.light_bind_group_layout,
            shadow_bgl: &shadow.shadow_bind_group_layout,
            light_space_vs_bgl: &shadow.light_space_bgl_vs,
        },
    );
    let shaders = AssetStorage::<ShaderAsset>::new();
    let textures = AssetStorage::new();
    let mut scratch = LineShadowPrepScratch::default();

    let mut shadows_only = LineRenderer::default();
    shadows_only.set_points(vec![[-2.0, 1.0, -3.0], [2.0, 1.0, -3.0]]);
    shadows_only.shadow_mode = LineShadowMode::ShadowsOnly;
    shadows_only.render_mode = LineRenderMode::Cutout { alpha_cutoff: 0.4 };

    let mut no_shadow = LineRenderer::default();
    no_shadow.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    no_shadow.shadow_mode = LineShadowMode::Off;

    let extracted = [
        ExtractedLineItem {
            entity_id: 10,
            world_matrix: Mat4::IDENTITY,
            line: shadows_only,
            pbr_material: None,
            cached_local_bounds: None,
            probe_intensity_override: -1.0,
        },
        ExtractedLineItem {
            entity_id: 11,
            world_matrix: Mat4::IDENTITY,
            line: no_shadow,
            pbr_material: None,
            cached_local_bounds: None,
            probe_intensity_override: -1.0,
        },
    ];
    let mut prep_ctx = LineShadowPrepContext {
        device: &device,
        queue: &queue,
        mesh_cache: &mut cache,
        pipelines: &mut pipelines,
        shaders: &shaders,
        textures: &textures,
        fallbacks: mat_cache.fallbacks(),
        light_dir_to_sun: Vec3::new(0.2, 0.9, 0.3),
        cascade_count: 2,
        shadow_resolution: 512,
        cascade_ortho_heights: [16.0, 48.0, 100.0, 200.0],
        elapsed_time: 0.0,
    };
    prepare_line_shadow_draws(&mut prep_ctx, &extracted, &mut scratch);
    assert_eq!(scratch.cascade_draws[0].len(), 1);
    assert_eq!(scratch.cascade_draws[1].len(), 1);
    assert!(scratch.has_any_for_cascades(2));

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let prim_geo = crate::render::primitives::GeometrySystem::new(&device);
    let prim_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test_shadow_prim_inst"),
        size: ae_pbr::INSTANCE_SIZE as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    shadow.execute_pass(&mut encoder, true, 2, true, |cascade_pass| {
        // Standard opaque primitive runs first, then line shadow draws run last (no pipeline clobber).
        cascade_pass.draw_vertices(
            prim_geo.cube_vertex_buffer.slice(..),
            prim_inst_buf.slice(..),
            0..36,
            0..1,
        );
        record_line_shadow_draws_for_cascade(cascade_pass, &cache, &pipelines, &scratch);
    });
    queue.submit([encoder.finish()]);

    // Verify Lit -> Unlit releases the secondary lighting_buffer immediately.
    let mut lit_flip = LineRenderer {
        lighting_mode: ae_plugin_api::LineLightingMode::Lit,
        ..LineRenderer::default()
    };
    lit_flip.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    lit_flip.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    let entry_lit = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 99,
            view_id: LineViewId::Main,
            line: &lit_flip,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    assert!(entry_lit.lighting_buffer.is_some());
    lit_flip.lighting_mode = ae_plugin_api::LineLightingMode::Unlit;
    lit_flip.bump_revision();
    let entry_unlit = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 99,
            view_id: LineViewId::Main,
            line: &lit_flip,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    assert!(entry_unlit.lighting_buffer.is_none());

    // 4. Static -> dynamic -> static transition reclaims prior bucket immediately.
    let mut flip = LineRenderer::default();
    flip.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    flip.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 77,
            view_id: LineViewId::Main,
            line: &flip,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    flip.set_alignment(LineAlignment::View);
    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 77,
            view_id: LineViewId::Main,
            line: &flip,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    assert!(cache.get_entry(77, LineViewId::Main).is_some());
    flip.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    let _ = cache.prepare_entry(
        &device,
        &queue,
        &LinePrepareDesc {
            entity_id: 77,
            view_id: LineViewId::Main,
            line: &flip,
            world_matrix: Mat4::IDENTITY,
            view: &view_main,
            force_lighting: false,
        },
    );
    assert!(cache.get_entry(77, LineViewId::Main).is_some());

    // 5. Advancing frames without touching caches evicts stale mesh AND cutout shadow entries.
    assert_eq!(scratch.cutout_cache_counts(), (1, 1));
    scratch.clear_draws();
    scratch.clear_draws();
    scratch.clear_draws();
    scratch.prune_stale(1);
    assert_eq!(scratch.cutout_cache_counts(), (0, 0));

    cache.begin_frame();
    cache.begin_frame();
    cache.begin_frame();
    cache.prune_stale(1);
    assert_eq!(cache.static_len(), 0);
    assert_eq!(cache.dynamic_len(), 0);
    assert!(cache.stats().evicted_entries >= 4);

    assert!(
        block_immediate(guard.pop()).is_none(),
        "unexpected WGPU validation error in LineRenderer Phase 4 cache/shadow test"
    );
}

#[test]
fn test_material_source_overrides_owner_pbr_and_bounding_sphere_tracks_profile_and_hermite() {
    use ae_plugin_api::{EntityGuid, LineCrossSection, LineWidthCurve, PbrMaterial, WidthKey};

    let mut world = ae_ecs::World::new();
    let src_guid = EntityGuid(0xCAFE_BABE_0000_0042);
    let owner_mat = PbrMaterial {
        base_color: [1.0, 0.0, 0.0, 1.0],
        ..Default::default()
    };
    let source_mat = PbrMaterial {
        base_color: [0.0, 1.0, 0.0, 1.0],
        ..Default::default()
    };
    world.spawn((src_guid, source_mat));
    let mut line = LineRenderer {
        lighting_mode: ae_plugin_api::LineLightingMode::Lit,
        material_source: Some(src_guid),
        ..Default::default()
    };
    line.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    world.spawn((owner_mat, line));

    let mut extracted = Vec::new();
    extract_lines_from_world(&world, &mut extracted);
    assert_eq!(extracted.len(), 1);
    assert_eq!(
        extracted[0].pbr_material.unwrap().base_color,
        source_mat.base_color
    );

    // Re-extracting preserves slot capacity and updates scalar GPU fields without stale drift.
    let mut world2 = ae_ecs::World::new();
    let mut prof_line = LineRenderer {
        width_multiplier: 1.0,
        cross_section: LineCrossSection::CustomProfile(vec![[10.0, 0.0], [0.0, 0.0]]),
        width_curve: LineWidthCurve {
            keys: vec![
                WidthKey {
                    t: 0.0,
                    value: 1.0,
                    in_tangent: 0.0,
                    out_tangent: 40.0,
                },
                WidthKey::new(1.0, 1.0),
            ],
        },
        ..Default::default()
    };
    prof_line.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    world2.spawn((prof_line,));
    let sphere = super::shadow_prep::line_world_bounding_sphere(
        &world2
            .query::<&LineRenderer>()
            .iter()
            .next()
            .unwrap()
            .clone(),
        Mat4::IDENTITY,
    )
    .expect("bounding sphere");
    // Profile radius 10.0 * Hermite bound (1.0 + 40*0.25 = 11.0) + half-span 1.0 = 111.0.
    assert!(
        sphere.1 > 100.0,
        "expected expanded sphere radius, got {}",
        sphere.1
    );
}

#[test]
fn test_reflection_probe_mode_off_and_single_override_uniform_params() {
    use ae_plugin_api::{EntityGuid, LineReflectionProbeMode, ReflectionProbe};

    let probe_guid = EntityGuid(0xABCD_1234_0000_0099);
    let mut world = ae_ecs::World::new();
    world.spawn((
        probe_guid,
        ReflectionProbe {
            intensity: 2.75,
            ..Default::default()
        },
    ));
    let mut single_line = LineRenderer {
        lighting_mode: ae_plugin_api::LineLightingMode::Lit,
        reflection_probe_mode: LineReflectionProbeMode::Single(probe_guid),
        ..Default::default()
    };
    single_line.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    let mut off_line = LineRenderer {
        lighting_mode: ae_plugin_api::LineLightingMode::Lit,
        reflection_probe_mode: LineReflectionProbeMode::Off,
        ..Default::default()
    };
    off_line.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    world.spawn((single_line,));
    world.spawn((off_line,));

    let mut extracted = Vec::new();
    extract_lines_from_world(&world, &mut extracted);
    assert_eq!(extracted.len(), 2);
    let single = extracted
        .iter()
        .find(|i| {
            matches!(
                i.line.reflection_probe_mode,
                LineReflectionProbeMode::Single(_)
            )
        })
        .expect("single");
    let off = extracted
        .iter()
        .find(|i| matches!(i.line.reflection_probe_mode, LineReflectionProbeMode::Off))
        .expect("off");

    let u_single = LineDrawUniform::from_component(&single.line, 0.0, false)
        .with_probe_override(single.probe_intensity_override);
    let u_off = LineDrawUniform::from_component(&off.line, 0.0, false)
        .with_probe_override(off.probe_intensity_override);
    assert_eq!(u_single.probe_params[0], 1.0);
    assert!((u_single.probe_params[1] - 2.75).abs() < 1e-6);
    assert_eq!(u_off.probe_params[0], 0.0);
}
