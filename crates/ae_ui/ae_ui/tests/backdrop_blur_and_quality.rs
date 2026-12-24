// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen `wgpu` tests verifying shared downsampled Dual-Kawase `BackdropBlur` capture reuse,
//! opaque-overlay capture invalidation, `UiQualityTier::Low` blur culling, and VRAM budgets.

use std::sync::mpsc;

use ae_plugin_api::{UiLayoutDirection, UiRect, UiTextAlignment, UiTextEffects};
use ae_ui::UnifiedUiRenderer;
use ae_ui::core::{UiQualityFallbackTable, UiQualityTier};
use ae_ui::reactive::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad, ResolvedUiTextRun,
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
        label: Some("ae_ui_backdrop_blur_device"),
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
            label: Some("ae_ui_blur_test_target"),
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
            label: Some("ae_ui_blur_readback"),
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
    let off = ((y * width + x) * 4) as usize;
    [
        pixels[off],
        pixels[off + 1],
        pixels[off + 2],
        pixels[off + 3],
    ]
}

fn solid_quad(node_bits: u64, z_index: i32, rect: UiRect, color: [f32; 4]) -> ResolvedUiDrawItem {
    ResolvedUiDrawItem::Quad {
        node_bits,
        guid: None,
        z_index,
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

fn build_checkerboard_plus_three_blur_cards_stream() -> ResolvedUiDrawStream {
    let mut stream = ResolvedUiDrawStream::default();
    // 16x16 red/blue checkerboard across 256x128 framebuffer.
    let mut id = 1_u64;
    for row in 0..8_u32 {
        for col in 0..16_u32 {
            let color = if (row + col) % 2 == 0 {
                [1.0, 0.0, 0.0, 1.0]
            } else {
                [0.0, 0.0, 1.0, 1.0]
            };
            let x0 = (col * 16) as f32;
            let y0 = (row * 16) as f32;
            stream.items.push(solid_quad(
                id,
                0,
                UiRect::new(x0, y0, x0 + 16.0, y0 + 16.0),
                color,
            ));
            id += 1;
        }
    }

    // Three disjoint frosted glass blur panels separated only by translucent glass overlays.
    let cards = [
        UiRect::new(8.0, 16.0, 72.0, 112.0),
        UiRect::new(92.0, 16.0, 156.0, 112.0),
        UiRect::new(176.0, 16.0, 240.0, 112.0),
    ];
    for (idx, rect) in cards.into_iter().enumerate() {
        stream.items.push(ResolvedUiDrawItem::BackdropFilter {
            node_bits: 1000 + idx as u64,
            rect,
            corner_radius: 4.0,
            blur_radius: 16.0,
        });
        stream.items.push(solid_quad(
            2000 + idx as u64,
            1,
            rect,
            [1.0, 1.0, 1.0, 0.04],
        ));
    }
    stream
}

#[test]
fn shared_downsampled_backdrop_blur_merges_multiple_cards_and_smooths_checkerboard() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 256, 128);

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream: build_checkerboard_plus_three_blur_cards_stream(),
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [256.0, 128.0],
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
                target_size: [256, 128],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::High,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("shared blur render succeeds");
    gpu.queue.submit(Some(encoder.finish()));

    assert_eq!(report.backdrop_capture_count, 1);
    assert_eq!(report.shared_backdrop_reuses, 2);
    assert_eq!(report.backdrop_kawase_passes, 4);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    // Tile corner seam (32, 32) sits inside Card 1 -> Dual-Kawase mixes red+blue into violet.
    let blurred_c1 = pixel_at(&pixels, 256, 32, 32);
    let blurred_c2 = pixel_at(&pixels, 256, 112, 32);
    let blurred_c3 = pixel_at(&pixels, 256, 208, 32);
    for px in [blurred_c1, blurred_c2, blurred_c3] {
        assert!(
            px[0] >= 50 && px[2] >= 50,
            "expected Dual-Kawase mixed red+blue backdrop pixel, got {px:?}"
        );
    }

    // Outside blur panels at (4, 4), checkerboard stays pure red [255, 0, 0].
    let crisp_outside = pixel_at(&pixels, 256, 4, 4);
    assert!(crisp_outside[0] > 240 && crisp_outside[2] < 15);
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn opaque_panel_between_blur_cards_triggers_second_capture_with_updated_color() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 256, 128);

    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(solid_quad(
        1,
        0,
        UiRect::new(0.0, 0.0, 256.0, 128.0),
        [0.0, 0.0, 1.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 2,
        rect: UiRect::new(16.0, 16.0, 96.0, 112.0),
        corner_radius: 4.0,
        blur_radius: 12.0,
    });
    // Opaque green banner drawn strictly over right half AFTER first capture.
    stream.items.push(solid_quad(
        3,
        1,
        UiRect::new(128.0, 0.0, 256.0, 128.0),
        [0.0, 1.0, 0.0, 1.0],
    ));
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 4,
        rect: UiRect::new(152.0, 24.0, 232.0, 104.0),
        corner_radius: 4.0,
        blur_radius: 12.0,
    });

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [256.0, 128.0],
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
                target_size: [256, 128],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::High,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("two-capture backdrop render succeeds");
    gpu.queue.submit(Some(encoder.finish()));

    assert_eq!(report.backdrop_capture_count, 2);
    assert_eq!(report.backdrop_kawase_passes, 8);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    let left_card = pixel_at(&pixels, 256, 56, 64);
    let right_card = pixel_at(&pixels, 256, 192, 64);
    assert!(left_card[2] > 200 && left_card[1] < 25);
    assert!(right_card[1] > 200 && right_card[2] < 25);
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn low_quality_tier_disables_blur_and_shadows_and_verifies_preload_budgets() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 256, 128);

    let mut stream = build_checkerboard_plus_three_blur_cards_stream();
    stream.items.push(ResolvedUiDrawItem::TextRun {
        node_bits: 5000,
        guid: None,
        z_index: 2,
        run: ResolvedUiTextRun {
            bounds: UiRect::new(16.0, 40.0, 200.0, 100.0),
            text: "LOW".to_string(),
            font_size: 40.0,
            font_id: None,
            measured_size: [100.0, 40.0],
            line_count: 1,
            color: [1.0, 1.0, 1.0, 1.0],
            shadow_color: Some([0.0, 1.0, 0.0, 1.0]),
            alignment: UiTextAlignment::Left,
            direction: UiLayoutDirection::Ltr,
            truncated_with_ellipsis: false,
            glyph_offsets: Vec::new(),
            glyph_alphas: Vec::new(),
            inline_icons: Vec::new(),
            effects: UiTextEffects {
                shadow_offset: [6.0, 6.0],
                ..Default::default()
            },
            links: Vec::new(),
        },
    });

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [256.0, 128.0],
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
                target_size: [256, 128],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::Low,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("low tier fallback render succeeds");
    gpu.queue.submit(Some(encoder.finish()));

    assert_eq!(report.backdrop_capture_count, 0);
    assert_eq!(report.backdrop_kawase_passes, 0);
    assert_eq!(report.culled_low_tier_blurs, 3);
    assert_eq!(report.pass_slice_count, 1);

    // Checkerboard under Card 3 stays crisp unblurred red/blue (only translucent 0.04 white overlay)
    // and ZERO green shadow pixels are emitted.
    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    let sharp_blue_tile = pixel_at(&pixels, 256, 200, 20);
    let sharp_red_tile = pixel_at(&pixels, 256, 212, 20);
    assert!(sharp_blue_tile[2] > 235 && sharp_blue_tile[0] < 35);
    assert!(sharp_red_tile[0] > 235 && sharp_red_tile[2] < 35);
    assert!(
        !pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[1] > 180 && p[0] < 80)
    );

    let table = UiQualityFallbackTable::default();
    assert!(
        table
            .profile_for(UiQualityTier::Low)
            .screen_preload_vram_budget_bytes
            < table
                .profile_for(UiQualityTier::Medium)
                .screen_preload_vram_budget_bytes
    );
    assert!(
        table
            .profile_for(UiQualityTier::Medium)
            .screen_preload_vram_budget_bytes
            < table
                .profile_for(UiQualityTier::High)
                .screen_preload_vram_budget_bytes
    );
    assert!(
        table
            .profile_for(UiQualityTier::High)
            .screen_preload_vram_budget_bytes
            < table
                .profile_for(UiQualityTier::Ultra)
                .screen_preload_vram_budget_bytes
    );
    assert!(pollster::block_on(guard.pop()).is_none());
}
