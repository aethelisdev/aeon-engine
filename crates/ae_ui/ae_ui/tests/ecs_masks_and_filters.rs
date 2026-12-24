// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end GPU pixel verification from ECS UI components (`UiMask`, `UiFilterStack`,
//! `UiCanvasGroup`, `UiRenderTransform`) through `UiLayoutSolver` + `build_resolved_draw_stream`
//! into `UnifiedUiRenderer`, plus explicit 45-degree rotated SDF mask and `BackdropFilter` color
//! grading pixel assertions (`U4.2a`).

#[path = "support/gpu.rs"]
mod gpu;

use gpu::{HeadlessGpu, OffscreenTarget, pixel_at, try_create_headless_gpu};

use ae_ecs::World;
use ae_plugin_api::{
    Parent, UiAnchor, UiCanvas, UiCanvasGroup, UiElement, UiFilterOp, UiFilterStack,
    UiLayoutDirection, UiMask, UiMaskShape, UiPanel, UiRect, UiRenderTransform,
};
use ae_ui::UnifiedUiRenderer;
use ae_ui::core::UiQualityTier;
use ae_ui::core::layout_solver::{SafeAreaInsets, UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::core::traits::MonospaceMockTextMeasurer;
use ae_ui::reactive::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
    UiDrawStreamContext, build_resolved_draw_stream,
};
use ae_ui::unified_renderer::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderTargetSpec,
};

fn render_stream(
    gpu: &HeadlessGpu,
    renderer: &mut UnifiedUiRenderer,
    target: &OffscreenTarget,
    stream: ResolvedUiDrawStream,
) -> ae_ui::unified_renderer::UiRenderReport {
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
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [target.width, target.height],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::High,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("pass plan validates and renders");
    gpu.queue.submit(Some(encoder.finish()));
    report
}

fn solid_quad(node_bits: u64, rect: UiRect, color: [f32; 4]) -> ResolvedUiDrawItem {
    ResolvedUiDrawItem::Quad {
        node_bits,
        guid: None,
        z_index: 0,
        quad: ResolvedUiQuad {
            rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color,
            border_color: [0.0; 4],
            border_width: 0.0,
            corner_radius: 0.0,
            texture_id: None,
        },
    }
}

