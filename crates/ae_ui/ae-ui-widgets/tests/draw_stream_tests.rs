// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use ae_ecs::Entity;
use ae_plugin_api::{
    EntityGuid, Parent, UiAnchor, UiBoxShadow, UiButton, UiCanvas, UiCanvasGroup, UiCheckbox,
    UiElement, UiFilterOp, UiFilterStack, UiGradient, UiGradientKind, UiGradientStop, UiImage,
    UiMask, UiMaskShape, UiPanel, UiProgressBar, UiRenderTransform, UiShaderEffect,
    UiShaderEffectKind, UiShadowLayer, UiSliceMode, UiSlider, UiText, UiVectorCanvas,
};
use ae_ui_core::rich_text::{UiTextOptions, UiTextOverflowMode};
use ae_ui_core::traits::MonospaceMockTextMeasurer;
use ae_ui_reactive::animation::{UiPerGlyphEffectKind, UiTextAnimator};
use ae_ui_reactive::draw_stream::{
    ResolvedUiDrawItem, ResolvedUiDrawStream, UiDrawStreamContext, build_resolved_draw_stream,
};
use ae_ui_reactive::style::UiInteractionState;
use ae_ui_test::test_driver::UiTestDriver;
use std::collections::BTreeMap;

#[test]
fn draw_stream_respects_painter_z_order_clip_and_isolated_layer() {
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let front_panel = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [160.0, 40.0]).with_z_index(10),
    );
    let _ = driver
        .world_mut()
        .insert_one(front_panel, UiPanel::default());
    let _ = driver.world_mut().insert_one(
        front_panel,
        UiText::new("Front Clipped Title Very Long String", 14.0),
    );
    let _ = driver.world_mut().insert_one(
        front_panel,
        UiTextOptions {
            overflow: UiTextOverflowMode::Clip,
            ..Default::default()
        },
    );

    let back_group = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [200.0, 80.0]).with_z_index(1),
    );
    let _ = driver.world_mut().insert_one(
        back_group,
        UiCanvasGroup {
            alpha: 0.5,
            isolated_layer: true,
            ..Default::default()
        },
    );
    let _ = driver.world_mut().insert_one(
        back_group,
        UiImage {
            slice_mode: UiSliceMode::NineSlice,
            slice_border: [0.0; 4],
            sprite_id: Some(7),
            ..Default::default()
        },
    );
    let _ = driver.world_mut().insert_one(
        back_group,
        UiRenderTransform {
            translation: [4.5, -2.5],
            ..Default::default()
        },
    );

    let solved = driver.step_layout(canvas, &measurer).clone();
    let stream = build_resolved_draw_stream(
        driver.world(),
        &solved,
        &UiDrawStreamContext::new(&measurer),
    );

    // 9-slice produces up to 9 quads + front panel produces 1 quad => 10 quads total.
    assert_eq!(stream.quad_count, 10);
    assert_eq!(stream.text_run_count, 1);

    // Verify PushLayer/PopLayer wraps the back group before the front panel items.
    assert!(matches!(
        stream.items.first(),
        Some(ResolvedUiDrawItem::PushLayer { isolated: true, .. })
    ));
    let push_clip_idx = stream
        .items
        .iter()
        .position(|i| matches!(i, ResolvedUiDrawItem::PushClip { .. }))
        .expect("PushClip should wrap clipped text run");
    let text_idx = stream
        .items
        .iter()
        .position(|i| matches!(i, ResolvedUiDrawItem::TextRun { .. }))
        .expect("TextRun missing");
    let pop_clip_idx = stream
        .items
        .iter()
        .position(|i| matches!(i, ResolvedUiDrawItem::PopClip))
        .expect("PopClip missing");
    assert!(push_clip_idx < text_idx && text_idx < pop_clip_idx);

    let json = serde_json::to_string(&stream).expect("serialize stream");
    let decoded: ResolvedUiDrawStream = serde_json::from_str(&json).expect("deserialize stream");
    assert_eq!(stream, decoded);
}

