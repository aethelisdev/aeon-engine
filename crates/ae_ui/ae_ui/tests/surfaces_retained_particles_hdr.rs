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
