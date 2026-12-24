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
                depth_view: None,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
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
                depth_view: None,
                target_size: [0, 0],
                logical_size: [0.0, 0.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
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
                depth_view: None,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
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
                depth_view: None,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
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
                depth_view: None,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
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
    // Only the 2 interactive UiButton nodes are scanned (non-interactive canvas root is excluded).
    assert_eq!(pass.switch_scanner_mut().target_count(), 2);
}

#[test]
fn runtime_ui_pass_split_screen_subviewport_isolation_and_pointer_routing() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let target = OffscreenTarget::new(&gpu.device, 256, 128);
    let mut pass = UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);
    pass.set_split_layout(ae_ui::core::UiSplitScreenLayout::Horizontal2);
    pass.set_safe_area(ae_ui::core::SafeAreaInsets {
        left: 10.0,
        top: 6.0,
        right: 12.0,
        bottom: 8.0,
    });
    pass.player_router_mut()
        .bind_keyboard_mouse(ae_ui::flow::LocalPlayerId(0));
    pass.player_router_mut()
        .bind_gamepad(1, ae_ui::flow::LocalPlayerId(1));

    let mut world = World::new();
    let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
    let c0 = world.spawn((
        UiCanvas {
            player_index: Some(0),
            sorting_order: 0,
            ..UiCanvas::default()
        },
        full,
    ));
    let btn_p0 = world.spawn((
        Parent(c0),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [10.0, 10.0], [60.0, 30.0])
        },
        ae_plugin_api::UiButton::new("P0"),
    ));
    let c1 = world.spawn((
        UiCanvas {
            player_index: Some(1),
            sorting_order: 1,
            ..UiCanvas::default()
        },
        full,
    ));
    let btn_p1 = world.spawn((
        Parent(c1),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [10.0, 10.0], [60.0, 30.0])
        },
        ae_plugin_api::UiButton::new("P1"),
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
                depth_view: None,
                target_size: [256, 128],
                logical_size: [256.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
            },
            1.0 / 60.0,
        )
        .expect("split-screen render ok")
        .expect("non-empty split report");
    gpu.queue.submit(Some(enc.finish()));
    assert!(report.pass_slice_count >= 2);

    let vps = pass.last_viewports();
    assert_eq!(vps.len(), 2);
    assert_eq!(vps[0].safe_area.right, 0.0);
    assert_eq!(vps[1].safe_area.left, 0.0);
    assert_eq!(vps[0].safe_area.left, 10.0);
    assert_eq!(vps[1].safe_area.right, 12.0);

    // Player 0 hits own button inside left half, but cannot click across into Player 1.
    let hit0 = pass.hit_test_pointer(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [25.0, 20.0],
    );
    assert_eq!(hit0.as_ref().and_then(|(_, o)| o.hit_entity), Some(btn_p0));
    assert!(
        pass.hit_test_pointer(
            &world,
            ae_ui::flow::UiInputDeviceId::KeyboardMouse,
            [150.0, 20.0]
        )
        .is_none()
    );

    // Player 1 hits own button via local transformed coordinates [22.0, 20.0].
    let hit1 = pass.hit_test_pointer(
        &world,
        ae_ui::flow::UiInputDeviceId::Gamepad(1),
        [150.0, 20.0],
    );
    assert_eq!(hit1.as_ref().and_then(|(_, o)| o.hit_entity), Some(btn_p1));
    assert_eq!(hit1.and_then(|(_, o)| o.local_pointer), Some([22.0, 20.0]));

    // Unbound device is cleanly rejected during split-screen play.
    assert!(
        pass.hit_test_pointer(
            &world,
            ae_ui::flow::UiInputDeviceId::Touch(99),
            [25.0, 20.0]
        )
        .is_none()
    );
}

