// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen `wgpu` golden-image regression matrix (`SSIM` + pixel diff), optional
//! `wgpu::QuerySet` GPU timestamp profiler checks, and `UiQualityTier` budget warning tests.

#[path = "support/gpu.rs"]
mod gpu;

use ae_plugin_api::{
    UiGradient, UiGradientKind, UiGradientStop, UiMaskShape, UiRect, UiShadowLayer,
};
use ae_ui::core::{UiHdrConfig, UiQualityTier};
use ae_ui::reactive::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
};
use ae_ui::unified_renderer::{
    ImageCompareError, UiBudgetFrameSample, UiBudgetThresholds, UiBudgetWarningKind,
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiGpuTimestampProfiler,
    UiRenderTargetSpec, UnifiedUiRenderer, compare_rgba8_images, compute_elapsed_ms,
    evaluate_ui_budget,
};
use gpu::{OffscreenTarget, pixel_at, try_create_headless_gpu};

fn quad(rect: UiRect, color: [f32; 4], corner_radius: f32, border_w: f32) -> ResolvedUiDrawItem {
    ResolvedUiDrawItem::Quad {
        node_bits: 1,
        guid: None,
        z_index: 0,
        quad: ResolvedUiQuad {
            rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color,
            border_color: if border_w > 0.0 {
                [0.95, 0.96, 0.98, 1.0]
            } else {
                [0.0; 4]
            },
            border_width: border_w,
            corner_radius,
            texture_id: None,
        },
    }
}

fn render_scene_rgba8(
    gpu: &gpu::HeadlessGpu,
    renderer: &mut UnifiedUiRenderer,
    target: &OffscreenTarget,
    packets: Vec<UiFrameCanvasPacket>,
    tier: UiQualityTier,
) -> Vec<u8> {
    let mut snapshot = UiFrameSnapshot::new();
    for packet in packets {
        snapshot.push_canvas(packet);
    }
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let spec = UiRenderTargetSpec {
        color_view: &target.view,
        color_texture: Some(&target.texture),
        color_format: wgpu::TextureFormat::Rgba8Unorm,
        depth_view: None,
        target_size: [target.width, target.height],
        scale_factor: 1.0,
        clear_color: Some(wgpu::Color {
            r: 0.04,
            g: 0.05,
            b: 0.08,
            a: 1.0,
        }),
        quality_tier: tier,
        hdr: UiHdrConfig::default(),
    };
    renderer
        .prepare_and_render(&gpu.device, &gpu.queue, &mut encoder, &snapshot, spec)
        .expect("render scene");
    gpu.queue.submit(Some(encoder.finish()));
    target.read_pixels(&gpu.device, &gpu.queue)
}

#[test]
fn test_ssim_timestamp_math_and_quality_budget_warnings() {
    const W: u32 = 16;
    const H: u32 = 16;
    let white = vec![255_u8; (W * H * 4) as usize];
    let black = vec![0_u8; (W * H * 4) as usize];

    // Identical images yield exact SSIM == 1.0 and zero diff.
    let same = compare_rgba8_images(&white, &white, W, H, 0).expect("same ok");
    assert!((same.ssim - 1.0).abs() < 1e-12);
    assert_eq!(same.max_channel_diff, 0);
    assert_eq!(same.differing_pixels, 0);
    assert_eq!(same.mean_abs_error, 0.0);

    // Opposite images yield low SSIM and max channel delta == 255.
    let inv = compare_rgba8_images(&white, &black, W, H, 0).expect("inv ok");
    assert!(inv.ssim < 0.05);
    assert_eq!(inv.max_channel_diff, 255);
    assert_eq!(inv.differing_pixels, (W * H) as usize);

    // Subtle 1-LSB shift stays > 0.999 SSIM and zero differing pixels under tolerance 1.
    let mut shifted = white.clone();
    shifted[0] = 254;
    let subtle = compare_rgba8_images(&white, &shifted, W, H, 1).expect("subtle ok");
    assert!(subtle.ssim > 0.999);
    assert_eq!(subtle.differing_pixels, 0);

    // Negative / boundary cases rejected cleanly.
    assert_eq!(
        compare_rgba8_images(&[], &[], 0, 0, 0),
        Err(ImageCompareError::EmptyImage)
    );
    assert_eq!(
        compare_rgba8_images(&white, &white[..16], W, H, 0),
        Err(ImageCompareError::SizeMismatch)
    );

    // Timestamp period conversion sanitizes wraparound and non-finite inputs.
    assert!((compute_elapsed_ms(1000, 3500, 1000.0) - 2.5).abs() < 1e-9);
    assert_eq!(compute_elapsed_ms(5000, 1000, 1000.0), 0.0);
    assert_eq!(compute_elapsed_ms(0, 1000, f32::NAN), 0.0);
    assert_eq!(compute_elapsed_ms(0, 1000, -1.0), 0.0);

    // Clean High frame emits zero budget warnings.
    let high_cfg = UiBudgetThresholds::default_for(UiQualityTier::High);
    assert!(
        evaluate_ui_budget(
            &UiBudgetFrameSample {
                tier: UiQualityTier::High,
                gpu_frame_ms: 2.0,
                draw_calls: 18,
                atlas_evictions: 0,
                vram_bytes: 8 * 1024 * 1024,
            },
            &high_cfg,
        )
        .is_empty()
    );

    // Synthetic over-budget Low frame triggers all 4 warning categories.
    let low_cfg = UiBudgetThresholds::default_for(UiQualityTier::Low);
    let alerts = evaluate_ui_budget(
        &UiBudgetFrameSample {
            tier: UiQualityTier::Low,
            gpu_frame_ms: 4.5,
            draw_calls: 42,
            atlas_evictions: 9,
            vram_bytes: 24 * 1024 * 1024,
        },
        &low_cfg,
    );
    assert_eq!(alerts.len(), 4);
    for expected_kind in [
        UiBudgetWarningKind::GpuTimeExceeded,
        UiBudgetWarningKind::DrawCallExceeded,
        UiBudgetWarningKind::AtlasEvictionSpike,
        UiBudgetWarningKind::VramBudgetExceeded,
    ] {
        assert!(alerts.iter().any(|w| w.kind == expected_kind));
    }
}