#[test]
fn rotated_mask_clips_at_45_degree_diamond_tip_and_cuts_axis_corner() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 160, 160);

    // 80x80 square [40..120, 40..120] rotated 45 deg around (80, 80).
    // Diamond extent reaches top tip y = 80 - 40*sqrt(2) ~= 23.4, while corner (46, 46)
    // satisfies |46-80| + |46-80| = 68 > 56.57 and MUST be clipped out!
    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 1,
        guid: None,
        alpha: 1.0,
        isolated: false,
        bounds: UiRect::new(40.0, 40.0, 120.0, 120.0),
        transform: UiRenderTransform {
            rotation_deg: 45.0,
            pivot: [0.5, 0.5],
            ..Default::default()
        },
        filters: Vec::new(),
        blend_mode: *b"norm",
    });
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 1,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(40.0, 40.0, 120.0, 120.0),
            corner_radius: 0.0,
            shape: UiMaskShape::Rect,
        },
    });
    stream.items.push(ResolvedUiDrawItem::PopLayer);
    stream.items.push(solid_quad(
        2,
        UiRect::new(0.0, 0.0, 160.0, 160.0),
        [1.0, 1.0, 1.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopClip);

    render_stream(&gpu, &mut renderer, &target, stream);
    let pixels = target.read_pixels(&gpu.device, &gpu.queue);

    // Inside upper 45-degree diamond tip (outside unrotated [40..120]) -> MUST be white!
    let diamond_tip = pixel_at(&pixels, 160, 80, 30);
    assert!(
        diamond_tip[0] > 240 && diamond_tip[1] > 240 && diamond_tip[2] > 240,
        "rotated diamond tip (80,30) should be white, got {:?}",
        diamond_tip
    );
    // Inside unrotated [40..120] corner (46, 46), outside 45-deg rotated square -> MUST be black!
    let cut_corner = pixel_at(&pixels, 160, 46, 46);
    assert!(
        cut_corner[0] < 5 && cut_corner[1] < 5 && cut_corner[2] < 5,
        "rotated corner (46,46) should be clipped black, got {:?}",
        cut_corner
    );
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn contrast_and_graded_backdrop_filter_produce_expected_pixels() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 160, 128);

    let mut stream = ResolvedUiDrawStream::default();
    // Left half [0..80, 0..128]: pure bright red background, topped by sharp graded BackdropFilter
    // (blur_radius = 0.0, brightness = 0.5, saturate = 0.0) over [10..70, 10..118].
    stream.items.push(solid_quad(
        1,
        UiRect::new(0.0, 0.0, 80.0, 128.0),
        [1.0, 0.0, 0.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 2,
        guid: None,
        alpha: 1.0,
        isolated: false,
        bounds: UiRect::new(10.0, 10.0, 70.0, 118.0),
        transform: UiRenderTransform::default(),
        filters: vec![UiFilterOp::BackdropFilter {
            blur_radius: 0.0,
            brightness: 0.5,
            contrast: 1.0,
            saturate: 0.0,
        }],
        blend_mode: *b"norm",
    });
    stream.items.push(ResolvedUiDrawItem::PopLayer);

    // Right half [90..150, 16..112]: Contrast(2.0) over [0.75, 0.25, 0.5, 1.0] -> [1.0, 0.0, 0.5]
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 3,
        guid: None,
        alpha: 1.0,
        isolated: true,
        bounds: UiRect::new(90.0, 16.0, 150.0, 112.0),
        transform: UiRenderTransform::default(),
        filters: vec![UiFilterOp::Contrast(2.0)],
        blend_mode: *b"norm",
    });
    stream.items.push(solid_quad(
        4,
        UiRect::new(90.0, 16.0, 150.0, 112.0),
        [0.75, 0.25, 0.5, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopLayer);

    render_stream(&gpu, &mut renderer, &target, stream);
    let pixels = target.read_pixels(&gpu.device, &gpu.queue);

    // Pure red (1,0,0) * brightness 0.5 desaturated via Rec.709 (0.2126 * 0.5 * 255 = ~27) -> neutral gray!
    let graded = pixel_at(&pixels, 160, 40, 64);
    assert!(
        (i16::from(graded[0]) - i16::from(graded[1])).abs() <= 2
            && (i16::from(graded[1]) - i16::from(graded[2])).abs() <= 2
            && (i16::from(graded[0]) - 27).abs() <= 4,
        "expected graded gray backdrop (~27,27,27), got {:?}",
        graded
    );

    // Uncovered red border [4, 4] remains untouched pure red
    let border_red = pixel_at(&pixels, 160, 4, 4);
    assert!(border_red[0] > 240 && border_red[1] < 5);

    // Contrast(2.0) of (0.75, 0.25, 0.5) => (1.0, 0.0, 0.5) => ~[255, 0, 128]
    let contrasted = pixel_at(&pixels, 160, 120, 64);
    assert!(
        contrasted[0] > 245 && contrasted[1] <= 3 && (i16::from(contrasted[2]) - 128).abs() <= 4,
        "expected high-contrast [~255, 0, ~128], got {:?}",
        contrasted
    );
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn ecs_end_to_end_isolated_group_and_rotated_non_isolated_alpha_do_not_double_multiply() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 240, 140);

    let mut world = World::new();
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = world.spawn((UiCanvas::default(),));

    // 1. Left: isolated UiCanvasGroup (alpha = 0.5) + UiMask + two overlapping child panels
    let group = world.spawn((
        Parent(canvas),
        UiElement {
            anchor_min: [0.0, 0.0],
            anchor_max: [0.0, 0.0],
            pivot: [0.0, 0.0],
            anchored_position: [10.0, 10.0],
            size_delta: [100.0, 100.0],
            alpha: 1.0,
            ..Default::default()
        },
        UiCanvasGroup {
            alpha: 0.5,
            isolated_layer: true,
            ..Default::default()
        },
        UiMask {
            shape: UiMaskShape::RoundedRect,
            corner_radius: 10.0,
            padding: 0.0,
        },
        UiFilterStack {
            ops: vec![UiFilterOp::Brightness(1.0)],
        },
    ));
    let _child_a = world.spawn((
        Parent(group),
        UiElement::from_anchor(UiAnchor::TopLeft, [35.0, 50.0], [70.0, 80.0]),
        UiPanel {
            background_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    ));
    let _child_b = world.spawn((
        Parent(group),
        UiElement::from_anchor(UiAnchor::TopLeft, [65.0, 50.0], [70.0, 80.0]),
        UiPanel {
            background_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    ));

    // 2. Right: rotated non-isolated panel with alpha = 0.5 (MUST produce ~128, NOT alpha^2 ~64!)
    let _rotated_single = world.spawn((
        Parent(canvas),
        UiElement {
            anchor_min: [0.0, 0.0],
            anchor_max: [0.0, 0.0],
            pivot: [0.5, 0.5],
            anchored_position: [180.0, 70.0],
            size_delta: [60.0, 60.0],
            alpha: 0.5,
            ..Default::default()
        },
        UiRenderTransform {
            rotation_deg: 20.0,
            pivot: [0.5, 0.5],
            ..Default::default()
        },
        UiPanel {
            background_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    ));

    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 240.0, 140.0),
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: UiLayoutDirection::default(),
            text_measurer: &measurer,
        },
    );
    let stream = build_resolved_draw_stream(&world, &solved, &UiDrawStreamContext::new(&measurer));
    render_stream(&gpu, &mut renderer, &target, stream);
    let pixels = target.read_pixels(&gpu.device, &gpu.queue);

    // Left overlapping isolated group: uniform [128, 128, 128] across seam
    let single_px = pixel_at(&pixels, 240, 22, 60);
    let overlap_px = pixel_at(&pixels, 240, 60, 60);
    assert!(
        (i16::from(single_px[0]) - 128).abs() <= 3 && single_px == overlap_px,
        "ECS isolated group overdraw failed: single={:?}, overlap={:?}",
        single_px,
        overlap_px
    );
    // Right rotated non-isolated half-alpha quad MUST be ~128 (proving no double alpha^2 multiply!)
    let rot_px = pixel_at(&pixels, 240, 180, 70);
    assert!(
        (i16::from(rot_px[0]) - 128).abs() <= 3,
        "rotated non-isolated alpha=0.5 should be ~128 (not ~64), got {:?}",
        rot_px
    );
    assert!(pollster::block_on(guard.pop()).is_none());
}

