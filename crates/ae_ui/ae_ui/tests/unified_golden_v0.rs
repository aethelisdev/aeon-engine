// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Offscreen `wgpu` Golden-Image v0 integration suite for [`UnifiedUiRenderer`] (`U4.1a`).
//!
//! Exercises actual GPU shader execution, SDF corner clipping & borders, `UiTextureRegistry`
//! slot resolution, `cosmic-text` glyph atlas upload & `[icon:...]` placement, Z-ordered
//! quad/text interleaving, nested `PushClip` hardware scissors, `BackdropFilter` `LoadOp::Load`
//! pass-splitting continuity, `WorldSpace` `Depth32Float` depth culling, and negative guards.

use std::sync::mpsc;

use ae_plugin_api::{EntityGuid, UiLayoutDirection, UiRect, UiRenderTransform, UiTextAlignment};
use ae_ui::UnifiedUiRenderer;
use ae_ui::core::UiQualityTier;
use ae_ui::core::rich_text::parser::INLINE_SLOT_CHAR;
use ae_ui::reactive::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiInlineIcon,
    ResolvedUiQuad, ResolvedUiTextRun,
};
use ae_ui::unified_renderer::{
    PassSplitValidator, UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot,
    UiRenderTargetSpec,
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
        label: Some("ae_ui_golden_v0_device"),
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
    _depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl OffscreenTarget {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ae_ui_golden_color"),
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

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ae_ui_golden_depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            texture,
            view,
            _depth_texture: depth_texture,
            depth_view,
            width,
            height,
        }
    }

    fn read_rgba8(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        let unpadded_bytes_per_row = self.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        let buf_size = u64::from(padded_bytes_per_row) * u64::from(self.height);

        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ae_ui_golden_readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("ae_ui_golden_readback_enc"),
        });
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
                    bytes_per_row: Some(padded_bytes_per_row),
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
        assert!(rx.recv().is_ok_and(|res| res.is_ok()));

        let mapped = slice
            .get_mapped_range()
            .expect("mapped GPU staging readback buffer must succeed");
        let mut pixels = vec![0_u8; (self.width * self.height * 4) as usize];
        for row in 0..self.height as usize {
            let src_start = row * (padded_bytes_per_row as usize);
            let dst_start = row * (unpadded_bytes_per_row as usize);
            pixels[dst_start..dst_start + (unpadded_bytes_per_row as usize)]
                .copy_from_slice(&mapped[src_start..src_start + (unpadded_bytes_per_row as usize)]);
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

fn solid_quad_item(
    node_bits: u64,
    z_index: i32,
    rect: UiRect,
    color: [f32; 4],
    texture_id: Option<u64>,
) -> ResolvedUiDrawItem {
    ResolvedUiDrawItem::Quad {
        node_bits,
        guid: Some(EntityGuid::from_raw(u128::from(node_bits))),
        z_index,
        quad: ResolvedUiQuad {
            rect,
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color,
            border_color: [0.0; 4],
            border_width: 0.0,
            corner_radius: 0.0,
            texture_id,
        },
    }
}

#[test]
fn golden_v0_sdf_rounded_quad_border_and_registered_texture_pixels() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 128);

    // Register a 4x4 opaque cyan texture under external ID 777.
    let cyan_4x4 = [0_u8, 255, 255, 255].repeat(16);
    assert!(
        renderer
            .register_rgba8_texture(&gpu.device, &gpu.queue, 777, 4, 4, &cyan_4x4)
            .is_some()
    );

    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 1,
        guid: None,
        z_index: 0,
        quad: ResolvedUiQuad {
            rect: UiRect::new(16.0, 16.0, 64.0, 64.0),
            uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
            color: [1.0, 0.0, 0.0, 1.0],
            border_color: [1.0, 1.0, 1.0, 1.0],
            border_width: 4.0,
            corner_radius: 12.0,
            texture_id: None,
        },
    });
    stream.items.push(solid_quad_item(
        2,
        1,
        UiRect::new(72.0, 16.0, 104.0, 48.0),
        [1.0; 4],
        Some(777),
    ));

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [128.0, 128.0],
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
                target_size: [128, 128],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::Ultra,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("valid pass plan must render cleanly");
    gpu.queue.submit(Some(encoder.finish()));

    assert_eq!(report.quad_count, 2);
    assert_eq!(PassSplitValidator::validate(renderer.last_plan()), Ok(()));

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    // SDF outer rounded corner pixel at (17, 17) must stay untouched black.
    assert!(pixel_at(&pixels, 128, 17, 17)[0] < 15);
    // Border strip pixel at (18, 40) must be bright white.
    let border_px = pixel_at(&pixels, 128, 18, 40);
    assert!(border_px[0] > 200 && border_px[1] > 200 && border_px[2] > 200);
    // Center of SDF quad at (40, 40) must be solid red.
    let center_px = pixel_at(&pixels, 128, 40, 40);
    assert!(center_px[0] > 240 && center_px[1] < 15 && center_px[2] < 15);
    // Registered cyan texture quad center at (88, 32).
    let tex_px = pixel_at(&pixels, 128, 88, 32);
    assert!(tex_px[0] < 15 && tex_px[1] > 240 && tex_px[2] > 240);

    // Hot-replace ID 777 with magenta and verify zero stale cyan leaks.
    let magenta_4x4 = [255_u8, 0, 255, 255].repeat(16);
    assert!(
        renderer
            .register_rgba8_texture(&gpu.device, &gpu.queue, 777, 4, 4, &magenta_4x4)
            .is_some()
    );
    let mut encoder2 = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    renderer
        .prepare_and_render(
            &gpu.device,
            &gpu.queue,
            &mut encoder2,
            &snapshot,
            UiRenderTargetSpec {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [128, 128],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::Ultra,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("texture replacement re-render succeeds");
    gpu.queue.submit(Some(encoder2.finish()));
    let pixels2 = target.read_rgba8(&gpu.device, &gpu.queue);
    let updated_px = pixel_at(&pixels2, 128, 88, 32);
    assert!(updated_px[0] > 240 && updated_px[1] < 15 && updated_px[2] > 240);

    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn golden_v0_unified_z_order_text_inline_icon_clip_and_overlap() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 256, 128);

    let star_yellow = [255_u8, 220, 0, 255].repeat(16);
    renderer.register_rgba8_texture(&gpu.device, &gpu.queue, 888, 4, 4, &star_yellow);

    let mut text = String::new();
    text.push(INLINE_SLOT_CHAR);
    text.push_str(" OK");

    let mut stream = ResolvedUiDrawStream::default();
    // Blue background panel at z = 0.
    stream.items.push(solid_quad_item(
        1,
        0,
        UiRect::new(10.0, 20.0, 240.0, 100.0),
        [0.0, 0.2, 0.85, 1.0],
        None,
    ));
    // Unified Z=1 rich text run with inline star icon.
    stream.items.push(ResolvedUiDrawItem::TextRun {
        node_bits: 2,
        guid: None,
        z_index: 1,
        run: ResolvedUiTextRun {
            bounds: UiRect::new(20.0, 32.0, 220.0, 84.0),
            text,
            font_size: 28.0,
            font_id: None,
            measured_size: [140.0, 34.0],
            line_count: 1,
            color: [1.0, 1.0, 1.0, 1.0],
            shadow_color: None,
            alignment: UiTextAlignment::Left,
            direction: UiLayoutDirection::Ltr,
            truncated_with_ellipsis: false,
            glyph_offsets: Vec::new(),
            glyph_alphas: Vec::new(),
            inline_icons: vec![ResolvedUiInlineIcon {
                glyph_index: 0,
                texture_id: 888,
                tint: [1.0; 4],
                size_px: 24.0,
            }],
            effects: Default::default(),
            links: Vec::new(),
        },
    });
    // Z=2 green quad overlapping the right half of the text region.
    stream.items.push(solid_quad_item(
        3,
        2,
        UiRect::new(110.0, 24.0, 230.0, 96.0),
        [0.0, 0.9, 0.1, 0.9],
        None,
    ));
    // Clipped red stripe extending past right clip edge (must be scissored out after x >= 150).
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 4,
        clip: ResolvedUiClipRect::rect_only(UiRect::new(20.0, 104.0, 150.0, 120.0)),
    });
    stream.items.push(solid_quad_item(
        5,
        3,
        UiRect::new(20.0, 104.0, 230.0, 120.0),
        [1.0, 0.0, 0.0, 1.0],
        None,
    ));
    stream.items.push(ResolvedUiDrawItem::PopClip);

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
                quality_tier: UiQualityTier::Ultra,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("text + inline icon + clip render succeeds");
    gpu.queue.submit(Some(encoder.finish()));

    assert!(report.glyph_count >= 2);
    assert_eq!(report.inline_icon_count, 1);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    // Verify at least one bright white glyph pixel rendered inside text region [40..105, 36..80].
    let mut found_white_glyph = false;
    let mut found_yellow_icon = false;
    for y in 30..85_u32 {
        for x in 18..108_u32 {
            let p = pixel_at(&pixels, 256, x, y);
            if p[0] > 210 && p[1] > 210 && p[2] > 210 {
                found_white_glyph = true;
            }
            if p[0] > 210 && p[1] > 180 && p[2] < 40 {
                found_yellow_icon = true;
            }
        }
    }
    assert!(
        found_white_glyph,
        "expected rasterized white text glyph pixels"
    );
    assert!(
        found_yellow_icon,
        "expected yellow [icon:star] pixels on text baseline"
    );

    // Overlapping z=2 green quad dominates z=0 blue and z=1 text.
    let overlap_px = pixel_at(&pixels, 256, 160, 56);
    assert!(overlap_px[1] > 180 && overlap_px[0] < 40);

    // Hardware scissor verification: inside clip (100, 112) is red; outside clip (180, 112) is black.
    let inside_clip = pixel_at(&pixels, 256, 100, 112);
    let outside_clip = pixel_at(&pixels, 256, 180, 112);
    assert!(inside_clip[0] > 240 && inside_clip[1] < 15);
    assert!(outside_clip[0] < 15 && outside_clip[1] < 15 && outside_clip[2] < 15);

    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn golden_v0_backdrop_filter_pass_split_preserves_prior_pixels_with_load_op_load() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 128);

    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(solid_quad_item(
        1,
        0,
        UiRect::new(16.0, 16.0, 112.0, 112.0),
        [1.0, 0.5, 0.0, 1.0],
        None,
    ));
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 2,
        rect: UiRect::new(40.0, 40.0, 88.0, 88.0),
        corner_radius: 8.0,
        blur_radius: 10.0,
    });
    stream.items.push(solid_quad_item(
        3,
        1,
        UiRect::new(48.0, 48.0, 80.0, 80.0),
        [0.5, 0.0, 1.0, 1.0],
        None,
    ));

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [128.0, 128.0],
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
                target_size: [128, 128],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::BLACK),
                quality_tier: UiQualityTier::Ultra,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("backdrop split pass plan executes cleanly");
    gpu.queue.submit(Some(encoder.finish()));

    assert_eq!(report.pass_slice_count, 2);
    assert_eq!(report.backdrop_split_count, 1);
    assert!(renderer.last_plan().slices[0].clear_on_load);
    assert!(!renderer.last_plan().slices[1].clear_on_load);
    assert!(renderer.last_plan().slices[1].after_backdrop_filter);

    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    // Pre-split orange quad pixel outside post-split box MUST survive LoadOp::Load.
    let survived_orange = pixel_at(&pixels, 128, 24, 24);
    assert!(survived_orange[0] > 235 && survived_orange[1] > 110 && survived_orange[2] < 20);
    // Post-split purple quad rendered cleanly over prior slice.
    let post_purple = pixel_at(&pixels, 128, 64, 64);
    assert!(post_purple[0] > 110 && post_purple[1] < 20 && post_purple[2] > 235);

    assert!(pollster::block_on(guard.pop()).is_none());
}

