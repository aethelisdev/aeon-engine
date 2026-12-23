// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen `wgpu` pixel verification exit gate for `U4.2b`:
//! - Multi-stop `Linear`, `Radial`, and `Conic` gradients + rounded borders
//! - MTSDF & hinted bitmap (`<= 28px`) gradient text runs, shadow tint preservation & draw batching
//! - Analytical SDF outer box shadow, centered glow, and inset inner shadow clipping
//! - Concave SVG/Bezier `UiVectorCanvas` ear-clipping fill (with collinear vertices) and miter stroke
//! - All 7 parametric `UiShaderEffectKind` post-process passes, transformed `bounds_uv`,
//!   nested mask clipping, `UiQualityTier::Low` fallback, and malformed/NaN safety.

#[path = "support/gpu.rs"]
mod gpu;

use ae_ecs::World;
use ae_plugin_api::{
    Parent, UiAnchor, UiBoxShadow, UiCanvas, UiElement, UiGradient, UiGradientKind, UiGradientStop,
    UiLayoutDirection, UiMask, UiMaskShape, UiPanel, UiRect, UiRenderTransform, UiShaderEffect,
    UiShaderEffectKind, UiShadowLayer, UiText, UiTextEffects, UiVectorCanvas, UiVectorPathCmd,
    UiVectorShape,
};
use ae_ui::UnifiedUiRenderer;
use ae_ui::core::UiQualityTier;
use ae_ui::core::layout_solver::{SafeAreaInsets, UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::core::traits::MonospaceMockTextMeasurer;
use ae_ui::reactive::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, UiDrawStreamContext, build_resolved_draw_stream,
};
use ae_ui::unified_renderer::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderReport, UiRenderTargetSpec,
};
use gpu::{HeadlessGpu, OffscreenTarget, pixel_at as px, try_create_headless_gpu};

fn top_left(pos: [f32; 2], size: [f32; 2]) -> UiElement {
    UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, pos, size)
    }
}

fn render_stream(
    gpu: &HeadlessGpu,
    renderer: &mut UnifiedUiRenderer,
    stream: ResolvedUiDrawStream,
    size: [u32; 2],
    tier: UiQualityTier,
) -> (Vec<u8>, UiRenderReport) {
    let mut snapshot = UiFrameSnapshot::default();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [size[0] as f32, size[1] as f32],
        },
    });
    let target = OffscreenTarget::new(&gpu.device, size[0], size[1]);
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
                target_size: size,
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::TRANSPARENT),
                quality_tier: tier,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("prepare_and_render succeeded");
    gpu.queue.submit(Some(encoder.finish()));
    let pixels = target.read_pixels(&gpu.device, &gpu.queue);
    (pixels, report)
}

fn render_world(
    gpu: &HeadlessGpu,
    renderer: &mut UnifiedUiRenderer,
    world: &mut World,
    canvas: ae_ecs::Entity,
    size: [u32; 2],
    tier: UiQualityTier,
) -> (Vec<u8>, UiRenderReport) {
    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(
        world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, size[0] as f32, size[1] as f32),
            dpi_scale: 1.0,
            safe_area: SafeAreaInsets::default(),
            default_direction: UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        },
    );
    let stream = build_resolved_draw_stream(world, &solved, &UiDrawStreamContext::new(&measurer));
    render_stream(gpu, renderer, stream, size, tier)
}