fn make_circle_alpha_texture(size: u32, radius: f32) -> Vec<u8> {
    let mut rgba = vec![0_u8; (size * size * 4) as usize];
    let center = (size as f32) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 + 0.5) - center;
            let dy = (y as f32 + 0.5) - center;
            let inside = (dx * dx + dy * dy).sqrt() <= radius;
            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = 255;
            rgba[idx + 1] = 255;
            rgba[idx + 2] = 255;
            rgba[idx + 3] = if inside { 255 } else { 0 };
        }
    }
    rgba
}

#[test]
fn outer_hard_stencil_clips_isolated_layer_blur_and_drop_shadow_without_leak() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    // 80x80 alpha texture with crisp radius-24 circle (centered at 40,40 -> 80,80 in target coords).
    let mask_rgba = make_circle_alpha_texture(80, 24.0);
    renderer
        .register_rgba8_texture(&gpu.device, &gpu.queue, 202, 80, 80, &mask_rgba)
        .expect("register circle mask texture");
    let target = OffscreenTarget::new(&gpu.device, 160, 160);

    let mut stream = ResolvedUiDrawStream::default();
    // Outer hard AlphaTexture stencil mask over [40..120, 40..120] (circle radius = 24 around 80,80).
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 1,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(40.0, 40.0, 120.0, 120.0),
            corner_radius: 0.0,
            shape: UiMaskShape::AlphaTexture {
                texture_id: 202,
                threshold: Some(0.5),
                inverted: false,
                feather_px: 0.0,
            },
        },
    });
    // Inner isolated layer whose Blur(12) + red DropShadow(+12,+12) would spill past radius 24
    // into corners of the [40..120] scissor box if composite ignored outer stencil_ref.
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 2,
        guid: None,
        alpha: 1.0,
        isolated: true,
        bounds: UiRect::new(40.0, 40.0, 120.0, 120.0),
        transform: UiRenderTransform::default(),
        filters: vec![
            UiFilterOp::Blur(12.0),
            UiFilterOp::DropShadow {
                offset: [12.0, 12.0],
                blur_radius: 8.0,
                color: [1.0, 0.0, 0.0, 1.0],
            },
        ],
        blend_mode: *b"norm",
    });
    stream.items.push(solid_quad(
        3,
        UiRect::new(40.0, 40.0, 120.0, 120.0),
        [1.0, 1.0, 1.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopLayer);
    stream.items.push(ResolvedUiDrawItem::PopClip);
    // Post-pop blue indicator outside mask confirms stencil_ref returned to 0 cleanly.
    stream.items.push(solid_quad(
        4,
        UiRect::new(136.0, 136.0, 152.0, 152.0),
        [0.0, 0.0, 1.0, 1.0],
    ));

    let report = render_stream(&gpu, &mut renderer, &target, stream);
    assert_eq!(report.isolated_layer_count, 1);
    assert_eq!(report.layer_composite_count, 1);

    let pixels = target.read_pixels(&gpu.device, &gpu.queue);
    let center = pixel_at(&pixels, 160, 80, 80);
    assert!(
        center[0] > 200 && center[1] > 200 && center[2] > 200,
        "isolated layer center inside circle stencil should be white, got {:?}",
        center
    );
    // Inside [40..120] scissor box, outside radius-24 circle: dist(104,104 to 80,80) = 33.9 > 24.
    let leak_shadow = pixel_at(&pixels, 160, 104, 104);
    assert!(
        leak_shadow[0] < 5 && leak_shadow[1] < 5 && leak_shadow[2] < 5,
        "outer stencil must clip DropShadow/Blur bleed at (104,104), got {:?}",
        leak_shadow
    );
    let leak_blur = pixel_at(&pixels, 160, 58, 58);
    assert!(
        leak_blur[0] < 5 && leak_blur[1] < 5 && leak_blur[2] < 5,
        "outer stencil must clip Blur bleed at (58,58), got {:?}",
        leak_blur
    );
    let post_pop = pixel_at(&pixels, 160, 144, 144);
    assert!(
        post_pop[2] > 240 && post_pop[0] < 5 && post_pop[1] < 5,
        "post-pop blue quad should render cleanly, got {:?}",
        post_pop
    );
    assert!(pollster::block_on(guard.pop()).is_none());
}
