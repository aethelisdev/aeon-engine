// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Golden-image offscreen `wgpu` verification and boundary tests for the out-of-core
//! `ui_widget_gallery` showcase (Minimap, `UiWorldAnchor` Nameplate, Floating Damage Numbers).

#[path = "../../../crates/ae_ui/ae_ui/tests/support/gpu.rs"]
mod gpu;

use ae_plugin_api::UiRect;
use ae_ui::core::{UiHdrConfig, UiQualityTier};
use ae_ui::unified_renderer::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderTargetSpec,
    UnifiedUiRenderer, compare_rgba8_images,
};
use glam::camera::rh::proj::directx::perspective;
use gpu::{OffscreenTarget, pixel_at, try_create_headless_gpu};
use ui_widget_gallery::{
    FloatingDamagePool, GALLERY_CANVAS_SIZE, MinimapBlip, MinimapConfig, NameplateInput,
    build_gallery_draw_stream, build_nameplate_placement, project_minimap_blips,
};

#[test]
fn gallery_widgets_handle_clamping_culling_and_invalid_inputs() {
    // Distant blip clamps cleanly onto inscribed circle radius.
    let map_rect = UiRect::new(0.0, 0.0, 100.0, 100.0);
    let blips = project_minimap_blips(
        &MinimapConfig {
            center_xz: [0.0, 0.0],
            yaw_rad: 0.0,
            radius_meters: 50.0,
            widget_rect: map_rect,
            circular_clamp: true,
        },
        &[
            MinimapBlip {
                id: 1,
                world_xz: [500.0, 0.0],
                color: [1.0; 4],
                size_px: 3.0,
            },
            MinimapBlip {
                id: 2,
                world_xz: [f32::NAN, 0.0],
                color: [1.0; 4],
                size_px: 3.0,
            },
        ],
    );
    assert_eq!(blips.len(), 1);
    assert!(blips[0].clamped_to_edge);
    assert!((blips[0].screen_pos[0] - 100.0).abs() < 1e-4);

    // Behind-camera world anchor is hidden cleanly.
    let behind_proj = perspective(1.0, 1.6, 0.1, 100.0).to_cols_array();
    let hidden = build_nameplate_placement(&NameplateInput {
        view_proj_col_major: behind_proj,
        viewport_rect: UiRect::new(0.0, 0.0, 320.0, 200.0),
        target_world_pos: [0.0, 0.0, 5.0],
        height_offset_m: 0.0,
        fill_ratio: 0.5,
        size_px: [80.0, 12.0],
    });
    assert!(!hidden.visible);

    // Floating damage pool rejects NaN/zero and obeys reduce_motion.
    let mut pool = FloatingDamagePool::new(2);
    assert!(!pool.spawn(f32::NAN, [0.0, 0.0], [0.0, -10.0], 1.0, [1.0; 4]));
    assert!(!pool.spawn(50.0, [0.0, 0.0], [0.0, -10.0], 0.0, [1.0; 4]));
    assert!(pool.spawn(25.0, [10.0, 20.0], [0.0, -40.0], 1.0, [1.0; 4]));
    pool.step(0.5, true);
    assert_eq!(pool.entries()[0].position, [10.0, 20.0]);
    assert!((pool.entries()[0].alpha() - 0.5).abs() < 1e-5);
}

#[test]
fn gallery_showcase_renders_deterministically_through_unified_ui_renderer() {
    let Some(gpu) = try_create_headless_gpu() else {
        let msg = "SKIPPED gallery_showcase_renders_deterministically_through_unified_ui_renderer: no headless wgpu adapter available";
        if std::env::var("REQUIRE_GPU_GOLDEN").is_ok_and(|v| v == "1") {
            panic!("{msg}");
        }
        log::warn!("{msg}");
        return;
    };
    let w = GALLERY_CANVAS_SIZE[0] as u32;
    let h = GALLERY_CANVAS_SIZE[1] as u32;
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, w, h);

    let render_once = |r: &mut UnifiedUiRenderer| {
        let mut snapshot = UiFrameSnapshot::new();
        snapshot.push_canvas(UiFrameCanvasPacket {
            stream: build_gallery_draw_stream(),
            projection: UiCanvasProjection::ScreenSpaceOverlay {
                logical_size: GALLERY_CANVAS_SIZE,
            },
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let spec = UiRenderTargetSpec {
            color_view: &target.view,
            color_texture: Some(&target.texture),
            color_format: wgpu::TextureFormat::Rgba8Unorm,
            depth_view: None,
            target_size: [w, h],
            scale_factor: 1.0,
            clear_color: Some(wgpu::Color {
                r: 0.04,
                g: 0.05,
                b: 0.08,
                a: 1.0,
            }),
            quality_tier: UiQualityTier::High,
            hdr: UiHdrConfig::SDR_IDENTITY,
        };
        let _ = r.prepare_and_render(&gpu.device, &gpu.queue, &mut encoder, &snapshot, spec);
        gpu.queue.submit(Some(encoder.finish()));
        target.read_pixels(&gpu.device, &gpu.queue)
    };

    let frame_a = render_once(&mut renderer);
    let frame_b = render_once(&mut renderer);

    let diff = compare_rgba8_images(&frame_a, &frame_b, w, h, 1).expect("compare frames");
    assert_eq!(diff.differing_pixels, 0);
    assert!((diff.ssim - 1.0).abs() < 1e-6);

    // Minimap center pixel should reflect the bright green player blip.
    let center = pixel_at(&frame_a, w, 64, 64);
    assert!(center[1] > 180 && center[1] > center[0]);

    // Compare against the disk-stored reference Golden PNG (run with UPDATE_GOLDEN=1 to refresh).
    let golden_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden/gallery_showcase.png");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        if let Some(parent) = golden_path.parent() {
            std::fs::create_dir_all(parent).expect("create golden dir");
        }
        let img = image::RgbaImage::from_raw(w, h, frame_a).expect("rgba buffer");
        img.save(&golden_path).expect("save golden png");
        return;
    }
    let expected = image::open(&golden_path)
        .expect("golden reference png missing; generate with UPDATE_GOLDEN=1")
        .to_rgba8();
    assert_eq!(expected.width(), w);
    assert_eq!(expected.height(), h);
    let golden_diff =
        compare_rgba8_images(&frame_a, expected.as_raw(), w, h, 2).expect("compare golden png");
    assert!(
        golden_diff.ssim >= 0.99,
        "golden SSIM regression: {} (differing: {})",
        golden_diff.ssim,
        golden_diff.differing_pixels
    );
    // Allow tiny cross-backend rasterization/edge rounding differences (e.g. DX12/WARP vs Vulkan/Metal)
    // while keeping strict SSIM and a tight 0.2% differing-pixel ceiling.
    let max_cross_backend_diff = ((w * h) / 500) as usize;
    assert!(
        golden_diff.differing_pixels <= max_cross_backend_diff,
        "golden differing pixel regression: {} > {} (ssim={})",
        golden_diff.differing_pixels,
        max_cross_backend_diff,
        golden_diff.ssim
    );
}
