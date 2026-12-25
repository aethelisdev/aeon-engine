// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless `wgpu` integration tests verifying `U4.2c`: external `ExternalTextureId` binding &
//! slot reuse, `UiRetainedLayer` offscreen cache hits/invalidations, deterministic UI particles
//! bounded by `UiQualityTier`, and HDR `Rgba16Float` paper-white / wide-gamut output.

#[path = "support/gpu.rs"]
mod gpu;

use std::collections::BTreeMap;

use ae_ecs::World;
use ae_plugin_api::{
    ExternalTextureId, Parent, UiCanvas, UiElement, UiLayoutDirection, UiParticleEmitter, UiRect,
    UiRenderTargetSurface, UiRetainedLayer, UiSurfaceFitMode,
};
use ae_ui::core::{
    MonospaceMockTextMeasurer, SafeAreaInsets, UiColorGamut, UiHdrConfig, UiLayoutSolveContext,
    UiLayoutSolver, UiParticlePool, UiQualityTier,
};
use ae_ui::reactive::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad, UiDrawStreamContext,
    build_resolved_draw_stream,
};
use ae_ui::unified_renderer::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderReport, UiRenderTargetSpec,
    UnifiedUiRenderer,
};
use gpu::{HeadlessGpu, OffscreenTarget, pixel_at, try_create_headless_gpu};

fn render_stream(
    renderer: &mut UnifiedUiRenderer,
    gpu: &HeadlessGpu,
    target: &OffscreenTarget,
    format: wgpu::TextureFormat,
    stream: ResolvedUiDrawStream,
    tier: UiQualityTier,
    hdr: UiHdrConfig,
) -> UiRenderReport {
    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [target.width as f32, target.height as f32],
        },
    });
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let report = renderer
        .prepare_and_render(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &snapshot,
            UiRenderTargetSpec {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: format,
                depth_view: None,
                target_size: [target.width, target.height],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::TRANSPARENT),
                quality_tier: tier,
                hdr,
            },
        )
        .expect("pass split validation must succeed");
    gpu.queue.submit(Some(encoder.finish()));
    report
}

fn create_solid_rgba_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba_top: [u8; 4],
    rgba_bottom: [u8; 4],
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ae_ui_test_external_surface"),
        size: wgpu::Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bytes = [
        rgba_top[0],
        rgba_top[1],
        rgba_top[2],
        rgba_top[3],
        rgba_top[0],
        rgba_top[1],
        rgba_top[2],
        rgba_top[3],
        rgba_bottom[0],
        rgba_bottom[1],
        rgba_bottom[2],
        rgba_bottom[3],
        rgba_bottom[0],
        rgba_bottom[1],
        rgba_bottom[2],
        rgba_bottom[3],
    ];
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(2),
        },
        wgpu::Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 1,
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exp = ((bits >> 10) & 0x1F) as i32;
    let mant = (bits & 0x03FF) as u32;
    if exp == 0 {
        let val = (mant as f32) * 2.0_f32.powi(-24);
        return if sign == 1 { -val } else { val };
    }
    if exp == 0x1F {
        return if mant == 0 {
            if sign == 1 {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            }
        } else {
            f32::NAN
        };
    }
    let val = (1.0 + (mant as f32) / 1024.0) * 2.0_f32.powi(exp - 15);
    if sign == 1 { -val } else { val }
}

fn read_rgba16f_pixel(bytes: &[u8], width: u32, x: u32, y: u32) -> [f32; 4] {
    let off = ((y * width + x) * 8) as usize;
    let r = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
    let g = u16::from_le_bytes([bytes[off + 2], bytes[off + 3]]);
    let b = u16::from_le_bytes([bytes[off + 4], bytes[off + 5]]);
    let a = u16::from_le_bytes([bytes[off + 6], bytes[off + 7]]);
    [f16_to_f32(r), f16_to_f32(g), f16_to_f32(b), f16_to_f32(a)]
}

