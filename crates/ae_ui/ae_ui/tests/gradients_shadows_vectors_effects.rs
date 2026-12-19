// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen `wgpu` pixel verification exit gate for `U4.2b`:
//! - Multi-stop `Linear`, `Radial`, and `Conic` gradients + rounded borders + gradient text runs
//! - Analytical SDF outer box shadow, centered glow, and inset inner shadow clipping
//! - Concave closed SVG/Bezier `UiVectorCanvas` ear-clipping fill and miter stroke
//! - All 7 parametric `UiShaderEffectKind` post-process passes, `UiQualityTier::Low` fallback,
//!   and non-finite/`NaN` safety with zero `wgpu` validation errors.

use std::sync::mpsc;

use ae_ecs::World;
use ae_plugin_api::{
    Parent, UiAnchor, UiBoxShadow, UiCanvas, UiElement, UiGradient, UiGradientKind, UiGradientStop,
    UiLayoutDirection, UiPanel, UiRect, UiShaderEffect, UiShaderEffectKind, UiShadowLayer, UiText,
    UiVectorCanvas,
};
use ae_ui::UnifiedUiRenderer;
use ae_ui::core::UiQualityTier;
use ae_ui::core::layout_solver::{SafeAreaInsets, UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::core::traits::MonospaceMockTextMeasurer;
use ae_ui::reactive::{UiDrawStreamContext, build_resolved_draw_stream};
use ae_ui::unified_renderer::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderReport, UiRenderTargetSpec,
};

struct HeadlessGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn try_create_headless_gpu() -> Option<HeadlessGpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        flags: wgpu::InstanceFlags::from_build_config(),
        backend_options: wgpu::BackendOptions::default(),
        display: Default::default(),
        memory_budget_thresholds: Default::default(),
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .or_else(|_| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
            ..Default::default()
        }))
    })
    .ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("ae_ui_paint_effects_test_device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: Default::default(),
    }))
    .ok()?;
    Some(HeadlessGpu { device, queue })
}

struct OffscreenTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl OffscreenTarget {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ae_ui_paint_effects_target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            width,
            height,
        }
    }

    fn readback(&self, gpu: &HeadlessGpu) -> Vec<u8> {
        let bpp = 4u32;
        let row_bytes = self.width * bpp;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_row = row_bytes.div_ceil(align) * align;
        let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ae_ui_paint_effects_readback"),
            size: (padded_row * self.height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv().expect("map recv").expect("map ok");

        let mapped = slice.get_mapped_range().expect("mapped range");
        let mut out = vec![0u8; (self.width * self.height * 4) as usize];
        for y in 0..self.height {
            let src_start = (y * padded_row) as usize;
            let dst_start = (y * row_bytes) as usize;
            out[dst_start..dst_start + row_bytes as usize]
                .copy_from_slice(&mapped[src_start..src_start + row_bytes as usize]);
        }
        drop(mapped);
        staging.unmap();
        out
    }
}

fn top_left(pos: [f32; 2], size: [f32; 2]) -> UiElement {
    UiElement {
        pivot: [0.0, 0.0],
        ..UiElement::from_anchor(UiAnchor::TopLeft, pos, size)
    }
}

fn px(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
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
            },
        )
        .expect("prepare_and_render succeeded");
    gpu.queue.submit(Some(encoder.finish()));
    let pixels = target.readback(gpu);
    (pixels, report)
}

#[test]
fn exit_gate_linear_radial_conic_gradients_and_border_pixels() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));

    // Linear left-red -> right-blue with rounded corners + green border.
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

    // Radial center-green -> outer-red.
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

    // Conic starting at +X right = red, halfway (-X left) = blue.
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

    // Linear assertions
    let lin_left = px(&pixels, 240, 18, 40);
    let lin_mid = px(&pixels, 240, 60, 40);
    let lin_right = px(&pixels, 240, 102, 40);
    let lin_outer_corner = px(&pixels, 240, 11, 11);
    let lin_border = px(&pixels, 240, 60, 11);
    assert!(
        lin_left[0] > 180 && lin_left[2] < 60,
        "lin_left={lin_left:?}"
    );
    assert!(lin_mid[0] > 90 && lin_mid[2] > 90, "lin_mid={lin_mid:?}");
    assert!(
        lin_right[2] > 180 && lin_right[0] < 60,
        "lin_right={lin_right:?}"
    );
    assert_eq!(lin_outer_corner[3], 0, "rounded corner should clip outside");
    assert!(
        lin_border[1] > 180,
        "border should be green, got {lin_border:?}"
    );

    // Radial assertions
    let rad_center = px(&pixels, 240, 170, 50);
    let rad_edge = px(&pixels, 240, 134, 50);
    assert!(
        rad_center[1] > 200 && rad_center[0] < 60,
        "rad_center={rad_center:?}"
    );
    assert!(
        rad_edge[0] > 180 && rad_edge[1] < 80,
        "rad_edge={rad_edge:?}"
    );

    // Conic assertions (+X right near start=0 should be red, -X left near t=0.5 should be blue)
    let con_right = px(&pixels, 240, 80, 140);
    let con_left = px(&pixels, 240, 20, 140);
    assert!(
        con_right[0] > 180 && con_right[2] < 60,
        "con_right={con_right:?}"
    );
    assert!(
        con_left[2] > 180 && con_left[0] < 60,
        "con_left={con_left:?}"
    );
}