#[test]
fn test_real_prepare_and_render_emits_budget_warnings() {
    let Some(gpu) = try_create_headless_gpu() else {
        let msg = "SKIPPED test_real_prepare_and_render_emits_budget_warnings: no headless wgpu adapter available";
        if std::env::var("REQUIRE_GPU_GOLDEN").is_ok_and(|v| v == "1") {
            panic!("{msg}");
        }
        log::warn!("{msg}");
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 96);

    // Build an intentionally fragmented Low-tier frame wrapping each quad in a distinct
    // rectangular scissor clip so batch coalescing cannot merge across scissor boundaries
    // (Low tier max_draw_calls = 24).
    let mut stream = ResolvedUiDrawStream::default();
    for i in 0..32_u32 {
        let x = ((i % 8) as f32) * 14.0;
        let y = ((i / 8) as f32) * 14.0;
        let bounds = UiRect::new(x, y, x + 12.0, y + 12.0);
        stream.items.push(ResolvedUiDrawItem::PushClip {
            node_bits: u64::from(i) * 2 + 1,
            clip: ResolvedUiClipRect {
                rect: bounds,
                corner_radius: 0.0,
                shape: UiMaskShape::Rect,
            },
        });
        stream
            .items
            .push(quad(bounds, [0.2, 0.5, 0.9, 1.0], 0.0, 0.0));
        stream.items.push(ResolvedUiDrawItem::PopClip);
    }

    let _ = render_scene_rgba8(
        &gpu,
        &mut renderer,
        &target,
        vec![UiFrameCanvasPacket {
            stream,
            projection: UiCanvasProjection::ScreenSpaceOverlay {
                logical_size: [128.0, 96.0],
            },
        }],
        UiQualityTier::Low,
    );
    let report = renderer.last_plan().report;
    let warnings = renderer.last_budget_warnings();
    assert!(
        warnings
            .iter()
            .any(|w| w.kind == UiBudgetWarningKind::DrawCallExceeded),
        "expected real prepare_and_render Low-tier frame to emit DrawCallExceeded (batch_count={}, slices={}, culled={}), got: {warnings:?}",
        report.batch_count,
        report.pass_slice_count,
        report.culled_empty_clip_items
    );
}

