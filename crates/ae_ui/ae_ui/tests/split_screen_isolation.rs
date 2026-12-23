// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless GPU integration tests verifying `UiCanvasProjection::SubViewportOverlay` projection
//! mapping, hardware scissor isolation across split-screen seams, and nested clip clamping (`U4.4a`).

#[path = "support/gpu.rs"]
mod gpu;

use ae_plugin_api::{UiMaskShape, UiRect};
use ae_ui::core::{UiHdrConfig, UiQualityTier};
use ae_ui::reactive::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
};
use ae_ui::unified_renderer::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderTargetSpec, UnifiedUiRenderer,
};
use gpu::{OffscreenTarget, pixel_at, try_create_headless_gpu};

fn quad_item(rect: UiRect, color: [f32; 4], node_bits: u64) -> ResolvedUiDrawItem {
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
fn exit_gate_sub_viewport_projection_and_degenerate_scissor_bounds() {
    let proj_p1 = UiCanvasProjection::SubViewportOverlay {
        screen_size: [128.0, 64.0],
        viewport_rect: UiRect::new(64.0, 0.0, 128.0, 64.0),
    };
    let m = glam::Mat4::from_cols_array_2d(&proj_p1.to_view_proj_cols());
    let local_tl = m * glam::Vec4::new(0.0, 0.0, 0.0, 1.0);
    let local_br = m * glam::Vec4::new(64.0, 64.0, 0.0, 1.0);
    assert!((local_tl.x - 0.0).abs() < 1e-5);
    assert!((local_tl.y - 1.0).abs() < 1e-5);
    assert!((local_br.x - 1.0).abs() < 1e-5);
    assert!((local_br.y + 1.0).abs() < 1e-5);
    assert_eq!(
        proj_p1.screen_scissor_rect(2.0, [256, 128]),
        Some([128, 0, 128, 128])
    );

    // Negative/non-finite/collapsed sub-viewports return empty scissor rects for clean culling.
    let bad = UiCanvasProjection::SubViewportOverlay {
        screen_size: [128.0, 64.0],
        viewport_rect: UiRect::new(f32::NAN, 0.0, 64.0, 64.0),
    };
    assert_eq!(bad.screen_scissor_rect(1.0, [128, 64]), Some([0, 0, 0, 0]));
    let empty = UiCanvasProjection::SubViewportOverlay {
        screen_size: [128.0, 64.0],
        viewport_rect: UiRect::new(10.0, 10.0, 10.0, 20.0),
    };
    assert_eq!(
        empty.screen_scissor_rect(1.0, [128, 64]),
        Some([0, 0, 0, 0])
    );
}

#[test]
fn exit_gate_gpu_split_screen_scissor_prevents_cross_viewport_bleed() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 64);

    // Player 0 (left half x=0..64) intentionally emits a red quad overflowing to local x=112.
    let mut s0 = ResolvedUiDrawStream {
        canvas_entity_bits: Some(1),
        sorting_order: 0,
        ..ResolvedUiDrawStream::default()
    };
    s0.items.push(quad_item(
        UiRect::new(0.0, 0.0, 112.0, 64.0),
        [1.0, 0.0, 0.0, 1.0],
        10,
    ));
    // Nested clip inside P0 must offset into P0's local origin and stay inside [0..64].
    s0.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 11,
        clip: ResolvedUiClipRect {
            rect: UiRect::new(16.0, 16.0, 96.0, 48.0),
            corner_radius: 0.0,
            shape: UiMaskShape::Rect,
        },
    });
    s0.items.push(quad_item(
        UiRect::new(0.0, 0.0, 96.0, 64.0),
        [0.0, 1.0, 0.0, 1.0],
        12,
    ));
    s0.items.push(ResolvedUiDrawItem::PopClip);

    // Player 1 (right half x=64..128) renders blue strictly across its own viewport.
    let mut s1 = ResolvedUiDrawStream {
        canvas_entity_bits: Some(2),
        sorting_order: 1,
        ..ResolvedUiDrawStream::default()
    };
    s1.items.push(quad_item(
        UiRect::new(0.0, 0.0, 64.0, 64.0),
        [0.0, 0.0, 1.0, 1.0],
        20,
    ));
    // Off-target sub-viewport canvas (empty scissor) must cull cleanly without panicking.
    let mut s_culled = ResolvedUiDrawStream {
        canvas_entity_bits: Some(3),
        sorting_order: 2,
        ..ResolvedUiDrawStream::default()
    };
    s_culled.items.push(quad_item(
        UiRect::new(0.0, 0.0, 64.0, 64.0),
        [1.0, 1.0, 0.0, 1.0],
        30,
    ));

    let mut snap = UiFrameSnapshot::new();
    snap.push_canvas(UiFrameCanvasPacket {
        stream: s0,
        projection: UiCanvasProjection::SubViewportOverlay {
            screen_size: [128.0, 64.0],
            viewport_rect: UiRect::new(0.0, 0.0, 64.0, 64.0),
        },
    });
    snap.push_canvas(UiFrameCanvasPacket {
        stream: s1,
        projection: UiCanvasProjection::SubViewportOverlay {
            screen_size: [128.0, 64.0],
            viewport_rect: UiRect::new(64.0, 0.0, 128.0, 64.0),
        },
    });
    snap.push_canvas(UiFrameCanvasPacket {
        stream: s_culled,
        projection: UiCanvasProjection::SubViewportOverlay {
            screen_size: [128.0, 64.0],
            viewport_rect: UiRect::new(200.0, 0.0, 264.0, 64.0),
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
            &snap,
            UiRenderTargetSpec {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [128, 64],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::TRANSPARENT),
                quality_tier: UiQualityTier::High,
                hdr: UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("split-screen render must pass validation");
    assert_eq!(report.culled_empty_clip_items, 1);
    gpu.queue.submit(Some(encoder.finish()));

    let px = target.read_pixels(&gpu.device, &gpu.queue);
    // P0 outer region stays red, nested clip center is green.
    assert_eq!(pixel_at(&px, 128, 4, 4), [255, 0, 0, 255]);
    assert_eq!(pixel_at(&px, 128, 32, 32), [0, 255, 0, 255]);
    assert_eq!(pixel_at(&px, 128, 63, 32), [0, 255, 0, 255]);
    // Seam pixel x=64 and P1 interior must remain pure blue with zero P0 red/green bleed.
    assert_eq!(pixel_at(&px, 128, 64, 32), [0, 0, 255, 255]);
    assert_eq!(pixel_at(&px, 128, 96, 32), [0, 0, 255, 255]);
}