#[test]
fn draw_stream_evaluates_button_states_controls_and_glyph_reduce_motion() {
    let mut driver = UiTestDriver::new(640.0, 480.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let btn = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [120.0, 36.0]),
    );
    let btn_spec = UiButton::new("Save");
    let _ = driver
        .world_mut()
        .insert(btn, (btn_spec.clone(), EntityGuid(11)));

    let bar = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 60.0], [100.0, 12.0]),
    );
    let _ = driver.world_mut().insert_one(bar, UiProgressBar::default());

    let slider = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 90.0], [100.0, 16.0]),
    );
    let _ = driver.world_mut().insert_one(slider, UiSlider::default());

    let check = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 120.0], [24.0, 24.0]),
    );
    let _ = driver.world_mut().insert_one(
        check,
        UiCheckbox {
            is_checked: true,
            ..Default::default()
        },
    );

    let txt = driver.spawn_text(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 160.0], [200.0, 30.0]),
        UiText::new("Wave!", 16.0),
        None,
    );

    let invisible_hidden = driver.world_mut().spawn((
        Parent(canvas),
        UiElement {
            visible: false,
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [50.0, 50.0])
        },
        UiPanel::default(),
    ));
    let _ = invisible_hidden;

    let solved = driver.step_layout(canvas, &measurer).clone();
    let mut states = BTreeMap::<Entity, UiInteractionState>::new();
    states.insert(
        btn,
        UiInteractionState {
            hovered: true,
            ..Default::default()
        },
    );

    let animator = UiTextAnimator::with_effects(vec![UiPerGlyphEffectKind::Wave {
        amplitude_px: 6.0,
        frequency_hz: 2.0,
        phase_per_glyph: 0.7,
    }]);
    let mut animators = BTreeMap::new();
    animators.insert(txt, (&animator, 0.25));

    let stream = build_resolved_draw_stream(
        driver.world(),
        &solved,
        &UiDrawStreamContext {
            text_measurer: &measurer,
            interaction_states: Some(&states),
            resolved_styles: None,
            text_animators: Some(&animators),
            reduce_motion: true,
            pseudo_localization: false,
            image_extents: None,
            icon_textures: None,
            action_icon_textures: None,
            particle_pools: None,
            max_particles_budget: 1024,
            ime_preedit: None,
        },
    );

    // Button background uses hover_color, hidden panel emits nothing, and Wave glyph offsets are [0,0].
    let btn_quad = stream
        .items
        .iter()
        .find_map(|item| match item {
            ResolvedUiDrawItem::Quad {
                guid: Some(EntityGuid(11)),
                quad,
                ..
            } => Some(quad),
            _ => None,
        })
        .expect("button quad missing");
    assert_eq!(btn_quad.color, btn_spec.hover_color);

    let text_run = stream
        .items
        .iter()
        .find_map(|item| match item {
            ResolvedUiDrawItem::TextRun { run, .. } if run.text == "Wave!" => Some(run),
            _ => None,
        })
        .expect("wave text run missing");
    assert_eq!(text_run.glyph_offsets, vec![[0.0, 0.0]; 5]);
    assert_eq!(text_run.glyph_alphas, vec![1.0; 5]);
}

#[test]
fn draw_stream_sanitizes_negative_zero_and_non_finite_colors() {
    let mut driver = UiTestDriver::new(400.0, 300.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());
    let panel = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 50.0]),
    );
    let _ = driver.world_mut().insert_one(
        panel,
        UiPanel {
            background_color: [-0.0, f32::NAN, 0.5, 2.0],
            border_color: [0.0; 4],
            border_width: f32::NEG_INFINITY,
            corner_radius: -3.0,
        },
    );

    let solved = driver.step_layout(canvas, &measurer).clone();
    let stream = build_resolved_draw_stream(
        driver.world(),
        &solved,
        &UiDrawStreamContext::new(&measurer),
    );
    let ResolvedUiDrawItem::Quad { quad, .. } = &stream.items[0] else {
        panic!("expected quad");
    };
    assert_eq!(quad.color, [0.0, 0.0, 0.5, 1.0]);
    assert_eq!(quad.color[0].to_bits(), 0.0_f32.to_bits());
    assert_eq!(quad.border_width, 0.0);
    assert_eq!(quad.corner_radius, 0.0);
}