#[test]
fn runtime_ui_pass_alpha_hit_mask_passes_through_transparent_pixels() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let target = OffscreenTarget::new(&gpu.device, 128, 128);
    let mut pass = UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);

    // 2x2 RGBA mask: top-left transparent, top-right opaque.
    let rgba = [
        0, 0, 0, 0, // (0,0) transparent
        255, 0, 0, 255, // (1,0) opaque
        0, 255, 0, 0, // (0,1) transparent
        0, 0, 255, 255, // (1,1) opaque
    ];
    let encoded = ae_ui::core::CpuAlphaHitMask::from_rgba8(2, 2, &rgba, 0.5)
        .expect("build mask")
        .encode_binary();
    let decoded = ae_ui::core::CpuAlphaHitMask::decode_binary(&encoded).expect("decode AEHM");
    let guid = ae_plugin_api::AssetGuid::from_raw(0xA1FA_0001);
    pass.alpha_masks_mut().insert(guid, decoded);
    pass.register_sprite_asset_guid(77, guid);

    let mut world = World::new();
    let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
    let canvas_ent = world.spawn((UiCanvas::default(), full));
    let bg_panel = world.spawn((
        Parent(canvas_ent),
        UiElement {
            pivot: [0.0, 0.0],
            z_index: 0,
            ..UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [0.0, 0.0], [100.0, 100.0])
        },
        UiPanel::default(),
    ));
    let fg_image = world.spawn((
        Parent(canvas_ent),
        UiElement {
            pivot: [0.0, 0.0],
            z_index: 5,
            alpha_hit_test_threshold: Some(0.5),
            ..UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [0.0, 0.0], [100.0, 100.0])
        },
        ae_plugin_api::UiImage {
            sprite_id: Some(77),
            ..ae_plugin_api::UiImage::default()
        },
    ));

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
                depth_view: None,
                target_size: [128, 128],
                logical_size: [128.0, 128.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::High,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
            },
            1.0 / 60.0,
        )
        .expect("render ok");
    gpu.queue.submit(Some(enc.finish()));

    // Transparent left half passes through to background panel; opaque right half hits image.
    let miss_fg_tl = pass.hit_test_pointer(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [25.0, 25.0],
    );
    assert_eq!(miss_fg_tl.and_then(|(_, o)| o.hit_entity), Some(bg_panel));
    let miss_fg_bl = pass.hit_test_pointer(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [25.0, 75.0],
    );
    assert_eq!(miss_fg_bl.and_then(|(_, o)| o.hit_entity), Some(bg_panel));

    let hit_fg_tr = pass.hit_test_pointer(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [75.0, 25.0],
    );
    assert_eq!(hit_fg_tr.and_then(|(_, o)| o.hit_entity), Some(fg_image));
    let hit_fg_br = pass.hit_test_pointer(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [75.0, 75.0],
    );
    assert_eq!(hit_fg_br.and_then(|(_, o)| o.hit_entity), Some(fg_image));

    // Non-finite pointer coordinate cleanly rejected.
    assert!(
        pass.hit_test_pointer(
            &world,
            ae_ui::flow::UiInputDeviceId::KeyboardMouse,
            [f32::NAN, 25.0],
        )
        .is_none()
    );

    // Full DOM PointerDown -> PointerUp -> Click propagation updates focus & click trace.
    let down = pass.dispatch_pointer_event(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [75.0, 25.0],
        ae_ui::flow::UiEventKind::PointerDown { button: 0 },
    );
    assert_eq!(down.as_ref().map(|(e, _)| *e), Some(fg_image));
    let up = pass.dispatch_pointer_event(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [75.0, 25.0],
        ae_ui::flow::UiEventKind::PointerUp { button: 0 },
    );
    assert_eq!(
        up.as_ref().map(|(_, t)| t.kind),
        Some(ae_ui::flow::UiEventKind::Click { button: 0 })
    );

    // Cancelled press clears active press without firing a spurious Click.
    let _ = pass.dispatch_pointer_event(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [75.0, 25.0],
        ae_ui::flow::UiEventKind::PointerDown { button: 0 },
    );
    pass.cancel_active_press();
    let up_after_cancel = pass.dispatch_pointer_event(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [75.0, 25.0],
        ae_ui::flow::UiEventKind::PointerUp { button: 0 },
    );
    assert_eq!(
        up_after_cancel.as_ref().map(|(_, t)| t.kind),
        Some(ae_ui::flow::UiEventKind::PointerUp { button: 0 })
    );
}

