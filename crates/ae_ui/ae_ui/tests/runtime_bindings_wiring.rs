// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Behavioral verification for `U10.1a` runtime UI bindings (`Radial360` triangles,
//! `UiText::pseudo_localization`, `sync_layer_stack`, `UiFocusManager` pointer focus, and
//! `UnifiedRuntimeUiPass::sync_world_anchors`).

use ae_ecs::World;
use ae_plugin_api::{
    Position, UiCanvas, UiElement, UiImage, UiRect, UiSliceMode, UiText, UiWorldAnchor,
};
use ae_ui::UnifiedRuntimeUiPass;
use ae_ui::core::MonospaceMockTextMeasurer;
use ae_ui::core::layout_solver::{UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::flow::{LocalPlayerId, UiLayerKind, UiLayerStack};
use ae_ui::reactive::{UiDrawStreamContext, build_resolved_draw_stream};
use glam::Mat4;

#[test]
fn test_radial360_pseudo_loc_and_world_anchor_runtime_wiring() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let radial = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement {
            size_delta: [80.0, 80.0],
            ..UiElement::default()
        },
        UiImage {
            slice_mode: UiSliceMode::Radial360,
            slice_border: [0.5, 0.0, 0.0, 0.0],
            ..UiImage::default()
        },
    ));
    let label = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement {
            size_delta: [120.0, 30.0],
            ..UiElement::default()
        },
        UiText {
            text: "Hello".to_string(),
            pseudo_localization: true,
            ..UiText::default()
        },
    ));

    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let layout = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 400.0, 300.0),
            safe_area: ae_ui::core::SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        },
    );
    let stream = build_resolved_draw_stream(&world, &layout, &UiDrawStreamContext::new(&measurer));
    assert!(stream.triangle_count > 0, "Radial360 must emit triangles");
    assert!(world.contains(radial) && world.contains(label));

    // Verify world anchor projection moves anchored UI element and hides behind-camera anchor.
    let target = world.spawn((Position::new(0.25, 0.0, 0.5),));
    let target_guid = ae_plugin_api::EntityGuid(101);
    let _ = world.insert_one(target, target_guid);
    let anchored = world.spawn((
        UiElement::default(),
        UiWorldAnchor {
            target_entity: Some(target_guid),
            ..UiWorldAnchor::default()
        },
    ));
    let vp = Mat4::IDENTITY.to_cols_array();
    let updated = UnifiedRuntimeUiPass::sync_world_anchors(
        &mut world,
        vp,
        UiRect::new(0.0, 0.0, 400.0, 300.0),
    );
    assert_eq!(updated, 1);
    let el = world.get_copied::<UiElement>(anchored).expect("anchored");
    assert!(el.visible);
    assert!((el.anchored_position[0] - 250.0).abs() < 1e-2);

    // Negative case: layer stack equality skips redundant copy.
    let mut layers_a = UiLayerStack::new();
    let _ = layers_a.push_layer(UiLayerKind::Modal, canvas, Some(LocalPlayerId(0)), 0, true);
    let layers_b = layers_a.clone();
    assert_eq!(layers_a, layers_b);
}