#[test]
fn draw_stream_scopes_mask_filters_and_isolated_layer_children_preserving_unit_child_alpha() {
    let mut driver = UiTestDriver::new(400.0, 300.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let group = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [160.0, 120.0]),
    );
    let _ = driver.world_mut().insert(
        group,
        (
            UiCanvasGroup {
                alpha: 0.5,
                isolated_layer: true,
                ..Default::default()
            },
            UiMask {
                shape: UiMaskShape::RoundedRect,
                corner_radius: 12.0,
                padding: 4.0,
            },
            UiFilterStack {
                ops: vec![UiFilterOp::Brightness(1.2), UiFilterOp::Blur(f32::NAN)],
            },
        ),
    );
    let child = driver.spawn_element(
        group,
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [80.0, 60.0]),
    );
    let _ = driver.world_mut().insert_one(
        child,
        UiPanel {
            background_color: [1.0, 0.2, 0.2, 1.0],
            ..Default::default()
        },
    );

    let solved = driver.step_layout(canvas, &measurer).clone();
    let stream = build_resolved_draw_stream(
        driver.world(),
        &solved,
        &UiDrawStreamContext::new(&measurer),
    );
    assert_eq!(stream.items.len(), 5);
    let ResolvedUiDrawItem::PushLayer {
        alpha,
        isolated,
        filters,
        ..
    } = &stream.items[0]
    else {
        panic!("expected PushLayer first");
    };
    assert!((*alpha - 0.5).abs() <= 1e-6);
    assert!(*isolated);
    assert_eq!(
        filters,
        &[UiFilterOp::Brightness(1.2), UiFilterOp::Blur(0.0)]
    );

    let ResolvedUiDrawItem::PushClip { clip, .. } = &stream.items[1] else {
        panic!("expected PushClip second");
    };
    let group_rect = solved.get(group).expect("group solved").rect;
    assert_eq!(clip.shape, UiMaskShape::RoundedRect);
    assert_eq!(clip.corner_radius, 12.0);
    assert_eq!(clip.rect.min_x, group_rect.min_x - 4.0);

    let ResolvedUiDrawItem::Quad { quad, .. } = &stream.items[2] else {
        panic!("expected child Quad inside mask + isolated layer");
    };
    assert_eq!(quad.color, [1.0, 0.2, 0.2, 1.0]);
    assert_eq!(stream.items[3], ResolvedUiDrawItem::PopClip);
    assert_eq!(stream.items[4], ResolvedUiDrawItem::PopLayer);
}