#[test]
fn exit_gate_external_texture_surface_bind_flip_and_slot_reuse() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 64, 64);

    let (_tex_a, view_a) = create_solid_rgba_view(
        &gpu.device,
        &gpu.queue,
        [0, 255, 255, 255],
        [255, 0, 255, 255],
    );
    let id_a = ExternalTextureId(777);
    let slot_a = renderer.register_external_surface(&gpu.device, id_a, &view_a, [2, 2]);
    let slots_before = renderer.texture_snapshot().total_slots();

    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let _surface_ent = world.spawn((
        Parent(canvas),
        UiElement {
            anchor_min: [0.0, 0.0],
            anchor_max: [1.0, 1.0],
            ..Default::default()
        },
        UiRenderTargetSurface {
            texture_id: id_a,
            source_extent: [2, 2],
            flip_y: true,
            fit_mode: UiSurfaceFitMode::Stretch,
            ..Default::default()
        },
    ));
    let mut solver = UiLayoutSolver::new();
    let measurer = MonospaceMockTextMeasurer::default();
    let solved = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 64.0, 64.0),
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: UiLayoutDirection::default(),
            text_measurer: &measurer,
        },
    );
    let stream = build_resolved_draw_stream(&world, &solved, &UiDrawStreamContext::new(&measurer));
    render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba8Unorm,
        stream,
        UiQualityTier::High,
        UiHdrConfig::SDR_IDENTITY,
    );
    let px = target.read_pixels(&gpu.device, &gpu.queue);
    // flip_y puts bottom magenta row at top and top cyan row at bottom.
    assert_eq!(pixel_at(&px, 64, 32, 4), [255, 0, 255, 255]);
    assert_eq!(pixel_at(&px, 64, 32, 60), [0, 255, 255, 255]);

    // Unregistering and registering a new external surface reuses the exact dense slot index.
    assert!(renderer.unregister_external_surface(&gpu.device, id_a));
    assert!(!renderer.unregister_external_surface(&gpu.device, id_a));
    let (_tex_b, view_b) =
        create_solid_rgba_view(&gpu.device, &gpu.queue, [0, 200, 0, 255], [0, 200, 0, 255]);
    let id_b = ExternalTextureId(888);
    let slot_b = renderer.register_external_surface(&gpu.device, id_b, &view_b, [2, 2]);
    assert_eq!(slot_a, slot_b);
    assert_eq!(renderer.texture_snapshot().total_slots(), slots_before);
}

#[test]
fn exit_gate_retained_layer_cache_reuse_invalidation_and_dirty_flags() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 64, 64);

    let make_stream = |color: [f32; 4], cache_key: u64, force_dirty: bool| {
        let mut s = ResolvedUiDrawStream::default();
        s.items.push(ResolvedUiDrawItem::PushRetainedLayer {
            node_bits: 101,
            cache_key,
            bounds: UiRect::new(0.0, 0.0, 64.0, 64.0),
            force_dirty,
            render_every_n_frames: 0,
        });
        s.items.push(ResolvedUiDrawItem::Quad {
            node_bits: 102,
            guid: None,
            z_index: 0,
            quad: ResolvedUiQuad {
                rect: UiRect::new(8.0, 8.0, 56.0, 56.0),
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color,
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 0.0,
                texture_id: None,
            },
        });
        s.items.push(ResolvedUiDrawItem::PopRetainedLayer);
        s
    };

    let r1 = render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba8Unorm,
        make_stream([1.0, 0.0, 0.0, 1.0], 1, false),
        UiQualityTier::High,
        UiHdrConfig::SDR_IDENTITY,
    );
    assert_eq!(r1.retained_cache_misses, 1);
    assert_eq!(r1.retained_cache_hits, 0);
    assert_eq!(renderer.retained_cache_count(), 1);
    assert_eq!(
        pixel_at(&target.read_pixels(&gpu.device, &gpu.queue), 64, 32, 32),
        [255, 0, 0, 255]
    );

    // Identical second frame hits retained cache without re-rasterizing the subtree.
    let r2 = render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba8Unorm,
        make_stream([1.0, 0.0, 0.0, 1.0], 1, false),
        UiQualityTier::High,
        UiHdrConfig::SDR_IDENTITY,
    );
    assert_eq!(r2.retained_cache_misses, 0);
    assert_eq!(r2.retained_cache_hits, 1);
    assert_eq!(
        pixel_at(&target.read_pixels(&gpu.device, &gpu.queue), 64, 32, 32),
        [255, 0, 0, 255]
    );

    // Content color change invalidates fingerprint cleanly.
    let r3 = render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba8Unorm,
        make_stream([0.0, 0.0, 1.0, 1.0], 1, false),
        UiQualityTier::High,
        UiHdrConfig::SDR_IDENTITY,
    );
    assert_eq!(r3.retained_cache_misses, 1);
    assert_eq!(r3.retained_cache_hits, 0);
    assert_eq!(
        pixel_at(&target.read_pixels(&gpu.device, &gpu.queue), 64, 32, 32),
        [0, 0, 255, 255]
    );

    // Explicit force_dirty invalidates unchanged content.
    let r4 = render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba8Unorm,
        make_stream([0.0, 0.0, 1.0, 1.0], 1, true),
        UiQualityTier::High,
        UiHdrConfig::SDR_IDENTITY,
    );
    assert_eq!(r4.retained_cache_misses, 1);

    // Changing domain cache_key invalidates unchanged content.
    let r5 = render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba8Unorm,
        make_stream([0.0, 0.0, 1.0, 1.0], 2, false),
        UiQualityTier::High,
        UiHdrConfig::SDR_IDENTITY,
    );
    assert_eq!(r5.retained_cache_misses, 1);
    let _ = UiRetainedLayer::default();
}

