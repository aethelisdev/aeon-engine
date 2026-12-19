// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end GPU pixel verification from ECS UI components (`UiMask`, `UiFilterStack`,
//! `UiCanvasGroup`, `UiRenderTransform`) through `UiLayoutSolver` + `build_resolved_draw_stream`
//! into `UnifiedUiRenderer`, plus explicit 45-degree rotated SDF mask and `BackdropFilter` color
//! grading pixel assertions (`U4.2a`).

use std::sync::mpsc;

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
        label: Some("ae_ui_ecs_masks_device"),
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
            label: Some("ae_ui_ecs_masks_target"),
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

    fn read_rgba8(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        let unpadded = self.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = unpadded.div_ceil(align) * align;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ae_ui_ecs_masks_readback"),
            size: u64::from(padded) * u64::from(self.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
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
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        assert!(rx.recv().is_ok_and(|r| r.is_ok()));

        let mapped = slice.get_mapped_range().expect("mapped staging buffer");
        let mut pixels = vec![0_u8; (self.width * self.height * 4) as usize];
        for row in 0..self.height as usize {
            let s = row * (padded as usize);
            let d = row * (unpadded as usize);
            pixels[d..d + (unpadded as usize)].copy_from_slice(&mapped[s..s + (unpadded as usize)]);
        }
        drop(mapped);
        staging.unmap();
        pixels
    }
}

fn pixel_at(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let idx = ((y * width + x) * 4) as usize;
    [
        pixels[idx],
        pixels[idx + 1],
        pixels[idx + 2],
        pixels[idx + 3],
    ]
}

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
    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);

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
    });
    stream.items.push(solid_quad(
        4,
        UiRect::new(90.0, 16.0, 150.0, 112.0),
        [0.75, 0.25, 0.5, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopLayer);

    render_stream(&gpu, &mut renderer, &target, stream);
    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);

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
    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);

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

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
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