#[test]
fn exit_gate_linear_radial_conic_gradients_and_border_pixels() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));

    let _lin = world.spawn((
        Parent(canvas),
        top_left([10.0, 10.0], [100.0, 60.0]),
        UiPanel {
            corner_radius: 12.0,
            border_width: 3.0,
            border_color: [0.0, 1.0, 0.0, 1.0],
            ..Default::default()
        },
        UiGradient {
            kind: UiGradientKind::Linear { angle_deg: 0.0 },
            stops: vec![
                UiGradientStop {
                    offset: 0.0,
                    color: [1.0, 0.0, 0.0, 1.0],
                },
                UiGradientStop {
                    offset: 1.0,
                    color: [0.0, 0.0, 1.0, 1.0],
                },
            ],
        },
    ));
    let _rad = world.spawn((
        Parent(canvas),
        top_left([130.0, 10.0], [80.0, 80.0]),
        UiPanel::default(),
        UiGradient {
            kind: UiGradientKind::Radial {
                center: [0.5, 0.5],
                radius: 1.0,
            },
            stops: vec![
                UiGradientStop {
                    offset: 0.0,
                    color: [0.0, 1.0, 0.0, 1.0],
                },
                UiGradientStop {
                    offset: 1.0,
                    color: [1.0, 0.0, 0.0, 1.0],
                },
            ],
        },
    ));
    let _con = world.spawn((
        Parent(canvas),
        top_left([10.0, 100.0], [80.0, 80.0]),
        UiPanel::default(),
        UiGradient {
            kind: UiGradientKind::Conic {
                center: [0.5, 0.5],
                start_angle_deg: 0.0,
            },
            stops: vec![
                UiGradientStop {
                    offset: 0.0,
                    color: [1.0, 0.0, 0.0, 1.0],
                },
                UiGradientStop {
                    offset: 0.5,
                    color: [0.0, 0.0, 1.0, 1.0],
                },
                UiGradientStop {
                    offset: 1.0,
                    color: [1.0, 0.0, 0.0, 1.0],
                },
            ],
        },
    ));

    let (pixels, report) = render_world(
        &gpu,
        &mut renderer,
        &mut world,
        canvas,
        [240, 200],
        UiQualityTier::High,
    );
    assert_eq!(report.gradient_draw_count, 3);

    let lin_left = px(&pixels, 240, 18, 40);
    let lin_mid = px(&pixels, 240, 60, 40);
    let lin_right = px(&pixels, 240, 102, 40);
    assert!(
        lin_left[0] > 180 && lin_left[2] < 60,
        "lin_left={lin_left:?}"
    );
    assert!(lin_mid[0] > 90 && lin_mid[2] > 90, "lin_mid={lin_mid:?}");
    assert!(
        lin_right[2] > 180 && lin_right[0] < 60,
        "lin_right={lin_right:?}"
    );
    assert_eq!(px(&pixels, 240, 11, 11)[3], 0);
    assert!(px(&pixels, 240, 60, 11)[1] > 180);

    let rad_center = px(&pixels, 240, 170, 50);
    let rad_edge = px(&pixels, 240, 134, 50);
    assert!(rad_center[1] > 200 && rad_center[0] < 60);
    assert!(rad_edge[0] > 180 && rad_edge[1] < 80);

    let con_right = px(&pixels, 240, 80, 140);
    let con_left = px(&pixels, 240, 20, 140);
    assert!(con_right[0] > 180 && con_right[2] < 60);
    assert!(con_left[2] > 180 && con_left[0] < 60);
}

