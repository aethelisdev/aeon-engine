// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen `wgpu` MSDF Outline/Shadow/Underlay golden verification and dynamic LRU atlas
//! overflow stress suite for Phase `U4.1b`.

use std::sync::mpsc;

use ae_plugin_api::{UiLayoutDirection, UiRect, UiRenderTransform, UiTextAlignment, UiTextEffects};
use ae_ui::UnifiedUiRenderer;
use ae_ui::core::UiQualityTier;
use ae_ui::reactive::{ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiTextRun};
use ae_ui::unified_renderer::{
    GLYPH_ATLAS_TEXTURE_INDEX, GLYPH_MSDF_ATLAS_INDEX, UiCanvasProjection, UiFrameCanvasPacket,
    UiFrameSnapshot, UiGlyphCacheConfig, UiRenderTargetSpec,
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
        label: Some("ae_ui_msdf_stress_device"),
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
            label: Some("ae_ui_msdf_target"),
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
            label: Some("ae_ui_msdf_readback"),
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

        let mapped = slice.get_mapped_range().expect("mapped buffer");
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

fn make_text_run(
    text: &str,
    bounds: UiRect,
    font_size: f32,
    color: [f32; 4],
    shadow_color: Option<[f32; 4]>,
    effects: UiTextEffects,
) -> ResolvedUiDrawItem {
    ResolvedUiDrawItem::TextRun {
        node_bits: 1,
        guid: None,
        z_index: 0,
        run: ResolvedUiTextRun {
            bounds,
            text: text.to_string(),
            font_size,
            font_id: None,
            measured_size: [bounds.width(), bounds.height()],
            line_count: 1,
            color,
            shadow_color,
            alignment: UiTextAlignment::Left,
            direction: UiLayoutDirection::Ltr,
            truncated_with_ellipsis: false,
            glyph_offsets: Vec::new(),
            glyph_alphas: Vec::new(),
            inline_icons: Vec::new(),
            effects,
            links: Vec::new(),
        },
    }
}

fn render_overlay(
    gpu: &HeadlessGpu,
    renderer: &mut UnifiedUiRenderer,
    target: &OffscreenTarget,
    stream: ResolvedUiDrawStream,
) {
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
    renderer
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
                quality_tier: UiQualityTier::Ultra,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("render succeeds cleanly");
    gpu.queue.submit(Some(encoder.finish()));
}

#[test]
fn msdf_outline_shadow_and_underlay_offscreen_pixel_snapshot() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 256, 192);

    // 1. Small <=28px unrotated screen text MUST route strictly to HintedBitmap (slot 1).
    let mut small_stream = ResolvedUiDrawStream::default();
    small_stream.items.push(make_text_run(
        "small",
        UiRect::new(12.0, 8.0, 220.0, 38.0),
        18.0,
        [1.0, 1.0, 1.0, 1.0],
        None,
        UiTextEffects::default(),
    ));
    render_overlay(&gpu, &mut renderer, &target, small_stream);
    let s1 = renderer.glyph_cache_stats();
    assert!(s1.bitmap_atlas.active_entries > 0);
    assert_eq!(s1.msdf_atlas.active_entries, 0);
    assert!(
        renderer
            .last_plan()
            .batches
            .iter()
            .all(|b| b.texture_index == GLYPH_ATLAS_TEXTURE_INDEX)
    );

    // 2. Large >28px MSDF text with bright white fill + vivid red outline + green shadow + blue underlay.
    let mut msdf_stream = ResolvedUiDrawStream::default();
    msdf_stream.items.push(make_text_run(
        "HA",
        UiRect::new(20.0, 20.0, 236.0, 160.0),
        72.0,
        [1.0, 1.0, 1.0, 1.0],
        Some([0.0, 1.0, 0.0, 0.95]),
        UiTextEffects {
            outline_color: [1.0, 0.0, 0.0, 1.0],
            outline_width: 4.5,
            shadow_offset: [8.0, 8.0],
            shadow_softness: 0.9,
            underlay_color: [0.0, 0.25, 1.0, 0.95],
            underlay_offset: [-5.0, -3.0],
            underlay_dilate: 0.28,
            underlay_softness: 1.5,
        },
    ));
    render_overlay(&gpu, &mut renderer, &target, msdf_stream);

    let s2 = renderer.glyph_cache_stats();
    assert!(s2.msdf_atlas.active_entries > 0);
    assert!(
        renderer
            .last_plan()
            .batches
            .iter()
            .any(|b| b.texture_index == GLYPH_MSDF_ATLAS_INDEX)
    );

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    let mut has_white_fill = false;
    let mut has_red_outline = false;
    let mut has_green_shadow = false;
    let mut has_blue_underlay = false;
    for &[r, g, b, _] in pixels.as_chunks::<4>().0 {
        if r > 220 && g > 220 && b > 220 {
            has_white_fill = true;
        }
        if r > 170 && g < 70 && b < 70 {
            has_red_outline = true;
        }
        if g > 140 && r < 80 && b < 80 {
            has_green_shadow = true;
        }
        if b > 120 && r < 70 && g < 110 {
            has_blue_underlay = true;
        }
    }
    assert!(has_white_fill, "expected MSDF white glyph fill pixels");
    assert!(has_red_outline, "expected MSDF red outline stroke pixels");
    assert!(has_green_shadow, "expected MSDF green drop-shadow pixels");
    assert!(
        has_blue_underlay,
        "expected MSDF blue dilated underlay pixels"
    );
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn rotated_and_world_space_small_text_route_to_msdf_and_hit_layout_cache() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 256, 128);

    // Build rotated <=28px screen text + WorldSpace <=28px text.
    let mut overlay_stream = ResolvedUiDrawStream {
        sorting_order: 0,
        ..Default::default()
    };
    overlay_stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 10,
        guid: None,
        alpha: 1.0,
        isolated: false,
        bounds: UiRect::new(20.0, 20.0, 140.0, 60.0),
        transform: UiRenderTransform {
            translation: [0.0, 0.0],
            scale: [1.0, 1.0],
            rotation_deg: 22.5,
            shear: [0.0, 0.0],
            pivot: [0.5, 0.5],
        },
        filters: Vec::new(),
        blend_mode: *b"norm",
    });
    overlay_stream.items.push(make_text_run(
        "Rotated14",
        UiRect::new(20.0, 20.0, 140.0, 60.0),
        14.0,
        [1.0; 4],
        None,
        UiTextEffects::default(),
    ));
    overlay_stream.items.push(ResolvedUiDrawItem::PopLayer);

    let mut world_stream = ResolvedUiDrawStream {
        sorting_order: 1,
        ..Default::default()
    };
    world_stream.items.push(make_text_run(
        "World14",
        UiRect::new(0.0, 0.0, 100.0, 40.0),
        14.0,
        [0.9, 0.9, 1.0, 1.0],
        None,
        UiTextEffects::default(),
    ));

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream: overlay_stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [256.0, 128.0],
        },
    });
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream: world_stream,
        projection: UiCanvasProjection::WorldSpace {
            view_proj_col_major: glam::Mat4::IDENTITY.to_cols_array(),
            world_model_col_major: glam::Mat4::IDENTITY.to_cols_array(),
            canvas_logical_size: [100.0, 40.0],
            pixels_per_unit: 80.0,
            depth_test: false,
        },
    });

    for frame in 0..2 {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        renderer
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
                    quality_tier: UiQualityTier::Ultra,
                    hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
                },
            )
            .expect("rotated + world render succeeds");
        gpu.queue.submit(Some(encoder.finish()));

        assert!(
            renderer
                .last_plan()
                .batches
                .iter()
                .all(|b| b.texture_index == GLYPH_MSDF_ATLAS_INDEX),
            "both rotated 14px and WorldSpace 14px text must use MSDF atlas (frame {frame})"
        );
    }

    let stats = renderer.glyph_cache_stats();
    assert_eq!(stats.bitmap_atlas.active_entries, 0);
    assert!(stats.msdf_atlas.active_entries > 0);
    assert!(stats.shaped_text.hits >= 2);
    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn gpu_atlas_overflow_and_lru_eviction_stress_across_frames() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    // Intentionally small atlases (96x96 bitmap, 128x128 MSDF, capacity 6 shaped paragraphs)
    // to force real multi-frame LRU eviction under continuous rendering.
    let mut renderer = UnifiedUiRenderer::with_glyph_config(
        &gpu.device,
        &gpu.queue,
        UiGlyphCacheConfig {
            bitmap_atlas_size: 96,
            msdf_atlas_size: 128,
            shaped_cache_capacity: 6,
        },
    );
    let target = OffscreenTarget::new(&gpu.device, 256, 128);
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789@#";

    for frame in 0..14_usize {
        let start = (frame * 5) % (alphabet.len() - 5);
        let slice = &alphabet[start..start + 5];
        let mut stream = ResolvedUiDrawStream::default();
        stream.items.push(make_text_run(
            slice,
            UiRect::new(8.0, 8.0, 240.0, 38.0),
            20.0,
            [1.0, 1.0, 1.0, 1.0],
            None,
            UiTextEffects::default(),
        ));
        stream.items.push(make_text_run(
            slice,
            UiRect::new(8.0, 48.0, 240.0, 118.0),
            44.0,
            [1.0, 0.85, 0.2, 1.0],
            None,
            UiTextEffects {
                outline_color: [0.8, 0.1, 0.1, 1.0],
                outline_width: 2.5,
                ..Default::default()
            },
        ));
        render_overlay(&gpu, &mut renderer, &target, stream);
    }

    let stats = renderer.glyph_cache_stats();
    assert!(
        stats.bitmap_atlas.eviction_count > 0,
        "tight 96x96 bitmap atlas must trigger LRU evictions across 14 distinct character frames"
    );
    assert!(
        stats.msdf_atlas.eviction_count > 0,
        "tight 128x128 MSDF atlas must trigger LRU evictions across 14 distinct character frames"
    );
    assert!(stats.shaped_text.evictions > 0);

    // Final frame pixels remain intact and visible after multi-wave LRU evictions.
    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    let non_black_pixels = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 100 || p[1] > 100 || p[2] > 100)
        .count();
    assert!(non_black_pixels >= 40);
    assert!(pollster::block_on(guard.pop()).is_none());
}