#[test]
fn exit_gate_ui_particles_render_and_respect_quality_budget() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 64, 64);

    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let emitter = UiParticleEmitter {
        emission_rate: 100.0,
        max_particles: 16,
        lifetime_range: [2.0, 2.0],
        initial_speed_range: [0.0, 0.0],
        gravity: [0.0, 0.0],
        size_range: [12.0, 12.0],
        start_color: [1.0, 0.5, 0.0, 1.0],
        end_color: [1.0, 0.5, 0.0, 1.0],
        ..Default::default()
    };
    let ent = world.spawn((
        Parent(canvas),
        UiElement {
            anchor_min: [0.0, 0.0],
            anchor_max: [1.0, 1.0],
            ..Default::default()
        },
        emitter,
    ));
    let mut pool = UiParticlePool::new();
    assert!(pool.step(0.1, &emitter, [32.0, 32.0], 16) > 0);
    let mut pools = BTreeMap::new();
    pools.insert(ent, &pool);

    let mut solver = UiLayoutSolver::new();
    let measurer = MonospaceMockTextMeasurer::default();
    let solved = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 64.0, 64.0),
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: UiLayoutDirection::default(),
            text_measurer: &measurer,
        },
    );

    let mut ctx_ultra = UiDrawStreamContext::new(&measurer);
    ctx_ultra.particle_pools = Some(&pools);
    ctx_ultra.max_particles_budget = 64;
    let stream_ultra = build_resolved_draw_stream(&world, &solved, &ctx_ultra);
    assert!(stream_ultra.quad_count > 0);
    render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba8Unorm,
        stream_ultra,
        UiQualityTier::Ultra,
        UiHdrConfig::SDR_IDENTITY,
    );
    let px = pixel_at(&target.read_pixels(&gpu.device, &gpu.queue), 64, 32, 32);
    assert_eq!(px[0], 255);
    assert!((127..=128).contains(&px[1]), "px={px:?}");
    assert_eq!(px[2], 0);
    assert_eq!(px[3], 255);

    let mut ctx_low = UiDrawStreamContext::new(&measurer);
    ctx_low.particle_pools = Some(&pools);
    ctx_low.max_particles_budget = 0;
    let stream_low = build_resolved_draw_stream(&world, &solved, &ctx_low);
    assert_eq!(stream_low.quad_count, 0);
}