#[test]
fn test_headless_wgpu_golden_image_core_primitives_matrix() {
    let Some(gpu) = try_create_headless_gpu() else {
        let msg = "SKIPPED test_headless_wgpu_golden_image_core_primitives_matrix: no headless wgpu adapter available";
        if std::env::var("REQUIRE_GPU_GOLDEN").is_ok_and(|v| v == "1") {
            panic!("{msg}");
        }
        log::warn!("{msg}");
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 96);
    let mut profiler = UiGpuTimestampProfiler::new(&gpu.device, &gpu.queue, 8);
    profiler.reset_frame();

    // Scene A: rounded SDF card with crisp border.
    let mut stream_a = ResolvedUiDrawStream::default();
    stream_a.items.push(quad(
        UiRect::new(16.0, 16.0, 112.0, 80.0),
        [0.18, 0.56, 0.92, 1.0],
        12.0,
        2.0,
    ));

    // Scene B: nested rounded SDF clip mask over bright fill.
    let mut stream_b = ResolvedUiDrawStream::default();
    stream_b.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 10,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(24.0, 12.0, 104.0, 84.0),
            corner_radius: 20.0,
            shape: UiMaskShape::RoundedRect,
        },
    });
    stream_b.items.push(quad(
        UiRect::new(0.0, 0.0, 128.0, 96.0),
        [0.95, 0.42, 0.24, 1.0],
        0.0,
        0.0,
    ));
    stream_b.items.push(ResolvedUiDrawItem::PopClip);

    // Scene C: analytical gradient + outer box shadow.
    let mut stream_c = ResolvedUiDrawStream::default();
    stream_c.items.push(ResolvedUiDrawItem::BoxShadow {
        node_bits: 20,
        guid: None,
        z_index: 0,
        rect: UiRect::new(20.0, 18.0, 108.0, 78.0),
        corner_radius: 8.0,
        shadow: UiShadowLayer {
            offset: [0.0, 4.0],
            blur_radius: 8.0,
            spread: 1.0,
            color: [0.0, 0.0, 0.0, 0.8],
            inset: false,
        },
    });
    stream_c.items.push(ResolvedUiDrawItem::GradientQuad {
        node_bits: 21,
        guid: None,
        z_index: 1,
        rect: UiRect::new(20.0, 18.0, 108.0, 78.0),
        corner_radius: 8.0,
        border_color: [0.0; 4],
        border_width: 0.0,
        gradient: UiGradient {
            kind: UiGradientKind::Linear { angle_deg: 45.0 },
            stops: vec![
                UiGradientStop {
                    offset: 0.0,
                    color: [0.12, 0.85, 0.62, 1.0],
                },
                UiGradientStop {
                    offset: 1.0,
                    color: [0.24, 0.36, 0.96, 1.0],
                },
            ],
        },
    });

    // Scene D: dual sub-viewport split-screen scissor isolation.
    let mut d_left = ResolvedUiDrawStream {
        canvas_entity_bits: Some(1),
        sorting_order: 0,
        ..ResolvedUiDrawStream::default()
    };
    d_left.items.push(quad(
        UiRect::new(0.0, 0.0, 128.0, 96.0),
        [0.85, 0.20, 0.45, 1.0],
        0.0,
        0.0,
    ));
    let mut d_right = ResolvedUiDrawStream {
        canvas_entity_bits: Some(2),
        sorting_order: 1,
        ..ResolvedUiDrawStream::default()
    };
    d_right.items.push(quad(
        UiRect::new(0.0, 0.0, 64.0, 96.0),
        [0.16, 0.72, 0.88, 1.0],
        0.0,
        0.0,
    ));

    let full_proj = UiCanvasProjection::ScreenSpaceOverlay {
        logical_size: [128.0, 96.0],
    };
    let frames_a = (
        render_scene_rgba8(
            &gpu,
            &mut renderer,
            &target,
            vec![UiFrameCanvasPacket {
                stream: stream_a.clone(),
                projection: full_proj,
            }],
            UiQualityTier::High,
        ),
        render_scene_rgba8(
            &gpu,
            &mut renderer,
            &target,
            vec![UiFrameCanvasPacket {
                stream: stream_a,
                projection: full_proj,
            }],
            UiQualityTier::High,
        ),
    );
    let rep_a = compare_rgba8_images(&frames_a.0, &frames_a.1, 128, 96, 1).expect("cmp a");
    assert!(rep_a.ssim >= 0.9999 && rep_a.max_channel_diff <= 1);

    let frame_b = render_scene_rgba8(
        &gpu,
        &mut renderer,
        &target,
        vec![UiFrameCanvasPacket {
            stream: stream_b.clone(),
            projection: full_proj,
        }],
        UiQualityTier::High,
    );
    let frame_c = render_scene_rgba8(
        &gpu,
        &mut renderer,
        &target,
        vec![UiFrameCanvasPacket {
            stream: stream_c,
            projection: full_proj,
        }],
        UiQualityTier::High,
    );
    let frame_d = render_scene_rgba8(
        &gpu,
        &mut renderer,
        &target,
        vec![
            UiFrameCanvasPacket {
                stream: d_left,
                projection: UiCanvasProjection::SubViewportOverlay {
                    screen_size: [128.0, 96.0],
                    viewport_rect: UiRect::new(0.0, 0.0, 64.0, 96.0),
                },
            },
            UiFrameCanvasPacket {
                stream: d_right,
                projection: UiCanvasProjection::SubViewportOverlay {
                    screen_size: [128.0, 96.0],
                    viewport_rect: UiRect::new(64.0, 0.0, 128.0, 96.0),
                },
            },
        ],
        UiQualityTier::High,
    );

    // Concrete pixel spot-checks verify clip mask exclusion and split-screen scissor isolation.
    let b_outside = pixel_at(&frame_b, 128, 4, 4);
    let b_inside = pixel_at(&frame_b, 128, 64, 48);
    assert!(b_outside[0] < 40 && b_outside[1] < 40 && b_outside[2] < 60);
    assert!(b_inside[0] > 200 && b_inside[1] > 80);

    // Scene C: center pixel sits inside analytical linear gradient; bottom outer margin carries shadow.
    let c_center = pixel_at(&frame_c, 128, 64, 48);
    let c_outside = pixel_at(&frame_c, 128, 4, 4);
    assert!(c_center[1] > 110 || c_center[2] > 110);
    assert!(c_outside[0] < 40 && c_outside[1] < 40);

    let d_left_px = pixel_at(&frame_d, 128, 32, 48);
    let d_right_px = pixel_at(&frame_d, 128, 96, 48);
    assert!(d_left_px[0] > 180 && d_left_px[1] < 90);
    assert!(d_right_px[2] > 180 && d_right_px[0] < 90);

    // Cross-scene comparison proves SSIM genuinely discriminates distinct outputs.
    for other in [&frame_b, &frame_c, &frame_d] {
        let diff = compare_rgba8_images(&frames_a.0, other, 128, 96, 1).expect("cross cmp");
        assert!(diff.ssim < 0.95 && diff.differing_pixels > 100);
    }

    // Real GPU pass wrapped inside UiGpuTimestampProfiler + disk baseline golden comparisons.
    let mut prof_enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let mut snap = UiFrameSnapshot::new();
    snap.push_canvas(UiFrameCanvasPacket {
        stream: stream_b.clone(),
        projection: full_proj,
    });
    let slot = profiler.begin_pass(&mut prof_enc, "scene_profiler_pass");
    renderer
        .prepare_and_render(
            &gpu.device,
            &gpu.queue,
            &mut prof_enc,
            &snap,
            UiRenderTargetSpec {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [target.width, target.height],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::High,
                hdr: UiHdrConfig::default(),
            },
        )
        .expect("render profiled pass");
    if let Some(slot) = slot {
        profiler.end_pass(&mut prof_enc, slot);
        profiler.resolve(&mut prof_enc);
    }
    gpu.queue.submit(Some(prof_enc.finish()));
    profiler.begin_async_readback();
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    profiler.poll_readbacks();
    if profiler.is_supported() {
        let elapsed = profiler.last_elapsed_ms();
        assert!(
            elapsed.is_finite() && elapsed > 0.0,
            "expected positive GPU profiler elapsed ms on supported adapter, got: {elapsed}"
        );
    } else {
        log::warn!("SKIPPED GPU timestamp assertion: adapter does not expose timestamp queries");
    }

    let golden_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    for (name, pixels) in [
        ("scene_a.png", &frames_a.0),
        ("scene_b.png", &frame_b),
        ("scene_c.png", &frame_c),
        ("scene_d.png", &frame_d),
    ] {
        let p = golden_dir.join(name);
        if update {
            std::fs::create_dir_all(&golden_dir).expect("mkdir golden");
            let img = image::RgbaImage::from_raw(128, 96, pixels.clone()).expect("rgba");
            img.save(&p).expect("save golden");
        } else {
            let expected = image::open(&p)
                .unwrap_or_else(|e| panic!("missing checked-in golden '{}': {e}", p.display()))
                .to_rgba8();
            let g_diff =
                compare_rgba8_images(pixels, expected.as_raw(), 128, 96, 2).expect("cmp golden");
            assert!(
                g_diff.ssim >= 0.99,
                "Disk golden '{name}' regression: SSIM={} diff={}",
                g_diff.ssim,
                g_diff.differing_pixels
            );
        }
    }
}
