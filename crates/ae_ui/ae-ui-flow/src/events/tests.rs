// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    AffineMatrix2D, UiAdvancedHitContext, UiEventControl, UiEventKind, UiEventPhase,
    WorldSpaceCanvasPlane, WorldSpaceRay, compute_hierarchy_transforms_2d, dispatch_dom_event,
    hit_test_advanced, project_world_ray_to_canvas_px,
};
use crate::layers::{LocalPlayerId, UiLayerKind, UiLayerStack};
use ae_plugin_api::{
    AssetGuid, UiAnchor, UiCanvas, UiCanvasGroup, UiElement, UiImage, UiRenderTransform,
};
use ae_ui_core::alpha_mask::{CpuAlphaHitMask, CpuAlphaHitMaskRegistry};
use ae_ui_core::traits::MonospaceMockTextMeasurer;
use ae_ui_test::test_driver::UiTestDriver;
use std::collections::BTreeMap;

#[test]
fn exit_gate_inv_world_matrix_2d_rotated_hierarchical_and_singular_hit_test() {
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    // Element centered at (200, 120) with size [200, 40], rotated 90 degrees CCW/CW around pivot (0.5, 0.5).
    // Visual rect before transform: [100..300, 100..140].
    // After 90 deg rotation around center (200, 120), rotated box spans [180..220, 20..220].
    let rotated_btn = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [100.0, 100.0], [200.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert_one(
        rotated_btn,
        UiRenderTransform {
            rotation_deg: 90.0,
            ..Default::default()
        },
    );

    // Child nested inside a translated parent inherits parent matrix chain cleanly.
    let shifted_parent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            raycast_target: false,
            ..UiElement::from_anchor(UiAnchor::TopLeft, [400.0, 200.0], [100.0, 100.0])
        },
    );
    let _ = driver.world_mut().insert_one(
        shifted_parent,
        UiRenderTransform {
            translation: [50.0, 25.0],
            ..Default::default()
        },
    );
    let child_btn = driver.spawn_element(
        shifted_parent,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [60.0, 30.0])
        },
    );

    let layout = driver.step_layout(canvas, &measurer).clone();
    let transforms = compute_hierarchy_transforms_2d(&layout);
    let ctx = UiAdvancedHitContext {
        transforms: Some(&transforms),
        ..Default::default()
    };

    // Un-rotated left wing (115, 120) now lies outside rotated bounds -> MISSES!
    assert_eq!(
        hit_test_advanced(driver.world(), &layout, [115.0, 120.0], &ctx).hit_entity,
        None
    );

    // Newly rotated top wing (200, 35) was outside un-rotated AABB -> HITS via inv_world_matrix_2d!
    let hit_rot = hit_test_advanced(driver.world(), &layout, [200.0, 35.0], &ctx);
    assert_eq!(hit_rot.hit_entity, Some(rotated_btn));

    // Nested child shifted by parent translation +50,+25 hits cleanly at [470, 240].
    let hit_child = hit_test_advanced(driver.world(), &layout, [470.0, 240.0], &ctx);
    assert_eq!(hit_child.hit_entity, Some(child_btn));

    // Negative test: singular zero-scale matrix yields inv_world_matrix_2d == None without panicking.
    let singular = AffineMatrix2D::from_render_transform(
        layout.get(rotated_btn).expect("node").rect,
        UiRenderTransform {
            scale: [0.0, 1.0],
            ..Default::default()
        },
    );
    assert!(singular.try_inverse().is_none());
    assert_eq!(
        hit_test_advanced(driver.world(), &layout, [f32::NAN, 35.0], &ctx).hit_entity,
        None
    );
}

