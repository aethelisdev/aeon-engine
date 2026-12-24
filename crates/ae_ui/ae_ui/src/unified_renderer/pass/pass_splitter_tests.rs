// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests verifying pass splitting, scissor culling, shared blur captures, and `UiQualityTier`.

use ae_plugin_api::{UiRect, UiRenderTransform};
use ae_ui_core::{UiQualityProfile, UiQualityTier};
use ae_ui_reactive::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
};

use crate::unified_renderer::frame_snapshot::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot,
};
use crate::unified_renderer::pass_plan::{
    PassSplitError, PassSplitValidator, UiDrawBatch, UiPassPlan,
};
use crate::unified_renderer::pass_splitter::{PassPlanConfig, UiPlanScratch, build_pass_plan};
use crate::unified_renderer::texture_registry::UiTextureFrameSnapshot;

fn solid_quad(rect: UiRect, color: [f32; 4]) -> ResolvedUiQuad {
    ResolvedUiQuad {
        rect,
        uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
        color,
        border_color: [0.0; 4],
        border_width: 0.0,
        corner_radius: 0.0,
        texture_id: None,
    }
}

#[test]
fn pass_splitter_isolates_backdrop_filter_with_load_op_load_and_clips_nested_rects() {
    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 1,
        clip: ResolvedUiClipRect::rect_only(UiRect::new(10.0, 20.0, 110.0, 120.0)),
    });
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 2,
        clip: ResolvedUiClipRect::rect_only(UiRect::new(50.0, 60.0, 170.0, 180.0)),
    });
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 3,
        guid: None,
        z_index: 0,
        quad: solid_quad(UiRect::new(0.0, 0.0, 200.0, 200.0), [1.0, 0.0, 0.0, 1.0]),
    });
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 4,
        rect: UiRect::new(50.0, 60.0, 90.0, 100.0),
        corner_radius: 8.0,
        blur_radius: 12.0,
    });
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 5,
        guid: None,
        z_index: 1,
        quad: solid_quad(UiRect::new(55.0, 65.0, 85.0, 95.0), [0.0, 1.0, 0.0, 1.0]),
    });
    stream.items.push(ResolvedUiDrawItem::PopClip);
    stream.items.push(ResolvedUiDrawItem::PopClip);

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [200.0, 200.0],
        },
    });
    let textures = UiTextureFrameSnapshot::default();
    let mut scratch = UiPlanScratch::default();
    let mut plan = UiPassPlan::default();
    build_pass_plan(
        &snapshot,
        &textures,
        None,
        &mut scratch,
        PassPlanConfig {
            target_size: [200, 200],
            scale_factor: 1.0,
            clear_first_pass: true,
            quality_profile: UiQualityProfile::default_for(UiQualityTier::Ultra),
            hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            accessibility: ae_ui_core::UiAccessibilitySettings::DEFAULT,
        },
        &mut plan,
    );

    assert_eq!(PassSplitValidator::validate(&plan), Ok(()));
    assert_eq!(plan.slices.len(), 2);
    assert!(plan.slices[0].clear_on_load);
    assert!(!plan.slices[0].after_backdrop_filter);
    assert!(!plan.slices[1].clear_on_load);
    assert!(plan.slices[1].after_backdrop_filter);
    assert_eq!(plan.slices[1].trigger_backdrop_capture, Some(0));
    assert_eq!(plan.batches[0].scissor_rect, Some([50, 60, 60, 60]));
    assert_eq!(plan.report.backdrop_split_count, 1);
    assert_eq!(plan.report.backdrop_capture_count, 1);
}

