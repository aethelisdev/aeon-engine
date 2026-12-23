// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end verification for [`UnifiedRuntimeUiPass`] driving [`UnifiedUiRenderer`] directly
//! from ECS [`UiCanvas`] trees across empty, collapsed, and populated worlds.

#[path = "support/gpu.rs"]
mod gpu;

use ae_ecs::World;
use ae_plugin_api::{Parent, UiCanvas, UiElement, UiPanel};
use ae_ui::core::UiQualityTier;
use ae_ui::{RuntimeUiRenderTarget, UnifiedRuntimeUiPass, world_has_ui_canvas};
use gpu::{OffscreenTarget, pixel_at, try_create_headless_gpu};

#[test]
fn runtime_ui_pass_renders_ecs_canvas_and_skips_empty_or_collapsed_targets() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut pass = UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 128);

    // 1. Empty world without UiCanvas returns Ok(None) cleanly.
    let mut world = World::new();
    assert!(!world_has_ui_canvas(&world));
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let empty_res = pass
        .render_world(
            &gpu.device,
            &gpu.queue,
            &mut enc,
            &world,
            RuntimeUiRenderTarget {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
            },
        )
        .expect("empty world ok");
    assert!(empty_res.is_none());
    gpu.queue.submit(Some(enc.finish()));

    // 2. Spawn a UiCanvas root with a red full-coverage UiPanel child.
    let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
    let canvas_ent = world.spawn((UiCanvas::default(), full));
    let _panel_ent = world.spawn((
        Parent(canvas_ent),
        full,
        UiPanel {
            background_color: [1.0, 0.0, 0.0, 1.0],
            ..UiPanel::default()
        },
    ));
    assert!(world_has_ui_canvas(&world));

    // Collapsed 0x0 target returns Ok(None) safely.
    let mut enc0 = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let zero_res = pass
        .render_world(
            &gpu.device,
            &gpu.queue,
            &mut enc0,
            &world,
            RuntimeUiRenderTarget {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                target_size: [0, 0],
                logical_size: [0.0, 0.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
            },
        )
        .expect("zero target ok");
    assert!(zero_res.is_none());
    gpu.queue.submit(Some(enc0.finish()));

    // Full render draws the red panel onto the offscreen target via UnifiedUiRenderer.
    let mut enc1 = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let report = pass
        .render_world(
            &gpu.device,
            &gpu.queue,
            &mut enc1,
            &world,
            RuntimeUiRenderTarget {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
            },
        )
        .expect("render ok")
        .expect("non-empty report");
    gpu.queue.submit(Some(enc1.finish()));
    assert!(report.batch_count > 0);
    assert!(pass.last_report().is_some());

    let pixels = target.read_pixels(&gpu.device, &gpu.queue);
    let center = pixel_at(&pixels, 128, 64, 64);
    assert!(center[0] > 220 && center[1] < 20 && center[2] < 20);
    assert!(pass.renderer().last_vram_bytes() > 0);
}

#[test]
fn runtime_ui_pass_coalesces_adjacent_batches_and_steps_particles() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut pass = UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 128);
    let mut world = World::new();

    let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
    let canvas_ent = world.spawn((UiCanvas::default(), full));
    for i in 0..8 {
        let x = i as f32 * 10.0;
        world.spawn((
            Parent(canvas_ent),
            UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [x, 8.0], [8.0, 8.0]),
            UiPanel {
                background_color: [0.2, 0.6, 0.9, 1.0],
                ..UiPanel::default()
            },
        ));
    }
    world.spawn((
        Parent(canvas_ent),
        UiElement::new(ae_plugin_api::UiAnchor::Center, [0.0, 0.0], [16.0, 16.0]),
        ae_plugin_api::UiParticleEmitter {
            enabled: true,
            emission_rate: 120.0,
            max_particles: 16,
            ..ae_plugin_api::UiParticleEmitter::default()
        },
    ));

    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let report = pass
        .render_world_with_dt(
            &gpu.device,
            &gpu.queue,
            &mut enc,
            &world,
            RuntimeUiRenderTarget {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
            },
            0.25,
        )
        .expect("render ok")
        .expect("report");
    gpu.queue.submit(Some(enc.finish()));

    // All 8 solid panels + emitted particle quads coalesce into a single draw batch.
    assert_eq!(report.batch_count, 1);
    assert!(report.quad_count > 8);
    assert!(pass.renderer().last_vram_bytes() > 0);
}

#[test]
fn runtime_ui_pass_emits_accesskit_live_regions_and_steps_switch_access() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut pass = UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 128, 128);
    let mut world = World::new();

    let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
    let canvas_ent = world.spawn((UiCanvas::default(), full));
    let btn_a = world.spawn((
        Parent(canvas_ent),
        UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [8.0, 8.0], [40.0, 20.0]),
        ae_plugin_api::UiButton::new("Start"),
    ));
    let _btn_b = world.spawn((
        Parent(canvas_ent),
        UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [8.0, 40.0], [40.0, 20.0]),
        ae_plugin_api::UiButton::new("Quit"),
    ));

    pass.set_accessibility(ae_ui::core::UiAccessibilitySettings {
        screen_reader_enabled: true,
        ..ae_ui::core::UiAccessibilitySettings::DEFAULT
    });
    pass.set_entity_live_region(btn_a, Some(ae_ui::core::UiLiveRegionPoliteness::Assertive));
    pass.set_switch_access_enabled(true);
    pass.switch_scanner_mut().mode = ae_ui::core::UiSwitchScanMode::AutoTimer { interval_sec: 0.5 };
    let _ = pass.live_regions_mut().announce(
        ae_ui::core::UiLiveRegionPoliteness::Assertive,
        "Menu ready",
        true,
    );
    let mut tts = ae_ui::core::RecordingTtsBackend::default();
    assert_eq!(pass.flush_live_regions_to_tts(&mut tts), 1);
    assert_eq!(tts.stop_count, 1);

    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = pass
        .render_world_with_dt(
            &gpu.device,
            &gpu.queue,
            &mut enc,
            &world,
            RuntimeUiRenderTarget {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
            },
            0.6,
        )
        .expect("render ok");
    gpu.queue.submit(Some(enc.finish()));

    let update = pass
        .take_last_a11y_update()
        .expect("AccessKit TreeUpdate must be emitted");
    assert!(
        update
            .nodes
            .iter()
            .any(|(_, node)| node.live() == Some(accesskit::Live::Assertive))
    );
    assert_eq!(pass.switch_scanner_mut().target_count(), 3);
}