#[test]
fn cpu_alpha_mask_hit_test_padding_layer_blocking_and_xr_world_ray() {
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    // 100x100 sprite element at [100..200, 100..200] with hit_test_padding = 0.0 and opt-in CPU alpha mask.
    let masked_icon = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            alpha_hit_test_threshold: Some(0.5),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [100.0, 100.0], [100.0, 100.0])
        },
    );
    let _ = driver.world_mut().insert_one(
        masked_icon,
        UiImage {
            sprite_id: Some(7),
            ..Default::default()
        },
    );

    // Small 24x24 close icon with 12px hit_test_padding on all edges -> 48x48 touch box.
    let slop_btn = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            hit_test_padding: [12.0, 12.0, 12.0, 12.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [300.0, 100.0], [24.0, 24.0])
        },
    );

    // Build 2x2 RGBA8 CPU mask: top-left transparent (a=0), top-right opaque (a=255).
    let rgba = [0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0];
    let mask = CpuAlphaHitMask::from_rgba8(2, 2, &rgba, 0.5).expect("valid mask");
    let mut registry = CpuAlphaHitMaskRegistry::new();
    let tex_guid = AssetGuid(555);
    registry.insert(tex_guid, mask);
    let mut sprite_guids = BTreeMap::new();
    sprite_guids.insert(7, tex_guid);

    let layout = driver.step_layout(canvas, &measurer).clone();
    let ctx = UiAdvancedHitContext {
        alpha_masks: Some(&registry),
        sprite_asset_guids: Some(&sprite_guids),
        ..Default::default()
    };

    // Transparent top-left quadrant (120, 120) rejects hit; opaque top-right quadrant (175, 120) hits!
    assert_eq!(
        hit_test_advanced(driver.world(), &layout, [120.0, 120.0], &ctx).hit_entity,
        None
    );
    assert_eq!(
        hit_test_advanced(driver.world(), &layout, [175.0, 120.0], &ctx).hit_entity,
        Some(masked_icon)
    );

    // Pointer inside touch slop padding [292, 112] hits 24x24 slop_btn cleanly.
    assert_eq!(
        hit_test_advanced(driver.world(), &layout, [292.0, 112.0], &ctx).hit_entity,
        Some(slop_btn)
    );

    // Project a 3D XR controller ray onto a WorldSpace canvas quad at z = 2.0m (100 px/m => [8m x 6m]).
    let plane = WorldSpaceCanvasPlane {
        top_left_world: [0.0, 6.0, 2.0],
        right_axis: [1.0, 0.0, 0.0],
        down_axis: [0.0, -1.0, 0.0],
        pixels_per_unit: 100.0,
        canvas_size_px: [800.0, 600.0],
        double_sided: false,
    };
    // Ray from (1.75, 4.80, 0.0) along +Z hits (1.75, 4.80, 2.0) => canvas_px [175.0, 120.0].
    let xr_ray = WorldSpaceRay {
        origin: [1.75, 4.80, 0.0],
        direction: [0.0, 0.0, 1.0],
        max_distance: 10.0,
    };
    let xr_hit = project_world_ray_to_canvas_px(&xr_ray, &plane).expect("XR front ray hit");
    assert!((xr_hit.canvas_px[0] - 175.0).abs() < 1e-4);
    assert!((xr_hit.canvas_px[1] - 120.0).abs() < 1e-4);
    assert_eq!(
        hit_test_advanced(driver.world(), &layout, xr_hit.canvas_px, &ctx).hit_entity,
        Some(masked_icon)
    );

    // Negative XR checks: backface ray rejected when double_sided == false, NaN direction rejected.
    let backface_ray = WorldSpaceRay {
        origin: [1.75, 4.80, 5.0],
        direction: [0.0, 0.0, -1.0],
        max_distance: 10.0,
    };
    assert!(project_world_ray_to_canvas_px(&backface_ray, &plane).is_none());
    let nan_ray = WorldSpaceRay {
        origin: [0.0, 0.0, 0.0],
        direction: [f32::NAN, 0.0, 1.0],
        max_distance: 10.0,
    };
    assert!(project_world_ray_to_canvas_px(&nan_ray, &plane).is_none());

    // Modal layer on UiLayerStack blocks underlying slop_btn hits.
    let modal_root = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [500.0, 400.0], [100.0, 100.0])
        },
    );
    let _ = driver.world_mut().insert_one(
        modal_root,
        UiCanvasGroup {
            blocks_raycasts: true,
            ..Default::default()
        },
    );
    let mut stack = UiLayerStack::new();
    stack.push_layer(UiLayerKind::Modal, modal_root, None, 0, false);
    let blocked_ctx = UiAdvancedHitContext {
        layers: Some(&stack),
        ..ctx
    };
    assert_eq!(
        hit_test_advanced(driver.world(), &layout, [292.0, 112.0], &blocked_ctx).hit_entity,
        None
    );
}

#[test]
fn exit_gate_dom_capture_target_bubble_and_stop_propagation_trace() {
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let canvas = driver.spawn_canvas(UiCanvas::default());
    let container = driver.spawn_element(canvas, UiElement::default());
    let button = driver.spawn_element(container, UiElement::default());
    let p1 = LocalPlayerId(0);

    // 1. Full unobstructed Capture -> Target -> Bubble trace.
    let trace_full = dispatch_dom_event(
        driver.world(),
        button,
        UiEventKind::Click { button: 0 },
        p1,
        [10.0, 10.0],
        |_| UiEventControl::Continue,
    );
    let visited: Vec<_> = trace_full
        .entries
        .iter()
        .map(|e| (e.entity, e.phase))
        .collect();
    assert_eq!(
        visited,
        vec![
            (canvas, UiEventPhase::Capture),
            (container, UiEventPhase::Capture),
            (button, UiEventPhase::Target),
            (container, UiEventPhase::Bubble),
            (canvas, UiEventPhase::Bubble),
        ]
    );
    assert!(trace_full.propagation_stopped_at.is_none());

    // 2. Stopping propagation during Bubble on `container` prevents reaching `(canvas, Bubble)`.
    let trace_bubble_stop = dispatch_dom_event(
        driver.world(),
        button,
        UiEventKind::Click { button: 0 },
        p1,
        [10.0, 10.0],
        |ev| {
            if ev.current_entity == container && ev.phase == UiEventPhase::Bubble {
                UiEventControl::StopPropagation
            } else {
                UiEventControl::Continue
            }
        },
    );
    let visited_stopped: Vec<_> = trace_bubble_stop
        .entries
        .iter()
        .map(|e| (e.entity, e.phase))
        .collect();
    assert_eq!(
        visited_stopped,
        vec![
            (canvas, UiEventPhase::Capture),
            (container, UiEventPhase::Capture),
            (button, UiEventPhase::Target),
            (container, UiEventPhase::Bubble),
        ]
    );
    assert_eq!(
        trace_bubble_stop.propagation_stopped_at,
        Some((container, UiEventPhase::Bubble))
    );

    // 3. Stopping propagation during Capture at `canvas` suppresses Target and Bubble completely.
    let trace_capture_stop = dispatch_dom_event(
        driver.world(),
        button,
        UiEventKind::PointerDown { button: 0 },
        p1,
        [10.0, 10.0],
        |ev| {
            if ev.current_entity == canvas && ev.phase == UiEventPhase::Capture {
                ev.prevent_default();
                UiEventControl::StopPropagation
            } else {
                UiEventControl::Continue
            }
        },
    );
    assert_eq!(trace_capture_stop.entries.len(), 1);
    assert_eq!(
        trace_capture_stop.propagation_stopped_at,
        Some((canvas, UiEventPhase::Capture))
    );
    assert!(trace_capture_stop.default_prevented);
}