#[test]
fn exit_gate_gradient_text_mtsdf_bitmap_shadow_and_batching() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let grad = UiGradient {
        kind: UiGradientKind::Linear { angle_deg: 0.0 },
        stops: vec![
            UiGradientStop {
                offset: 0.0,
                color: [1.0, 0.0, 0.0, 1.0],
            },
            UiGradientStop {
                offset: 1.0,
                color: [0.0, 0.0, 1.0, 1.0],
            },
        ],
    };
    let _mtsdf = world.spawn((
        Parent(canvas),
        top_left([10.0, 10.0], [220.0, 60.0]),
        UiText::new("MMMMMM", 40.0),
        grad.clone(),
    ));
    let _bitmap_shadow = world.spawn((
        Parent(canvas),
        top_left([10.0, 80.0], [160.0, 40.0]),
        UiText {
            shadow_color: Some([0.0, 0.0, 0.0, 1.0]),
            ..UiText::new("HHHHHH", 18.0)
        },
        UiTextEffects {
            shadow_offset: [4.0, 4.0],
            ..Default::default()
        },
        grad,
    ));

    let (pixels, report) = render_world(
        &gpu,
        &mut renderer,
        &mut world,
        canvas,
        [240, 140],
        UiQualityTier::High,
    );
    assert_eq!(report.gradient_draw_count, 2);
    assert!(report.glyph_count >= 12);
    // Consecutive glyphs sharing the same atlas slot must merge into <= 2 paint draws total
    // (1 for MTSDF run + 1 for bitmap run with shadows) instead of 1 draw per glyph.
    assert!(
        renderer.last_plan().paint_draws.len() <= 2,
        "expected batched gradient glyphs, got {} draws",
        renderer.last_plan().paint_draws.len()
    );

    let mut left_sample = [0u8; 4];
    let mut right_sample = [0u8; 4];
    for y in 10..70 {
        for x in 10..55 {
            let p = px(&pixels, 240, x, y);
            if p[3] > left_sample[3] {
                left_sample = p;
            }
        }
        for x in 165..230 {
            let p = px(&pixels, 240, x, y);
            if p[3] > right_sample[3] {
                right_sample = p;
            }
        }
    }
    assert!(left_sample[0] > left_sample[2] + 60, "left={left_sample:?}");
    assert!(
        right_sample[2] > right_sample[0] + 60,
        "right={right_sample:?}"
    );

    // Verify hinted bitmap shadow pixels remain dark (not overwritten with red/blue gradient).
    let mut saw_dark_shadow = false;
    for y in 84..120 {
        for x in 12..160 {
            let p = px(&pixels, 240, x, y);
            if p[3] > 100 && p[0] < 35 && p[1] < 35 && p[2] < 35 {
                saw_dark_shadow = true;
            }
        }
    }
    assert!(
        saw_dark_shadow,
        "hinted bitmap gradient text shadow lost dark tint"
    );
}

#[test]
fn exit_gate_outer_box_shadow_glow_inset_and_mask_clipping() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));

    let _outer = world.spawn((
        Parent(canvas),
        top_left([30.0, 30.0], [80.0, 60.0]),
        UiPanel {
            background_color: [1.0, 1.0, 1.0, 1.0],
            corner_radius: 8.0,
            ..Default::default()
        },
        UiBoxShadow {
            shadows: vec![
                UiShadowLayer {
                    offset: [0.0, 10.0],
                    blur_radius: 8.0,
                    spread: 2.0,
                    color: [0.0, 0.0, 0.0, 0.8],
                    inset: false,
                },
                UiShadowLayer::glow([0.0, 1.0, 1.0, 0.6], 10.0, 0.0),
            ],
        },
    ));
    let mask_parent = world.spawn((
        Parent(canvas),
        top_left([150.0, 30.0], [80.0, 60.0]),
        UiMask {
            shape: UiMaskShape::RoundedRect,
            corner_radius: 10.0,
            padding: 0.0,
        },
    ));
    let _inset = world.spawn((
        Parent(mask_parent),
        top_left([0.0, 0.0], [80.0, 60.0]),
        UiPanel {
            background_color: [1.0, 1.0, 1.0, 1.0],
            corner_radius: 10.0,
            ..Default::default()
        },
        UiBoxShadow {
            shadows: vec![UiShadowLayer {
                offset: [0.0, 6.0],
                blur_radius: 6.0,
                spread: 2.0,
                color: [1.0, 0.0, 0.0, 0.9],
                inset: true,
            }],
        },
    ));

    let (pixels, report) = render_world(
        &gpu,
        &mut renderer,
        &mut world,
        canvas,
        [260, 140],
        UiQualityTier::High,
    );
    assert_eq!(report.shadow_draw_count, 3);
    assert!(px(&pixels, 260, 70, 102)[3] > 20);
    let glow = px(&pixels, 260, 70, 25);
    assert!(glow[3] > 10 && glow[1] > glow[0]);
    assert_eq!(px(&pixels, 260, 2, 2)[3], 0);

    let b_center = px(&pixels, 260, 190, 60);
    let b_top_inner = px(&pixels, 260, 190, 32);
    assert!(b_center[0] > 240 && b_center[1] > 240 && b_center[2] > 240);
    assert!(b_top_inner[0] > 180 && b_top_inner[1] < 180);
    assert_eq!(px(&pixels, 260, 190, 26)[3], 0);
    assert_eq!(px(&pixels, 260, 151, 31)[3], 0);
}

