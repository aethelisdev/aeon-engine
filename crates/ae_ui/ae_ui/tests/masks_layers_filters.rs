// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen `wgpu` tests verifying `MAX_NESTED_SDF_MASKS = 4` + hardware `stencil_ref` overflow,
//! hard & soft-feathered `AlphaTexture` masks (+ inverted cutouts), `isolated_layer`
//! `composite_alpha` anti-overdraw, and CSS-style filter stacks (`Brightness`, `Contrast`,
//! `Saturate`, `Blur`, `DropShadow`).

use std::sync::mpsc;

use ae_plugin_api::{UiFilterOp, UiMaskShape, UiRect, UiRenderTransform};
use ae_ui::UnifiedUiRenderer;
use ae_ui::core::UiQualityTier;
use ae_ui::reactive::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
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
        label: Some("ae_ui_masks_layers_device"),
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
            label: Some("ae_ui_masks_layers_target"),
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
            label: Some("ae_ui_masks_layers_readback"),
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

fn render_stream(
    gpu: &HeadlessGpu,
    renderer: &mut UnifiedUiRenderer,
    target: &OffscreenTarget,
    stream: ResolvedUiDrawStream,
    quality_tier: UiQualityTier,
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
                quality_tier,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("pass plan validates and renders");
    gpu.queue.submit(Some(encoder.finish()));
    report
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
fn nested_six_deep_rotated_rounded_circular_masks_overflow_into_stencil_and_restore() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 160, 160);

    let mut stream = ResolvedUiDrawStream::default();
    // 1. Analytical RoundedRect [10..150]
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 1,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(10.0, 10.0, 150.0, 150.0),
            corner_radius: 16.0,
            shape: UiMaskShape::RoundedRect,
        },
    });
    // 2. Rotated Rect (30 deg around center -> enters analytical SDF slot 1)
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 2,
        guid: None,
        alpha: 1.0,
        isolated: false,
        bounds: UiRect::new(25.0, 25.0, 135.0, 135.0),
        transform: UiRenderTransform {
            rotation_deg: 30.0,
            pivot: [0.5, 0.5],
            ..Default::default()
        },
        filters: Vec::new(),
        blend_mode: *b"norm",
    });
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 2,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(25.0, 25.0, 135.0, 135.0),
            corner_radius: 0.0,
            shape: UiMaskShape::Rect,
        },
    });
    // Pop rotation back to identity before masks 3..6 while retaining rotated mask 2 in SDF slot 1.
    stream.items.push(ResolvedUiDrawItem::PopLayer);
    // 3. Analytical RoundedRect
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 3,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(30.0, 30.0, 130.0, 130.0),
            corner_radius: 10.0,
            shape: UiMaskShape::RoundedRect,
        },
    });
    // 4. Analytical Circle [32..128] (fills MAX_NESTED_SDF_MASKS = 4)
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 4,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(32.0, 32.0, 128.0, 128.0),
            corner_radius: 0.0,
            shape: UiMaskShape::Circle,
        },
    });
    // 5. Stencil overflow #1: Circle [40..120] (radius 40 around 80,80)
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 5,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(40.0, 40.0, 120.0, 120.0),
            corner_radius: 0.0,
            shape: UiMaskShape::Circle,
        },
    });
    // 6. Stencil overflow #2: RoundedRect [48..112]
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 6,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(48.0, 48.0, 112.0, 112.0),
            corner_radius: 8.0,
            shape: UiMaskShape::RoundedRect,
        },
    });

    stream.items.push(solid_quad(
        10,
        UiRect::new(0.0, 0.0, 160.0, 160.0),
        [1.0, 1.0, 1.0, 1.0],
    ));
    for _ in 0..6 {
        stream.items.push(ResolvedUiDrawItem::PopClip);
    }
    // Unmasked green quad outside all 6 masks must draw after stencil decrements cleanly to 0.
    stream.items.push(solid_quad(
        11,
        UiRect::new(136.0, 136.0, 152.0, 152.0),
        [0.0, 1.0, 0.0, 1.0],
    ));

    let report = render_stream(&gpu, &mut renderer, &target, stream, UiQualityTier::High);
    assert!(report.stencil_mask_overflows >= 2);
    assert!(report.analytical_sdf_mask_batches >= 1);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    let center = pixel_at(&pixels, 160, 80, 80);
    assert!(center[0] > 240 && center[1] > 240 && center[2] > 240);
    // Inside mask 5 circle [40..120], outside mask 6 [48..112] -> clipped black.
    let outside_6 = pixel_at(&pixels, 160, 43, 80);
    assert!(outside_6[0] < 5 && outside_6[1] < 5 && outside_6[2] < 5);
    // Inside mask 6 box corner (50, 50), dist from (80,80) = 42.4 > radius 40 of mask 5 -> clipped black.
    let outside_5_circle = pixel_at(&pixels, 160, 50, 50);
    assert!(outside_5_circle[0] < 5 && outside_5_circle[1] < 5 && outside_5_circle[2] < 5);
    // Post-pop green quad must NOT be occluded by residual stencil state.
    let post_pop = pixel_at(&pixels, 160, 144, 144);
    assert!(post_pop[1] > 240 && post_pop[0] < 5 && post_pop[2] < 5);
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn alpha_texture_hard_stencil_and_soft_feather_and_inverted_cutout() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let tex_rgba = make_circle_alpha_texture(64, 18.0);
    renderer
        .register_rgba8_texture(&gpu.device, &gpu.queue, 101, 64, 64, &tex_rgba)
        .expect("register mask texture");
    let target = OffscreenTarget::new(&gpu.device, 128, 128);

    let mut stream = ResolvedUiDrawStream::default();
    // Top-left [0..64, 0..64]: hard AlphaTexture threshold stencil mask
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 1,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(0.0, 0.0, 64.0, 64.0),
            corner_radius: 0.0,
            shape: UiMaskShape::AlphaTexture {
                texture_id: 101,
                threshold: Some(0.5),
                inverted: false,
                feather_px: 0.0,
            },
        },
    });
    stream.items.push(solid_quad(
        2,
        UiRect::new(0.0, 0.0, 64.0, 64.0),
        [0.0, 1.0, 1.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopClip);

    // Top-right [64..128, 0..64]: soft AlphaTexture feather_px = 6.0
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 3,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(64.0, 0.0, 128.0, 64.0),
            corner_radius: 0.0,
            shape: UiMaskShape::AlphaTexture {
                texture_id: 101,
                threshold: None,
                inverted: false,
                feather_px: 6.0,
            },
        },
    });
    stream.items.push(solid_quad(
        4,
        UiRect::new(64.0, 0.0, 128.0, 64.0),
        [1.0, 0.0, 0.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopClip);

    // Bottom-left [0..64, 64..128]: inverted soft AlphaTexture cutout
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 5,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(0.0, 64.0, 64.0, 128.0),
            corner_radius: 0.0,
            shape: UiMaskShape::AlphaTexture {
                texture_id: 101,
                threshold: None,
                inverted: true,
                feather_px: 4.0,
            },
        },
    });
    stream.items.push(solid_quad(
        6,
        UiRect::new(0.0, 64.0, 64.0, 128.0),
        [0.0, 0.0, 1.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopClip);

    let report = render_stream(&gpu, &mut renderer, &target, stream, UiQualityTier::High);
    assert!(report.isolated_layer_count >= 2);
    assert!(report.layer_composite_count >= 2);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    // Hard stencil quadrant
    assert!(pixel_at(&pixels, 128, 32, 32)[2] > 240);
    assert!(pixel_at(&pixels, 128, 6, 6)[2] < 5);

    // Soft feather quadrant
    assert!(pixel_at(&pixels, 128, 96, 32)[0] > 240);
    let feather_edge = pixel_at(&pixels, 128, 114, 32);
    assert!(
        feather_edge[0] > 20 && feather_edge[0] < 230,
        "expected feathered edge intensity, got {:?}",
        feather_edge
    );
    assert!(pixel_at(&pixels, 128, 70, 6)[0] < 5);

    // Inverted cutout quadrant
    assert!(pixel_at(&pixels, 128, 32, 96)[2] < 5);
    assert!(pixel_at(&pixels, 128, 8, 72)[2] > 240);
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn isolated_layer_composite_alpha_eliminates_sibling_overlap_seam_and_applies_filters() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 240, 128);

    let mut stream = ResolvedUiDrawStream::default();
    // 1. Isolated group [0..120, 0..128] with composite_alpha = 0.5 & 2 overlapping white quads.
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 1,
        guid: None,
        alpha: 0.5,
        isolated: true,
        bounds: UiRect::new(0.0, 0.0, 120.0, 128.0),
        transform: UiRenderTransform::default(),
        filters: Vec::new(),
        blend_mode: *b"norm",
    });
    stream.items.push(solid_quad(
        2,
        UiRect::new(10.0, 20.0, 80.0, 100.0),
        [1.0, 1.0, 1.0, 1.0],
    ));
    stream.items.push(solid_quad(
        3,
        UiRect::new(40.0, 20.0, 110.0, 100.0),
        [1.0, 1.0, 1.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopLayer);

    // 2. Right panel [130..230, 16..112]: Saturate(0) + Brightness(0.5) + Blur(4.0) + DropShadow(+8,+8 red)
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 4,
        guid: None,
        alpha: 1.0,
        isolated: true,
        bounds: UiRect::new(140.0, 24.0, 200.0, 84.0),
        transform: UiRenderTransform::default(),
        filters: vec![
            UiFilterOp::Saturate(0.0),
            UiFilterOp::Brightness(0.5),
            UiFilterOp::Blur(4.0),
            UiFilterOp::DropShadow {
                offset: [10.0, 10.0],
                blur_radius: 4.0,
                color: [1.0, 0.0, 0.0, 1.0],
            },
        ],
        blend_mode: *b"norm",
    });
    // Saturated green quad turned grayscale -> dimmed by 0.5
    stream.items.push(solid_quad(
        5,
        UiRect::new(144.0, 28.0, 196.0, 80.0),
        [0.0, 1.0, 0.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopLayer);

    let report = render_stream(&gpu, &mut renderer, &target, stream, UiQualityTier::High);
    assert_eq!(report.isolated_layer_count, 2);
    assert_eq!(report.layer_composite_count, 2);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    let non_overlap = pixel_at(&pixels, 240, 25, 60);
    let overlap_seam = pixel_at(&pixels, 240, 60, 60);
    assert!(
        (i16::from(non_overlap[0]) - 128).abs() <= 2
            && (i16::from(overlap_seam[0]) - 128).abs() <= 2
            && non_overlap == overlap_seam,
        "anti-overdraw violated: single={:?}, overlap={:?}",
        non_overlap,
        overlap_seam
    );

    // Filtered center must be monochrome (Saturate(0)) and halved luminance (~0.715 * 0.5 * 255 = ~91)
    let filtered_center = pixel_at(&pixels, 240, 170, 54);
    assert!(
        (i16::from(filtered_center[0]) - i16::from(filtered_center[1])).abs() <= 2
            && (i16::from(filtered_center[1]) - i16::from(filtered_center[2])).abs() <= 2
            && filtered_center[1] > 40
            && filtered_center[1] < 140,
        "expected desaturated dimmed pixel, got {:?}",
        filtered_center
    );

    // DropShadow offset (+10, +10) casts visible red glow past bottom-right corner [196, 80] -> (202, 86)
    let shadow_sample = pixel_at(&pixels, 240, 202, 86);
    assert!(
        shadow_sample[0] > 30 && shadow_sample[0] > shadow_sample[1] + 20,
        "expected red drop shadow halo at offset corner, got {:?}",
        shadow_sample
    );
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn low_quality_tier_and_malformed_empty_masks_fall_back_without_errors() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 128);

    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 1,
        guid: None,
        alpha: f32::NAN,
        isolated: true,
        bounds: UiRect::new(10.0, 10.0, 90.0, 90.0),
        transform: UiRenderTransform {
            scale: [0.0, 1.0],
            rotation_deg: f32::INFINITY,
            ..Default::default()
        },
        filters: vec![
            UiFilterOp::Blur(f32::NAN),
            UiFilterOp::Brightness(0.25),
            UiFilterOp::DropShadow {
                offset: [4.0, 4.0],
                blur_radius: 4.0,
                color: [1.0, 0.0, 0.0, 1.0],
            },
        ],
        blend_mode: *b"norm",
    });
    stream.items.push(ResolvedUiDrawItem::PopLayer);
    // Degenerate zero-scale mask + unbalanced PopClip recovery test
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 2,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(10.0, 10.0, 10.0, 40.0),
            corner_radius: -5.0,
            shape: UiMaskShape::Circle,
        },
    });
    stream.items.push(solid_quad(
        3,
        UiRect::new(0.0, 0.0, 128.0, 128.0),
        [1.0, 1.0, 1.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopClip);
    stream.items.push(ResolvedUiDrawItem::PopClip);
    stream.items.push(ResolvedUiDrawItem::PopLayer);

    // Valid fallback quad rendered under Low tier without isolated targets or filters
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 4,
        guid: None,
        alpha: 1.0,
        isolated: true,
        bounds: UiRect::new(20.0, 20.0, 80.0, 80.0),
        transform: UiRenderTransform::default(),
        filters: vec![UiFilterOp::Blur(8.0)],
        blend_mode: *b"norm",
    });
    stream.items.push(solid_quad(
        5,
        UiRect::new(20.0, 20.0, 80.0, 80.0),
        [0.0, 1.0, 0.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::PopLayer);

    let report = render_stream(&gpu, &mut renderer, &target, stream, UiQualityTier::Low);
    assert!(report.culled_low_tier_filters >= 1);
    assert_eq!(report.isolated_layer_count, 0);
    assert!(report.culled_empty_clip_items >= 1);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    let inside = pixel_at(&pixels, 128, 50, 50);
    assert!(inside[1] > 240 && inside[0] < 5);
    assert!(pollster::block_on(guard.pop()).is_none());
}