#[test]
fn preload_vram_and_registered_texture_bytes_feed_budget_warnings() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut pass = UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 64, 64);

    let mut world = World::new();
    let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
    let canvas_ent = world.spawn((UiCanvas::default(), full));
    world.spawn((
        Parent(canvas_ent),
        full,
        UiPanel {
            background_color: [0.2, 0.6, 0.9, 1.0],
            ..UiPanel::default()
        },
    ));

    let rgba = vec![255_u8; 64 * 64 * 4];
    let _slot = pass
        .renderer_mut()
        .register_rgba8_texture(&gpu.device, &gpu.queue, 777, 64, 64, &rgba)
        .expect("register rgba8 texture");

    // First render baseline VRAM including registered 64x64 RGBA8 texture (16 KiB).
    let mut enc0 = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = pass
        .render_world(
            &gpu.device,
            &gpu.queue,
            &mut enc0,
            &world,
            RuntimeUiRenderTarget {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [64, 64],
                logical_size: [64.0, 64.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::Low,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("baseline render ok");
    gpu.queue.submit(Some(enc0.finish()));
    let base_vram = pass.renderer().last_vram_bytes();

    // Reporting active screen preload assets pushes VRAM cleanly past Low tier 16 MiB budget.
    let preload = 20 * 1024 * 1024_u64;
    pass.set_preload_vram_bytes(preload);
    let mut enc1 = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = pass
        .render_world(
            &gpu.device,
            &gpu.queue,
            &mut enc1,
            &world,
            RuntimeUiRenderTarget {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [64, 64],
                logical_size: [64.0, 64.0],
                scale_factor: 1.0,
                quality_tier: UiQualityTier::Low,
                hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("preload render ok");
    gpu.queue.submit(Some(enc1.finish()));
    assert_eq!(pass.renderer().last_vram_bytes(), base_vram + preload);
    assert!(
        pass.renderer().last_budget_warnings().iter().any(|w| {
            w.kind == ae_ui::unified_renderer::UiBudgetWarningKind::VramBudgetExceeded
        })
    );
}

#[test]
fn static_atlas_alias_remaps_sprite_id_and_samples_uploaded_quadrant() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut pass = UnifiedRuntimeUiPass::new(&gpu.device, &gpu.queue);
    // 2x2 RGBA8 atlas: top-left red, top-right green, bottom-left blue, bottom-right white.
    let atlas_pixels: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let atlas_id = 9001u64;
    let sprite_id = 4242u64;
    pass.renderer_mut().register_rgba8_texture(
        &gpu.device,
        &gpu.queue,
        atlas_id,
        2,
        2,
        &atlas_pixels,
    );
    let region = ae_ui::core::UiAtlasRegion {
        id: "Content/ui/green.png".to_owned(),
        x: 1,
        y: 0,
        width: 1,
        height: 1,
        uv_min: [0.5, 0.0],
        uv_max: [1.0, 0.5],
    };
    pass.renderer_mut()
        .register_atlas_sprite_alias(sprite_id, atlas_id, region);

    let mut world = World::new();
    let canvas_ent = world.spawn((
        UiCanvas::default(),
        UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
    ));
    world.spawn((
        Parent(canvas_ent),
        UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
        ae_plugin_api::UiImage {
            sprite_id: Some(sprite_id),
            tint: [1.0; 4],
            ..ae_plugin_api::UiImage::default()
        },
    ));

    let target = OffscreenTarget::new(&gpu.device, 32, 32);
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    pass.render_world(
        &gpu.device,
        &gpu.queue,
        &mut enc,
        &world,
        RuntimeUiRenderTarget {
            color_view: &target.view,
            color_texture: Some(&target.texture),
            color_format: wgpu::TextureFormat::Rgba8Unorm,
            depth_view: None,
            target_size: [32, 32],
            logical_size: [32.0, 32.0],
            scale_factor: 1.0,
            quality_tier: UiQualityTier::High,
            hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
        },
    )
    .expect("atlas render ok");
    gpu.queue.submit(Some(enc.finish()));
    let pixels = target.read_pixels(&gpu.device, &gpu.queue);
    let mid = gpu::pixel_at(&pixels, 32, 16, 16);
    assert!(
        mid[1] > 200 && mid[0] < 40 && mid[2] < 40,
        "Expected green atlas quadrant sample, got {:?}",
        mid
    );
}

#[test]
fn edit_mode_diagnostics_runs_pick_at_records_timing_and_clears_stale_warnings() {
    let Some(ctx) = try_create_headless_gpu() else {
        return;
    };
    let mut pass = UnifiedRuntimeUiPass::new(&ctx.device, &ctx.queue);
    pass.set_debugger_capture_enabled(true);

    let mut world = World::new();
    let canvas = world.spawn((
        UiCanvas::default(),
        UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
    ));
    let btn = world.spawn((
        Parent(canvas),
        UiElement::new(ae_plugin_api::UiAnchor::TopLeft, [10.0, 10.0], [80.0, 30.0]),
        ae_plugin_api::UiButton::new("EditBtn"),
    ));

    let mut dst_debugger = ae_ui::live_debugger::UiDebuggerState::new();
    dst_debugger
        .budget_warnings
        .push("stale play warning".to_owned());
    pass.sync_debugger_into(&mut dst_debugger);
    assert!(dst_debugger.budget_warnings.is_empty());

    let _ = pass.dispatch_pointer_event(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [24.0, 24.0],
        ae_ui::flow::UiEventKind::PointerMove,
    );
    let style_engine = ae_ui::reactive::UiStyleEngine::new();
    pass.capture_edit_mode_diagnostics(&world, [256.0, 256.0], 1.0, &style_engine, &[]);
    pass.sync_debugger_into(&mut dst_debugger);

    assert!(dst_debugger.budget_warnings.is_empty());
    assert_eq!(dst_debugger.inspector_trace.last_hit_entity, Some(btn));
    assert!(dst_debugger.cpu_profiler.recorded_entity_count() > 0);
}

#[test]
fn clicking_rich_text_link_emits_href_event_from_runtime_pass() {
    let Some(ctx) = try_create_headless_gpu() else {
        return;
    };
    let target = OffscreenTarget::new(&ctx.device, 256, 128);
    let mut pass = UnifiedRuntimeUiPass::new(&ctx.device, &ctx.queue);

    let mut world = World::new();
    let canvas = world.spawn((
        UiCanvas::default(),
        UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
    ));
    let link_ent = world.spawn((
        Parent(canvas),
        UiElement {
            pivot: [0.0, 0.0],
            raycast_target: true,
            ..UiElement::new(
                ae_plugin_api::UiAnchor::TopLeft,
                [10.0, 10.0],
                [200.0, 32.0],
            )
        },
        ae_plugin_api::UiText {
            text: "<a href=\"https://example.invalid\">Docs</a>".to_owned(),
            font_size: 16.0,
            ..ae_plugin_api::UiText::default()
        },
    ));

    let mut enc = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    pass.render_world(
        &ctx.device,
        &ctx.queue,
        &mut enc,
        &world,
        RuntimeUiRenderTarget {
            color_view: &target.view,
            color_texture: Some(&target.texture),
            color_format: wgpu::TextureFormat::Rgba8Unorm,
            depth_view: None,
            target_size: [256, 128],
            logical_size: [256.0, 128.0],
            scale_factor: 1.0,
            quality_tier: UiQualityTier::High,
            hdr: ae_ui::core::UiHdrConfig::SDR_IDENTITY,
        },
    )
    .expect("render link text");

    // Click inside link rect emits href event.
    let _ = pass.dispatch_pointer_event(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [20.0, 26.0],
        ae_ui::flow::UiEventKind::PointerDown { button: 0 },
    );
    let clicks = pass.drain_clicked_links();
    assert_eq!(
        clicks,
        vec![(link_ent, "https://example.invalid".to_owned(), 0)]
    );

    // Negative: click outside link rect emits no link event.
    let _ = pass.dispatch_pointer_event(
        &world,
        ae_ui::flow::UiInputDeviceId::KeyboardMouse,
        [240.0, 110.0],
        ae_ui::flow::UiEventKind::PointerDown { button: 0 },
    );
    assert!(pass.drain_clicked_links().is_empty());
}