#[test]
fn exit_gate_hdr_scrgb_paper_white_wide_gamut_and_pq_output() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target =
        OffscreenTarget::new_with_format(&gpu.device, 32, 32, wgpu::TextureFormat::Rgba16Float);

    let solid_stream = |color: [f32; 4]| {
        let mut s = ResolvedUiDrawStream::default();
        s.items.push(ResolvedUiDrawItem::Quad {
            node_bits: 1,
            guid: None,
            z_index: 0,
            quad: ResolvedUiQuad {
                rect: UiRect::new(0.0, 0.0, 32.0, 32.0),
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color,
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 0.0,
                texture_id: None,
            },
        });
        s
    };

    // 1. SDR identity preserves exact 1.0 linear output.
    render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba16Float,
        solid_stream([1.0, 1.0, 1.0, 1.0]),
        UiQualityTier::High,
        UiHdrConfig::SDR_IDENTITY,
    );
    let sdr = read_rgba16f_pixel(
        &target.read_raw_bytes(&gpu.device, &gpu.queue, 8),
        32,
        16,
        16,
    );
    assert!((sdr[0] - 1.0).abs() < 0.01);

    // 2. scRGB 203 nits scales paper white linearly to 203 / 80 = 2.5375.
    render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba16Float,
        solid_stream([1.0, 1.0, 1.0, 1.0]),
        UiQualityTier::High,
        UiHdrConfig::hdr_scrgb(203.0, UiColorGamut::Srgb),
    );
    let scrgb = read_rgba16f_pixel(
        &target.read_raw_bytes(&gpu.device, &gpu.queue, 8),
        32,
        16,
        16,
    );
    assert!((scrgb[0] - 2.5375).abs() < 0.02, "scrgb={scrgb:?}");
    assert!((scrgb[1] - 2.5375).abs() < 0.02);

    // 3. Display P3 mapping of sRGB red (scaled by 2.5375).
    render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba16Float,
        solid_stream([1.0, 0.0, 0.0, 1.0]),
        UiQualityTier::High,
        UiHdrConfig::hdr_scrgb(203.0, UiColorGamut::DisplayP3),
    );
    let p3 = read_rgba16f_pixel(
        &target.read_raw_bytes(&gpu.device, &gpu.queue, 8),
        32,
        16,
        16,
    );
    assert!((p3[0] - 0.8225 * 2.5375).abs() < 0.03, "p3={p3:?}");
    assert!((p3[1] - 0.0332 * 2.5375).abs() < 0.02, "p3={p3:?}");
    assert!((p3[2] - 0.0171 * 2.5375).abs() < 0.02, "p3={p3:?}");

    // 4. ST 2084 PQ Rec.2020 203-nit white (~0.5807).
    render_stream(
        &mut renderer,
        &gpu,
        &target,
        wgpu::TextureFormat::Rgba16Float,
        solid_stream([1.0, 1.0, 1.0, 1.0]),
        UiQualityTier::High,
        UiHdrConfig::hdr_pq(203.0, 1000.0, UiColorGamut::Rec2020),
    );
    let pq = read_rgba16f_pixel(
        &target.read_raw_bytes(&gpu.device, &gpu.queue, 8),
        32,
        16,
        16,
    );
    assert!((pq[0] - 0.5807).abs() < 0.01, "pq={pq:?}");
}

fn create_split_green_red_target(
    gpu: &HeadlessGpu,
    width: u32,
    height: u32,
    green_height: u32,
) -> OffscreenTarget {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ae_ui_split_target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut rows = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let px: [u8; 4] = if y < green_height {
            [0, 255, 0, 255]
        } else {
            [255, 0, 0, 255]
        };
        for _ in 0..width {
            rows.extend_from_slice(&px);
        }
    }
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &rows,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    OffscreenTarget {
        texture,
        view,
        width,
        height,
    }
}

