// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for forward pass shading mode selection and draw statistics accumulation.

use super::{
    ForwardShadingMode, record_draw_stats, resolve_forward_shading_mode, resolve_material_override,
};
use crate::render::types::FrameRenderStats;

#[test]
fn test_wireframe_mode_replaces_solid_lit_pass_when_pipeline_supported() {
    assert_eq!(
        resolve_forward_shading_mode(true, true),
        ForwardShadingMode::Wireframe
    );
    assert_eq!(
        resolve_forward_shading_mode(false, true),
        ForwardShadingMode::Lit
    );
}

#[test]
fn test_wireframe_falls_back_to_lit_when_polygon_mode_line_unsupported() {
    assert_eq!(
        resolve_forward_shading_mode(true, false),
        ForwardShadingMode::Lit
    );
    assert_eq!(
        resolve_forward_shading_mode(false, false),
        ForwardShadingMode::Lit
    );
}

#[test]
fn test_record_draw_stats_tracks_batched_instanced_and_zero_count_boundaries() {
    let mut stats = FrameRenderStats::default();

    // Negative / empty boundary: zero-instance draw must not inflate counters.
    record_draw_stats(&mut stats, 0, 12, 36);
    assert_eq!(stats.draw_calls, 0);
    assert_eq!(stats.triangles, 0);

    record_draw_stats(&mut stats, 1, 12, 36);
    assert_eq!(stats.draw_calls, 1);
    assert_eq!(stats.batched_draw_calls, 1);
    assert_eq!(stats.instanced_draw_calls, 0);
    assert_eq!(stats.triangles, 12);
    assert_eq!(stats.vertices, 36);
    assert_eq!(stats.entities_rendered, 1);

    record_draw_stats(&mut stats, 4, 12, 36);
    assert_eq!(stats.draw_calls, 2);
    assert_eq!(stats.batched_draw_calls, 1);
    assert_eq!(stats.instanced_draw_calls, 1);
    assert_eq!(stats.triangles, 60);
    assert_eq!(stats.vertices, 180);
    assert_eq!(stats.entities_rendered, 5);
}

#[test]
fn test_resolve_material_override_maps_one_based_ids_and_guards_bounds() {
    let mat0 = ae_plugin_api::PbrMaterial::metallic([1.0, 0.0, 0.0], 1.0, 0.2);
    let overrides = [mat0];
    assert!(resolve_material_override(&overrides, 0).is_none());
    assert_eq!(resolve_material_override(&overrides, 1), Some(&mat0));
    assert!(resolve_material_override(&overrides, 2).is_none());
    assert!(resolve_material_override(&[], 1).is_none());
}