#[test]
fn draw_stream_emits_gradients_shadows_vector_and_shader_effect_in_order() {
    let mut driver = UiTestDriver::new(640.0, 480.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let card = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [200.0, 100.0]),
    );
    let gradient = UiGradient {
        kind: UiGradientKind::Linear { angle_deg: 90.0 },
        stops: vec![
            UiGradientStop {
                offset: 0.0,
                color: [1.0, 0.2, 0.1, 1.0],
            },
            UiGradientStop {
                offset: 1.0,
                color: [0.1, 0.4, 1.0, 1.0],
            },
        ],
    };
    let _ = driver.world_mut().insert(
        card,
        (
            UiPanel {
                corner_radius: 10.0,
                ..Default::default()
            },
            gradient,
            UiBoxShadow {
                shadows: vec![
                    UiShadowLayer {
                        offset: [0.0, 6.0],
                        blur_radius: 12.0,
                        spread: 2.0,
                        color: [0.0, 0.0, 0.0, 0.6],
                        inset: false,
                    },
                    UiShadowLayer {
                        offset: [0.0, 2.0],
                        blur_radius: 6.0,
                        spread: 0.0,
                        color: [1.0, 1.0, 1.0, 0.4],
                        inset: true,
                    },
                ],
            },
            UiText::new("Grad", 18.0),
            UiVectorCanvas {
                svg_path: Some("M 0 0 L 40 0 L 40 40 Z".to_string()),
                svg_fill: Some([0.2, 0.9, 0.3, 1.0]),
                ..Default::default()
            },
            UiShaderEffect {
                kind: UiShaderEffectKind::Dissolve,
                amount: 0.35,
                ..Default::default()
            },
        ),
    );

    let solved = driver.step_layout(canvas, &measurer).clone();
    let stream = build_resolved_draw_stream(
        driver.world(),
        &solved,
        &UiDrawStreamContext::new(&measurer),
    );

    assert!(matches!(
        stream.items.first(),
        Some(ResolvedUiDrawItem::PushShaderEffect { .. })
    ));
    assert!(matches!(
        stream.items.last(),
        Some(ResolvedUiDrawItem::PopShaderEffect)
    ));
    let outer_idx = stream
        .items
        .iter()
        .position(|i| {
            matches!(
                i,
                ResolvedUiDrawItem::BoxShadow { shadow, .. } if !shadow.inset
            )
        })
        .expect("outer shadow missing");
    let grad_quad_idx = stream
        .items
        .iter()
        .position(|i| matches!(i, ResolvedUiDrawItem::GradientQuad { .. }))
        .expect("gradient quad missing");
    let vector_idx = stream
        .items
        .iter()
        .position(|i| matches!(i, ResolvedUiDrawItem::VectorPath { .. }))
        .expect("vector path missing");
    let grad_text_idx = stream
        .items
        .iter()
        .position(|i| matches!(i, ResolvedUiDrawItem::GradientTextRun { .. }))
        .expect("gradient text missing");
    let inset_idx = stream
        .items
        .iter()
        .position(|i| {
            matches!(
                i,
                ResolvedUiDrawItem::BoxShadow { shadow, .. } if shadow.inset
            )
        })
        .expect("inset shadow missing");
    assert!(outer_idx < grad_quad_idx);
    assert!(grad_quad_idx < vector_idx);
    assert!(vector_idx < grad_text_idx);
    assert!(grad_text_idx < inset_idx);
    // Promoted panel quad and text run must not remain double-counted as plain Quad/TextRun.
    assert_eq!(stream.quad_count, 0);
    assert_eq!(stream.text_run_count, 0);

    let json = serde_json::to_string(&stream).expect("serialize paint stream");
    let decoded: ResolvedUiDrawStream =
        serde_json::from_str(&json).expect("deserialize paint stream");
    assert_eq!(stream, decoded);
}

#[test]
fn draw_stream_sanitizes_vector_rgb_and_promotes_button_bg_with_rounded_shadow() {
    let mut driver = UiTestDriver::new(400.0, 200.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let btn = driver.spawn_element(
        canvas,
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [120.0, 40.0]),
    );
    let _ = driver.world_mut().insert(
        btn,
        (
            UiButton::new("Go"),
            UiGradient::default(),
            UiBoxShadow {
                shadows: vec![UiShadowLayer::default()],
            },
            UiVectorCanvas {
                svg_path: Some("M 0 0 L 10 0 L 10 10 Z".to_string()),
                svg_fill: Some([f32::NAN, f32::NEG_INFINITY, 2.5, 1.0]),
                svg_stroke: Some([-0.2, 0.5, f32::INFINITY, 1.0]),
                ..Default::default()
            },
        ),
    );

    let solved = driver.step_layout(canvas, &measurer).clone();
    let stream = build_resolved_draw_stream(
        driver.world(),
        &solved,
        &UiDrawStreamContext::new(&measurer),
    );
    assert_eq!(stream.quad_count, 0);
    assert_eq!(stream.text_run_count, 1);
    let shadow_radius = stream
        .items
        .iter()
        .find_map(|i| match i {
            ResolvedUiDrawItem::BoxShadow { corner_radius, .. } => Some(*corner_radius),
            _ => None,
        })
        .expect("button shadow missing");
    assert_eq!(shadow_radius, 4.0);
    let vec_fill = stream
        .items
        .iter()
        .find_map(|i| match i {
            ResolvedUiDrawItem::VectorPath { vector, .. } => vector.svg_fill,
            _ => None,
        })
        .expect("vector path missing");
    assert_eq!(vec_fill, [0.0, 0.0, 1.0, 1.0]);
}