#[test]
fn exit_gate_gradient_text_run_sweeps_across_glyph_bounds() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let _txt = world.spawn((
        Parent(canvas),
        top_left([10.0, 20.0], [220.0, 60.0]),
        UiText::new("MMMMMM", 40.0),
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

    let (pixels, report) = render_world(
        &gpu,
        &mut renderer,
        &mut world,
        canvas,
        [240, 100],
        UiQualityTier::High,
    );
    assert!(report.gradient_draw_count >= 1);
    assert!(report.glyph_count >= 6);

    // Find strongest opaque pixel on left edge (x < 55) vs right edge (x >= 165).
    let mut left_sample = [0u8; 4];
    let mut right_sample = [0u8; 4];
    for y in 20..80 {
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
    assert!(left_sample[3] > 100, "left glyph missing: {left_sample:?}");
    assert!(
        right_sample[3] > 100,
        "right glyph missing: {right_sample:?}"
    );
    assert!(
        left_sample[0] > left_sample[2] + 60,
        "left glyph should be red-dominant, got {left_sample:?}"
    );
    assert!(
        right_sample[2] > right_sample[0] + 60,
        "right glyph should be blue-dominant, got {right_sample:?}"
    );
}

#[test]
fn exit_gate_outer_box_shadow_glow_and_inset_shadow_clipping() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));

    // Panel A: outer offset drop shadow + glow.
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

    // Panel B: inset inner shadow strictly clipped inside rounded host rect.
    let _inset = world.spawn((
        Parent(canvas),
        top_left([150.0, 30.0], [80.0, 60.0]),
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

    // Below panel A should have non-transparent shadow pixels.
    let below_a = px(&pixels, 260, 70, 102);
    assert!(
        below_a[3] > 20,
        "outer shadow missing below panel A: {below_a:?}"
    );
    // Above panel A should carry cyan glow halo.
    let above_a = px(&pixels, 260, 70, 25);
    assert!(
        above_a[3] > 10 && above_a[1] > above_a[0],
        "glow missing above A: {above_a:?}"
    );
    // Far away pixel remains transparent.
    assert_eq!(px(&pixels, 260, 2, 2)[3], 0);

    // Panel B center stays bright white; top inner edge carries red inset tint; outside stays clear.
    let b_center = px(&pixels, 260, 190, 60);
    let b_top_inner = px(&pixels, 260, 190, 32);
    let b_outside = px(&pixels, 260, 190, 26);
    assert!(
        b_center[0] > 240 && b_center[1] > 240 && b_center[2] > 240,
        "b_center={b_center:?}"
    );
    assert!(
        b_top_inner[0] > 180 && b_top_inner[1] < 180,
        "inset missing at top edge: {b_top_inner:?}"
    );
    assert_eq!(
        b_outside[3], 0,
        "inset shadow leaked outside host rect: {b_outside:?}"
    );
}

#[test]
fn exit_gate_concave_svg_vector_canvas_fill_and_stroke_pixels() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let _vec = world.spawn((
        Parent(canvas),
        top_left([20.0, 20.0], [100.0, 100.0]),
        UiVectorCanvas {
            shapes: Vec::new(),
            svg_path: Some("M 0 0 L 80 0 L 80 30 L 30 30 L 30 80 L 0 80 Z".to_string()),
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

    // Interior of horizontal arm (20+50, 20+15) = (70, 35) -> bright green.
    let h_arm = px(&pixels, 140, 70, 35);
    assert!(h_arm[1] > 220 && h_arm[0] < 30, "h_arm={h_arm:?}");
    // Interior of vertical arm (20+15, 20+60) = (35, 80) -> bright green.
    let v_arm = px(&pixels, 140, 35, 80);
    assert!(v_arm[1] > 220 && v_arm[0] < 30, "v_arm={v_arm:?}");
    // Concave notch (20+60, 20+60) = (80, 80) -> strictly clear!
    let notch = px(&pixels, 140, 80, 80);
    assert_eq!(
        notch[3], 0,
        "concave notch must remain transparent: {notch:?}"
    );
    // Top stroke edge (20+40, 20+0) = (60, 20) -> red stroke.
    let stroke = px(&pixels, 140, 60, 20);
    assert!(stroke[0] > 220 && stroke[1] < 30, "stroke={stroke:?}");
}

#[test]
fn exit_gate_all_seven_parametric_shader_effects_and_low_tier_fallback() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let size = [120, 120];
    let run_effect =
        |renderer: &mut UnifiedUiRenderer, effect: UiShaderEffect, tier: UiQualityTier| {
            let mut world = World::new();
            let canvas = world.spawn((UiCanvas::default(),));
            let _card = world.spawn((
                Parent(canvas),
                top_left([20.0, 20.0], [80.0, 80.0]),
                UiPanel {
                    background_color: [1.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                },
                effect,
            ));
            render_world(&gpu, renderer, &mut world, canvas, size, tier)
        };

    // 0. Grayscale
    let (gray, rep) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::Grayscale,
            amount: 1.0,
            ..Default::default()
        },
        UiQualityTier::High,
    );
    assert_eq!(rep.shader_effect_count, 1);
    let gc = px(&gray, 120, 60, 60);
    assert!(
        (gc[0] as i32 - gc[1] as i32).abs() <= 4 && (gc[1] as i32 - gc[2] as i32).abs() <= 4,
        "gc={gc:?}"
    );

    // 1. Dissolve
    let (dis, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::Dissolve,
            amount: 0.5,
            scale: 2.0,
            color: [1.0, 0.8, 0.0, 1.0],
            ..Default::default()
        },
        UiQualityTier::High,
    );
    let mut kept = 0u32;
    let mut cut = 0u32;
    for y in 25..95 {
        for x in 25..95 {
            if px(&dis, 120, x, y)[3] > 200 {
                kept += 1;
            } else if px(&dis, 120, x, y)[3] == 0 {
                cut += 1;
            }
        }
    }
    assert!(
        kept > 50 && cut > 50,
        "dissolve should split kept={kept} cut={cut}"
    );

    // 2. GlowPulse (emits halo outside bounds)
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
        UiQualityTier::High,
    );
    assert!(
        px(&glow, 120, 60, 16)[3] > 10,
        "glow halo missing outside panel"
    );

    // 3. WaveDistort (displaces pixels along border)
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
        UiQualityTier::High,
    );
    let wave_has_outside_shift = (25..95).any(|y| px(&wave, 120, 19, y)[3] > 10);
    assert!(
        wave_has_outside_shift,
        "wave distort produced no edge shift"
    );

    // 4. ChromaticAberration (splits red horizontally beyond edge)
    let (ca, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::ChromaticAberration,
            amount: 1.0,
            scale: 2.0,
            ..Default::default()
        },
        UiQualityTier::High,
    );
    let ca_edge = px(&ca, 120, 18, 60);
    assert!(ca_edge[0] > 100, "chromatic red edge missing: {ca_edge:?}");

    // 5. OutlinePulse (colored halo ring outside panel)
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
        UiQualityTier::High,
    );
    let ring = px(&outl, 120, 60, 17);
    assert!(
        ring[3] > 50 && ring[1] > 150,
        "outline pulse missing: {ring:?}"
    );

    // 6. ColorRamp (remaps red luma 0.2126 between dark blue and bright yellow)
    let (ramp, _) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::ColorRamp,
            amount: 1.0,
            color: [0.0, 0.0, 1.0, 1.0],
            params: [1.0, 1.0, 0.0, 1.0],
            ..Default::default()
        },
        UiQualityTier::High,
    );
    let rc = px(&ramp, 120, 60, 60);
    assert!(rc[2] > 150 && rc[0] > 20, "color ramp unexpected: {rc:?}");

    // 7. Low tier safely bypasses effect and preserves raw red panel + NaN safety.
    let (low_px, low_rep) = run_effect(
        &mut renderer,
        UiShaderEffect {
            kind: UiShaderEffectKind::Grayscale,
            amount: f32::NAN,
            scale: f32::NEG_INFINITY,
            time: f32::INFINITY,
            ..Default::default()
        },
        UiQualityTier::Low,
    );
    assert_eq!(low_rep.shader_effect_count, 0);
    assert!(low_rep.culled_low_tier_filters >= 1);
    let lc = px(&low_px, 120, 60, 60);
    assert!(
        lc[0] > 240 && lc[1] < 10 && lc[2] < 10,
        "low tier fallback failed: {lc:?}"
    );
}