#[test]
fn live_viewport_external_surface_registers_resizes_and_unregisters() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut pass = ae_ui::UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);
    let live_id = ae_ui::LIVE_VIEWPORT_SURFACE_ID;
    assert_eq!(pass.external_surface_mirror_extent(live_id), None);

    let spawn_live_surface = |world: &mut World, extent: [u32; 2]| {
        let canvas = world.spawn((UiCanvas::default(),));
        let surface = world.spawn((
            Parent(canvas),
            UiElement {
                anchor_min: [0.0, 0.0],
                anchor_max: [0.5, 0.5],
                ..Default::default()
            },
            UiRenderTargetSurface {
                texture_id: live_id,
                source_extent: extent,
                fit_mode: UiSurfaceFitMode::Stretch,
                ..Default::default()
            },
        ));
        (canvas, surface)
    };

    // 1. Register + copy-before-UI-pass pixel readback on 32x32 target (top half green, bottom red).
    let mut world = World::new();
    let (canvas_ent, surface_ent) = spawn_live_surface(&mut world, [32, 32]);
    let target_32 = create_split_green_red_target(&gpu, 32, 32, 16);
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let report = pass
        .render_world(
            &gpu.device,
            &gpu.queue,
            &mut enc,
            &world,
            ae_ui::RuntimeUiRenderTarget {
                color_view: &target_32.view,
                color_texture: Some(&target_32.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [32, 32],
                logical_size: [32.0, 32.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: UiHdrConfig::default(),
            },
        )
        .expect("live mirror render pass succeeds");
    gpu.queue.submit(Some(enc.finish()));
    assert!(report.is_some());
    assert_eq!(pass.external_surface_mirror_extent(live_id), Some([32, 32]));
    let pixels = target_32.read_pixels(&gpu.device, &gpu.queue);
    // Pixel (8, 12) lies on the green half of the target, inside the bottom half of the
    // 16x16 widget sampling the full mirror, so it must now be red (copied before UI pass).
    let sampled = pixel_at(&pixels, 32, 8, 12);
    assert!(
        sampled[0] > 200 && sampled[1] < 40,
        "expected copied bottom-half red at (8,12), got {sampled:?}"
    );

    // 2. Resize target to 48x24 recreates mirror extent cleanly and samples resized pixels.
    let target_48x24 = create_split_green_red_target(&gpu, 48, 24, 12);
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    pass.render_world(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        &world,
        ae_ui::RuntimeUiRenderTarget {
            color_view: &target_48x24.view,
            color_texture: Some(&target_48x24.texture),
            color_format: wgpu::TextureFormat::Rgba8Unorm,
            depth_view: None,
            target_size: [48, 24],
            logical_size: [48.0, 24.0],
            scale_factor: 1.0,
            quality_tier: UiQualityTier::High,
            hdr: UiHdrConfig::default(),
        },
    )
    .expect("resized live mirror render succeeds");
    gpu.queue.submit(Some(enc.finish()));
    assert_eq!(pass.external_surface_mirror_extent(live_id), Some([48, 24]));
    let resized_pixels = target_48x24.read_pixels(&gpu.device, &gpu.queue);
    let resized_sampled = pixel_at(&resized_pixels, 48, 8, 9);
    assert!(
        resized_sampled[0] > 200 && resized_sampled[1] < 40,
        "expected resized copied bottom-half red at (8,9), got {resized_sampled:?}"
    );

    // 3. Explicit custom external ID stays intact when live mirror entity is despawned.
    let custom_id = ExternalTextureId(0xDEAD_BEEF);
    let (_custom_tex, custom_view) =
        create_solid_rgba_view(&gpu.device, &gpu.queue, [0, 0, 255, 255], [0, 0, 255, 255]);
    pass.register_external_surface(&gpu.device, custom_id, &custom_view, [2, 2]);
    let _ = world.despawn(surface_ent);
    let _ = world.despawn(canvas_ent);
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = pass.render_world(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        &world,
        ae_ui::RuntimeUiRenderTarget {
            color_view: &target_48x24.view,
            color_texture: Some(&target_48x24.texture),
            color_format: wgpu::TextureFormat::Rgba8Unorm,
            depth_view: None,
            target_size: [48, 24],
            logical_size: [48.0, 24.0],
            scale_factor: 1.0,
            quality_tier: UiQualityTier::High,
            hdr: UiHdrConfig::default(),
        },
    );
    gpu.queue.submit(Some(enc.finish()));
    assert_eq!(pass.external_surface_mirror_extent(live_id), None);
    assert!(pass.unregister_external_surface(&gpu.device, custom_id));
    assert!(!pass.unregister_external_surface(&gpu.device, custom_id));

    // 4. Negative boundary: active surface with 0x0 target_size skips allocation safely.
    let (canvas_ent, surface_ent) = spawn_live_surface(&mut world, [0, 0]);
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = pass.render_world(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        &world,
        ae_ui::RuntimeUiRenderTarget {
            color_view: &target_32.view,
            color_texture: Some(&target_32.texture),
            color_format: wgpu::TextureFormat::Rgba8Unorm,
            depth_view: None,
            target_size: [0, 0],
            logical_size: [0.0, 0.0],
            scale_factor: 1.0,
            quality_tier: UiQualityTier::High,
            hdr: UiHdrConfig::default(),
        },
    );
    gpu.queue.submit(Some(enc.finish()));
    assert_eq!(pass.external_surface_mirror_extent(live_id), None);
    let _ = world.despawn(surface_ent);
    let _ = world.despawn(canvas_ent);

    // 5. clear_external_surfaces drops both live mirror and explicit custom registrations.
    let _ = spawn_live_surface(&mut world, [32, 32]);
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = pass.render_world(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        &world,
        ae_ui::RuntimeUiRenderTarget {
            color_view: &target_32.view,
            color_texture: Some(&target_32.texture),
            color_format: wgpu::TextureFormat::Rgba8Unorm,
            depth_view: None,
            target_size: [32, 32],
            logical_size: [32.0, 32.0],
            scale_factor: 1.0,
            quality_tier: UiQualityTier::High,
            hdr: UiHdrConfig::default(),
        },
    );
    gpu.queue.submit(Some(enc.finish()));
    pass.register_external_surface(&gpu.device, custom_id, &custom_view, [2, 2]);
    assert_eq!(pass.external_surface_mirror_extent(live_id), Some([32, 32]));
    pass.clear_external_surfaces(&gpu.device);
    assert_eq!(pass.external_surface_mirror_extent(live_id), None);
    assert!(!pass.unregister_external_surface(&gpu.device, custom_id));
}
