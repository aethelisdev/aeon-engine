// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Determinism verification for 1-thread vs N-thread (`rayon`) quad recording, Z-order-preserving
//! adjacent batch coalescing, and steady-state zero-reallocation stability across 200 frames
//! (written in 100% safe Rust without `unsafe GlobalAlloc`).

use ae_plugin_api::UiRect;
use ae_ui::unified_renderer::{
    PassPlanConfig, UiCanvasProjection, UiDrawBatch, UiFrameCanvasPacket, UiFrameSnapshot,
    UiPassPlan, UiPlanScratch, UiStencilBatchOp, UiTextureFrameSnapshot, build_pass_plan,
    coalesce_draw_batches_into, record_canvas_quads_parallel,
};
use ae_ui_core::{UiAccessibilitySettings, UiHdrConfig, UiQualityProfile, UiQualityTier};
use ae_ui_reactive::{ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad};

fn sample_quads(count: usize) -> Vec<ResolvedUiQuad> {
    (0..count)
        .map(|i| {
            let fi = i as f32;
            let x0 = (i % 16) as f32 * 18.0;
            let y0 = (i / 16) as f32 * 14.0;
            ResolvedUiQuad {
                rect: UiRect::new(x0, y0, x0 + 16.0, y0 + 12.0),
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color: [(fi * 0.01) % 1.0, 0.4, 0.8, 1.0],
                border_color: [0.0, 0.0, 0.0, 1.0],
                border_width: if i % 3 == 0 { 1.0 } else { 0.0 },
                corner_radius: (i % 4) as f32,
                texture_id: None,
            }
        })
        .collect()
}

#[test]
fn parallel_quad_recording_matches_single_thread_bit_for_bit() {
    // Use an odd count not divisible by typical thread counts to exercise remainder chunks.
    let quads = sample_quads(517);
    let (seq_verts, seq_indices) = record_canvas_quads_parallel(&quads, false);
    let (par_verts, par_indices) = record_canvas_quads_parallel(&quads, true);

    assert_eq!(seq_verts.len(), 517 * 4);
    assert_eq!(seq_indices.len(), 517 * 6);
    assert_eq!(seq_verts, par_verts);
    assert_eq!(seq_indices, par_indices);

    let (empty_v, empty_i) = record_canvas_quads_parallel(&[], true);
    assert!(empty_v.is_empty() && empty_i.is_empty());
}

#[test]
fn bindless_batch_coalescing_merges_only_adjacent_compatible_ranges() {
    let base = UiDrawBatch {
        canvas_index: 0,
        texture_index: 2,
        uniform_index: 0,
        stencil_op: UiStencilBatchOp::None,
        backdrop_capture_id: None,
        scissor_rect: Some([0, 0, 100, 100]),
        index_start: 0,
        index_count: 6,
    };
    let inputs = [
        base,
        UiDrawBatch {
            index_start: 6,
            index_count: 12,
            ..base
        },
        UiDrawBatch {
            index_start: 18,
            index_count: 0,
            ..base
        },
        // Different texture breaks Z-order batch merge.
        UiDrawBatch {
            texture_index: 3,
            index_start: 18,
            index_count: 6,
            ..base
        },
        // Returning to texture 2 after texture 3 must NOT reorder across texture 3.
        UiDrawBatch {
            index_start: 24,
            index_count: 6,
            ..base
        },
    ];

    let mut out = Vec::new();
    coalesce_draw_batches_into(&inputs, &mut out);
    assert_eq!(out.len(), 3);
    assert_eq!((out[0].index_start, out[0].index_count), (0, 18));
    assert_eq!(out[1].texture_index, 3);
    assert_eq!((out[2].texture_index, out[2].index_start), (2, 24));
}

#[test]
fn pass_plan_steady_state_reuses_buffers_with_zero_reallocations() {
    let mut stream = ResolvedUiDrawStream::default();
    for (idx, quad) in sample_quads(64).into_iter().enumerate() {
        stream.items.push(ResolvedUiDrawItem::Quad {
            node_bits: idx as u64 + 1,
            guid: None,
            z_index: idx as i32,
            quad,
        });
    }
    let mut snapshot = UiFrameSnapshot::new();
    snapshot.push_canvas(UiFrameCanvasPacket {
        stream,
        projection: UiCanvasProjection::ScreenSpaceOverlay {
            logical_size: [640.0, 480.0],
        },
    });

    let tex_snap = UiTextureFrameSnapshot::default();
    let cfg = PassPlanConfig {
        target_size: [640, 480],
        scale_factor: 1.0,
        clear_first_pass: true,
        quality_profile: UiQualityProfile::default_for(UiQualityTier::High),
        hdr: UiHdrConfig::SDR_IDENTITY,
        accessibility: UiAccessibilitySettings::DEFAULT,
    };

    let mut scratch = UiPlanScratch::default();
    let mut plan = UiPassPlan::default();
    let mut coalesced = Vec::new();

    // Warm up allocations on frame 0.
    build_pass_plan(&snapshot, &tex_snap, None, &mut scratch, cfg, &mut plan);
    coalesce_draw_batches_into(&plan.batches, &mut coalesced);

    let baseline_ptrs = (
        plan.vertices.as_ptr(),
        plan.vertices.capacity(),
        plan.indices.as_ptr(),
        plan.indices.capacity(),
        plan.batches.as_ptr(),
        plan.batches.capacity(),
        plan.uniforms.as_ptr(),
        plan.uniforms.capacity(),
        coalesced.as_ptr(),
        coalesced.capacity(),
    );

    // 200 steady-state frames must preserve every backing buffer pointer and capacity.
    for _ in 0..200 {
        build_pass_plan(&snapshot, &tex_snap, None, &mut scratch, cfg, &mut plan);
        coalesce_draw_batches_into(&plan.batches, &mut coalesced);
        assert_eq!(
            (
                plan.vertices.as_ptr(),
                plan.vertices.capacity(),
                plan.indices.as_ptr(),
                plan.indices.capacity(),
                plan.batches.as_ptr(),
                plan.batches.capacity(),
                plan.uniforms.as_ptr(),
                plan.uniforms.capacity(),
                coalesced.as_ptr(),
                coalesced.capacity(),
            ),
            baseline_ptrs
        );
    }
}