#[test]
fn consecutive_unoccluded_blur_panels_share_single_capture_while_opaque_blocker_forces_second() {
    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 1,
        guid: None,
        z_index: 0,
        quad: solid_quad(UiRect::new(0.0, 0.0, 300.0, 200.0), [0.1, 0.2, 0.5, 1.0]),
    });
    // Card 1 + translucent glass + Card 2 + Card 3 without opaque blocker overlapping Cards 2/3.
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 2,
        rect: UiRect::new(10.0, 10.0, 80.0, 80.0),
        corner_radius: 6.0,
        blur_radius: 10.0,
    });
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 3,
        guid: None,
        z_index: 1,
        quad: solid_quad(UiRect::new(10.0, 10.0, 80.0, 80.0), [1.0, 1.0, 1.0, 0.25]),
    });
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 4,
        rect: UiRect::new(100.0, 10.0, 180.0, 80.0),
        corner_radius: 6.0,
        blur_radius: 14.0,
    });
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 5,
        rect: UiRect::new(200.0, 10.0, 280.0, 80.0),
        corner_radius: 6.0,
        blur_radius: 16.0,
    });
    // Now draw an opaque banner overlapping (190..290, 90..180) and a blur panel atop it -> new capture!
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 6,
        guid: None,
        z_index: 2,
        quad: solid_quad(UiRect::new(190.0, 90.0, 290.0, 180.0), [0.9, 0.1, 0.1, 1.0]),
    });
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 7,
        rect: UiRect::new(200.0, 100.0, 270.0, 170.0),
        corner_radius: 6.0,
        blur_radius: 12.0,
    });

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [300.0, 200.0],
        },
    });
    let textures = UiTextureFrameSnapshot::default();
    let mut scratch = UiPlanScratch::default();
    let mut plan = UiPassPlan::default();
    build_pass_plan(
        &snapshot,
        &textures,
        None,
        &mut scratch,
        PassPlanConfig {
            target_size: [300, 200],
            scale_factor: 1.0,
            clear_first_pass: true,
            quality_profile: UiQualityProfile::default_for(UiQualityTier::High),
            hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            accessibility: ae_ui_core::UiAccessibilitySettings::DEFAULT,
        },
        &mut plan,
    );

    assert_eq!(PassSplitValidator::validate(&plan), Ok(()));
    assert_eq!(plan.report.backdrop_capture_count, 2);
    assert_eq!(plan.report.shared_backdrop_reuses, 2);
    assert_eq!(plan.slices.len(), 3);
    assert_eq!(plan.backdrop_captures[0].max_effective_radius, 16.0);
    assert_eq!(plan.backdrop_captures[1].max_effective_radius, 12.0);
}

#[test]
fn low_quality_tier_disables_all_backdrop_blurs_and_keeps_single_pass() {
    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 1,
        guid: None,
        z_index: 0,
        quad: solid_quad(UiRect::new(0.0, 0.0, 200.0, 200.0), [1.0; 4]),
    });
    stream.items.push(ResolvedUiDrawItem::BackdropFilter {
        node_bits: 2,
        rect: UiRect::new(20.0, 20.0, 100.0, 100.0),
        corner_radius: 8.0,
        blur_radius: 20.0,
    });

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [200.0, 200.0],
        },
    });
    let textures = UiTextureFrameSnapshot::default();
    let mut scratch = UiPlanScratch::default();
    let mut plan = UiPassPlan::default();
    build_pass_plan(
        &snapshot,
        &textures,
        None,
        &mut scratch,
        PassPlanConfig {
            target_size: [200, 200],
            scale_factor: 1.0,
            clear_first_pass: true,
            quality_profile: UiQualityProfile::default_for(UiQualityTier::Low),
            hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            accessibility: ae_ui_core::UiAccessibilitySettings::DEFAULT,
        },
        &mut plan,
    );

    assert_eq!(PassSplitValidator::validate(&plan), Ok(()));
    assert_eq!(plan.report.backdrop_capture_count, 0);
    assert_eq!(plan.report.culled_low_tier_blurs, 1);
    assert_eq!(plan.slices.len(), 1);
}