#[test]
fn golden_v0_world_space_depth_culling_and_negative_nan_resilience() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let guard = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 128);

    // Pre-clear depth buffer to 0.50 so z = 0.25 passes depth test and z = 0.75 is occluded.
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let _clear_depth = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ae_ui_golden_clear_depth_half"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.5),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
    }

    let mut near_stream = ResolvedUiDrawStream {
        sorting_order: 0,
        ..Default::default()
    };
    near_stream.items.push(solid_quad_item(
        1,
        0,
        UiRect::new(0.0, 0.0, 100.0, 100.0),
        [0.0, 1.0, 0.0, 1.0],
        None,
    ));

    let mut occluded_stream = ResolvedUiDrawStream {
        sorting_order: 1,
        ..Default::default()
    };
    // Also inject NaN layer transform to assert negative resilience alongside depth culling.
    occluded_stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 9,
        guid: None,
        alpha: f32::NAN,
        isolated: false,
        bounds: UiRect::new(0.0, 0.0, 100.0, 100.0),
        transform: UiRenderTransform {
            translation: [f32::NAN, 0.0],
            scale: [1.0, 1.0],
            rotation_deg: f32::INFINITY,
            shear: [0.0, 0.0],
            pivot: [0.5, 0.5],
        },
        filters: Vec::new(),
        blend_mode: *b"norm",
    });
    occluded_stream.items.push(solid_quad_item(
        2,
        0,
        UiRect::new(0.0, 0.0, 100.0, 100.0),
        [1.0, 0.0, 0.0, 1.0],
        None,
    ));
    occluded_stream.items.push(ResolvedUiDrawItem::PopLayer);

    // Map local [0..100, 0..100] around center NDC with Z = 0.25 (near) and Z = 0.75 (far).
    let identity_vp = glam::Mat4::IDENTITY.to_cols_array();
    let near_model = glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, 0.25)).to_cols_array();
    let far_model = glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, 0.75)).to_cols_array();

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream: near_stream,
        projection: UiCanvasProjection::WorldSpace {
            view_proj_col_major: identity_vp,
            world_model_col_major: near_model,
            canvas_logical_size: [100.0, 100.0],
            pixels_per_unit: 60.0,
            depth_test: true,
        },
    });
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream: occluded_stream,
        projection: UiCanvasProjection::WorldSpace {
            view_proj_col_major: identity_vp,
            world_model_col_major: far_model,
            canvas_logical_size: [100.0, 100.0],
            pixels_per_unit: 60.0,
            depth_test: true,
        },
    });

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
                depth_view: Some(&target.depth_view),
                target_size: [128, 128],
                scale_factor: 1.0,
                clear_color: None,
                quality_tier: UiQualityTier::Ultra,
                hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("world-space depth-tested canvases execute cleanly");
    gpu.queue.submit(Some(encoder.finish()));

    assert_eq!(report.pass_slice_count, 2);
    let pixels = target.read_rgba8(&gpu.device, &gpu.queue);
    // Center pixel shows near green canvas (z=0.25 <= 0.5), NOT occluded red canvas (z=0.75 > 0.5).
    let center = pixel_at(&pixels, 128, 64, 64);
    assert!(center[0] < 15 && center[1] > 235 && center[2] < 15);

    assert!(pollster::block_on(guard.pop()).is_none());
}