#[test]
fn exit_gate_concave_svg_bezier_vector_fill_and_stroke_pixels() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let _vec = world.spawn((
        Parent(canvas),
        top_left([20.0, 20.0], [120.0, 100.0]),
        UiVectorCanvas {
            shapes: vec![UiVectorShape {
                commands: vec![
                    UiVectorPathCmd::MoveTo([0.0, 88.0]),
                    UiVectorPathCmd::CubicTo {
                        ctrl1: [20.0, 60.0],
                        ctrl2: [60.0, 60.0],
                        to: [80.0, 88.0],
                    },
                ],
                fill_color: None,
                stroke_color: Some([0.0, 0.5, 1.0, 1.0]),
                stroke_width: 4.0,
            }],
            svg_path: Some(
                "M 0 0 L 40 0 L 80 0 L 80 30 L 30 30 L 30 80 L 0 80 L 0 40 Z".to_string(),
            ),
            svg_fill: Some([0.0, 1.0, 0.0, 1.0]),
            svg_stroke: Some([1.0, 0.0, 0.0, 1.0]),
            svg_stroke_width: 4.0,
            tolerance_px: 0.5,
        },
    ));

    let (pixels, report) = render_world(
        &gpu,
        &mut renderer,
        &mut world,
        canvas,
        [140, 140],
        UiQualityTier::High,
    );
    assert!(report.vector_triangle_count > 0);
    let h_arm = px(&pixels, 140, 70, 35);
    let v_arm = px(&pixels, 140, 35, 80);
    assert!(h_arm[1] > 220 && h_arm[0] < 30, "h_arm={h_arm:?}");
    assert!(v_arm[1] > 220 && v_arm[0] < 30, "v_arm={v_arm:?}");
    assert_eq!(px(&pixels, 140, 80, 80)[3], 0);
    let stroke = px(&pixels, 140, 60, 20);
    assert!(stroke[0] > 220 && stroke[1] < 30, "stroke={stroke:?}");
    // Cubic Bezier curve midpoint passes near (20+40, 20+67) = (60, 87).
    let bezier_px = (82..95).any(|y| px(&pixels, 140, 60, y)[2] > 180);
    assert!(bezier_px, "cubic Bezier stroke missing near curve apex");
}