#[test]
fn pass_splitter_culls_zero_area_clip_and_validator_rejects_malformed_plan() {
    let mut stream = ResolvedUiDrawStream::default();
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 10,
        clip: ResolvedUiClipRect::rect_only(UiRect::new(0.0, 0.0, 20.0, 20.0)),
    });
    stream.items.push(ResolvedUiDrawItem::PushClip {
        node_bits: 11,
        clip: ResolvedUiClipRect::rect_only(UiRect::new(100.0, 100.0, 120.0, 120.0)),
    });
    stream.items.push(ResolvedUiDrawItem::PushLayer {
        node_bits: 13,
        guid: None,
        alpha: 1.0,
        isolated: false,
        bounds: UiRect::new(0.0, 0.0, 150.0, 150.0),
        transform: UiRenderTransform::default(),
        filters: Vec::new(),
        blend_mode: *b"norm",
    });
    stream.items.push(ResolvedUiDrawItem::Quad {
        node_bits: 12,
        guid: None,
        z_index: 0,
        quad: solid_quad(UiRect::new(0.0, 0.0, 150.0, 150.0), [1.0; 4]),
    });
    stream.items.push(ResolvedUiDrawItem::PopLayer);
    stream.items.push(ResolvedUiDrawItem::PopClip);
    stream.items.push(ResolvedUiDrawItem::PopClip);

    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [200.0, 200.0],
        },
    });
    let textures = UiTextureFrameSnapshot::default();
    let mut scratch = UiPlanScratch::default();
    let mut plan = UiPassPlan::default();
    build_pass_plan(
        &snapshot,
        &textures,
        None,
        &mut scratch,
        PassPlanConfig {
            target_size: [200, 200],
            scale_factor: 1.0,
            clear_first_pass: true,
            quality_profile: UiQualityProfile::default_for(UiQualityTier::Ultra),
            hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            accessibility: ae_ui_core::UiAccessibilitySettings::DEFAULT,
        },
        &mut plan,
    );
    assert_eq!(PassSplitValidator::validate(&plan), Ok(()));
    assert_eq!(plan.report.culled_empty_clip_items, 1);
    assert!(plan.batches.is_empty());

    plan.texture_slot_count = 3;
    plan.uniforms.push(crate::unified_renderer::UiPassUniforms {
        view_proj: [[0.0; 4]; 4],
        mask_inv_row0: [[0.0; 4]; 4],
        mask_inv_row1: [[0.0; 4]; 4],
        mask_shape: [[0.0; 4]; 4],
        mask_meta: [0.0; 4],
        gamut_row0: [1.0, 0.0, 0.0, 0.0],
        gamut_row1: [0.0, 1.0, 0.0, 0.0],
        gamut_row2: [0.0, 0.0, 1.0, 0.0],
        hdr_params: [1.0, 0.0, 0.0, 0.0],
    });
    plan.indices.extend_from_slice(&[0, 1, 2]);
    plan.batches.push(UiDrawBatch {
        canvas_index: 0,
        texture_index: 0,
        uniform_index: 0,
        stencil_op: crate::unified_renderer::UiStencilBatchOp::None,
        backdrop_capture_id: None,
        scissor_rect: Some([180, 180, 30, 30]),
        index_start: 0,
        index_count: 3,
    });
    assert!(matches!(
        PassSplitValidator::validate(&plan),
        Err(PassSplitError::ScissorOutOfBounds { .. })
    ));
}

#[test]
fn layer_blend_meta_isolates_layer_and_propagates_to_composite_job() {
    use ae_ecs::World;
    use ae_plugin_api::{Parent, UiAnchor, UiCanvas, UiElement, UiLayerBlendMeta, UiPanel};
    use ae_ui_core::{MonospaceMockTextMeasurer, UiLayoutSolveContext, UiLayoutSolver};
    use ae_ui_reactive::{UiDrawStreamContext, build_resolved_draw_stream};

    let mut world = World::new();
    let canvas = world.spawn((
        UiCanvas::default(),
        UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]),
    ));
    let _child = world.spawn((
        Parent(canvas),
        UiElement::new(UiAnchor::TopLeft, [8.0, 8.0], [64.0, 64.0]),
        UiPanel::default(),
        UiLayerBlendMeta {
            blend_mode: *b"mul ",
            clipping: false,
        },
    ));
    let measurer = MonospaceMockTextMeasurer { advance_ratio: 0.6 };
    let mut solver = UiLayoutSolver::new();
    let layout = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 200.0, 200.0),
            safe_area: ae_ui_core::layout_solver::SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: ae_plugin_api::UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        },
    );
    let stream = build_resolved_draw_stream(&world, &layout, &UiDrawStreamContext::new(&measurer));
    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [200.0, 200.0],
        },
    });
    let textures = UiTextureFrameSnapshot::default();
    let mut scratch = UiPlanScratch::default();
    let mut plan = UiPassPlan::default();
    build_pass_plan(
        &snapshot,
        &textures,
        None,
        &mut scratch,
        PassPlanConfig {
            target_size: [200, 200],
            scale_factor: 1.0,
            clear_first_pass: true,
            quality_profile: UiQualityProfile::default_for(UiQualityTier::High),
            hdr: ae_ui_core::UiHdrConfig::SDR_IDENTITY,
            accessibility: ae_ui_core::UiAccessibilitySettings::DEFAULT,
        },
        &mut plan,
    );
    assert_eq!(plan.composite_jobs.len(), 1);
    assert_eq!(plan.composite_jobs[0].blend_mode, *b"mul ");

    // Negative / fallback case: unknown 4-byte tag safely maps to Normal blending.
    assert_eq!(
        crate::unified_renderer::layer_composite_gpu::UiLayerBlendMode::from_tag(*b"zzzz"),
        crate::unified_renderer::layer_composite_gpu::UiLayerBlendMode::Normal
    );
    assert_eq!(
        crate::unified_renderer::layer_composite_gpu::UiLayerBlendMode::from_tag(*b"mul "),
        crate::unified_renderer::layer_composite_gpu::UiLayerBlendMode::Multiply
    );
}