#[test]
fn exit_gate_all_seven_shader_effects_transformed_bounds_and_low_tier() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let size = [140, 140];
    let run_effect = |r: &mut UnifiedUiRenderer,
                      fx: UiShaderEffect,
                      xform: UiRenderTransform,
                      tier: UiQualityTier| {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(),));
        let _card = world.spawn((
            Parent(canvas),
            top_left([20.0, 20.0], [80.0, 80.0]),
            UiPanel {
                background_color: [1.0, 0.0, 0.0, 1.0],
                ..Default::default()
            },
            xform,
            fx,
        ));
        render_world(&gpu, r, &mut world, canvas, size, tier)
    };

    let id = UiRenderTransform::default();
    let (gray, rep) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::Grayscale,
            amount: 1.0,
            ..Default::default()
        },
        id,
        UiQualityTier::High,
    );
    assert_eq!(rep.shader_effect_count, 1);
    let gc = px(&gray, 140, 60, 60);
    assert!((gc[0] as i32 - gc[1] as i32).abs() <= 4 && (gc[1] as i32 - gc[2] as i32).abs() <= 4);

    let (dis, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::Dissolve,
            amount: 0.5,
            scale: 2.0,
            color: [1.0, 0.8, 0.0, 1.0],
            ..Default::default()
        },
        id,
        UiQualityTier::High,
    );
    let kept = (25..95)
        .flat_map(|y| (25..95).map(move |x| (x, y)))
        .filter(|&(x, y)| px(&dis, 140, x, y)[3] > 200)
        .count();
    let cut = (25..95)
        .flat_map(|y| (25..95).map(move |x| (x, y)))
        .filter(|&(x, y)| px(&dis, 140, x, y)[3] == 0)
        .count();
    assert!(kept > 50 && cut > 50);

    // Transformed Dissolve shifted by (+20, +20) must preserve exact pixel pattern relative to shift.
    let shifted_xform = UiRenderTransform {
        translation: [20.0, 20.0],
        ..Default::default()
    };
    let (dis_shifted, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::Dissolve,
            amount: 0.5,
            scale: 2.0,
            color: [1.0, 0.8, 0.0, 1.0],
            ..Default::default()
        },
        shifted_xform,
        UiQualityTier::High,
    );
    let matches = (30..90)
        .flat_map(|y| (30..90).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            (px(&dis, 140, x, y)[3] > 128) == (px(&dis_shifted, 140, x + 20, y + 20)[3] > 128)
        })
        .count();
    assert!(
        matches > 3400,
        "transformed bounds_uv drifted: matches={matches}/3600"
    );

    let (glow, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::GlowPulse,
            amount: 1.0,
            time: 0.25,
            speed: 1.0,
            scale: 2.0,
            color: [0.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
        id,
        UiQualityTier::High,
    );
    assert!(px(&glow, 140, 60, 16)[3] > 10);

    let (wave, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::WaveDistort,
            amount: 1.0,
            scale: 3.0,
            time: 0.1,
            speed: 1.0,
            params: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
        id,
        UiQualityTier::High,
    );
    assert!((25..95).any(|y| px(&wave, 140, 19, y)[3] > 10));

    let (ca, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::ChromaticAberration,
            amount: 1.0,
            scale: 2.0,
            ..Default::default()
        },
        id,
        UiQualityTier::High,
    );
    assert!(px(&ca, 140, 18, 60)[0] > 100);

    let (outl, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::OutlinePulse,
            amount: 1.0,
            time: 0.25,
            speed: 1.0,
            scale: 2.0,
            color: [0.0, 1.0, 0.0, 1.0],
            ..Default::default()
        },
        id,
        UiQualityTier::High,
    );
    let ring = px(&outl, 140, 60, 17);
    assert!(ring[3] > 50 && ring[1] > 150);

    // Exact Rec.709 luminance of pure red = 0.2126 -> mix([0,0,1], [1,1,0], 0.2126) ≈ [54, 54, 201].
    let (ramp, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::ColorRamp,
            amount: 1.0,
            color: [0.0, 0.0, 1.0, 1.0],
            params: [1.5, 1.0, -0.5, 1.0],
            ..Default::default()
        },
        id,
        UiQualityTier::High,
    );
    let rc = px(&ramp, 140, 60, 60);
    assert!(
        (rc[0] as i32 - 54).abs() <= 4
            && (rc[1] as i32 - 54).abs() <= 4
            && (rc[2] as i32 - 201).abs() <= 4,
        "unexpected color ramp pixel: {rc:?}"
    );

    let (low_px, low_rep) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::Grayscale,
            amount: f32::NAN,
            scale: f32::NEG_INFINITY,
            time: f32::INFINITY,
            ..Default::default()
        },
        id,
        UiQualityTier::Low,
    );
    assert_eq!(low_rep.shader_effect_count, 0);
    assert!(low_rep.culled_low_tier_filters >= 1);
    let lc = px(&low_px, 140, 60, 60);
    assert!(lc[0] > 240 && lc[1] < 10 && lc[2] < 10);

    // Mismatched PopShaderEffect without PushShaderEffect must not panic or corrupt frames.
    let mut bad_stream = ResolvedUiDrawStream::default();
    bad_stream.items.push(ResolvedUiDrawItem::PopShaderEffect);
    let (_, bad_rep) = render_stream(&gpu, &mut renderer, bad_stream, size, UiQualityTier::High);
    assert_eq!(bad_rep.shader_effect_count, 0);
}
