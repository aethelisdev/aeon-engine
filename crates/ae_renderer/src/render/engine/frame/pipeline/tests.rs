// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::*;
use crate::render::engine::RenderFrameScratch;

#[test]
fn test_quantize_dimension_arithmetic_invariants() {
    // Zero dimensions or zero bucket size must return 0 without division-by-zero panics
    assert_eq!(quantize_dimension(0, 64), 0);
    assert_eq!(quantize_dimension(50, 0), 0);
    assert_eq!(quantize_dimension(0, 0), 0);

    // Sub-bucket rounding
    assert_eq!(quantize_dimension(1, 64), 64);
    assert_eq!(quantize_dimension(63, 64), 64);
    assert_eq!(quantize_dimension(64, 64), 64);

    // Next bucket boundary transitions
    assert_eq!(quantize_dimension(65, 64), 128);
    assert_eq!(quantize_dimension(128, 64), 128);
    assert_eq!(quantize_dimension(129, 64), 192);

    // Common display resolutions with 64px bucketing
    assert_eq!(quantize_dimension(1920, 64), 1920);
    assert_eq!(quantize_dimension(1921, 64), 1984);
    assert_eq!(quantize_dimension(1080, 64), 1088);

    // Arbitrary non-power-of-two bucket sizes
    assert_eq!(quantize_dimension(10, 7), 14);
    assert_eq!(quantize_dimension(21, 7), 21);
}

#[test]
fn test_render_frame_scratch_sort_transparent_model_draws_invariants() {
    let mut scratch = RenderFrameScratch::default();

    // 1. Empty buffer must be a no-op without panic
    scratch.sort_transparent_model_draws();
    assert!(scratch.transparent_model_draws.is_empty());

    let handle_a = crate::asset::AssetHandle::default();
    let handle_b = crate::asset::AssetHandle::default();

    // 2. Single element buffer must remain valid without mutation
    scratch
        .transparent_model_draws
        .push(forward::TransparentSubmeshDraw {
            distance_sq: 42.0,
            handle: handle_a,
            submesh_index: 0,
            buffer_offset: 0,
            instance_index: 0,
            override_tex: None,
            material_id: 0,
            probe_id: 0,
        });
    scratch.sort_transparent_model_draws();
    assert_eq!(scratch.transparent_model_draws.len(), 1);
    assert_eq!(scratch.transparent_model_draws[0].distance_sq, 42.0);

    // 3. Multi-instance and multi-submesh draw ordering (Back-to-Front / Descending distance)
    scratch
        .transparent_model_draws
        .push(forward::TransparentSubmeshDraw {
            distance_sq: 15.0,
            handle: handle_a,
            submesh_index: 1,
            buffer_offset: 0,
            instance_index: 0,
            override_tex: None,
            material_id: 0,
            probe_id: 0,
        });
    scratch
        .transparent_model_draws
        .push(forward::TransparentSubmeshDraw {
            distance_sq: 150.0,
            handle: handle_b,
            submesh_index: 0,
            buffer_offset: 10,
            instance_index: 1,
            override_tex: None,
            material_id: 0,
            probe_id: 0,
        });
    scratch
        .transparent_model_draws
        .push(forward::TransparentSubmeshDraw {
            distance_sq: 0.5,
            handle: handle_b,
            submesh_index: 1,
            buffer_offset: 10,
            instance_index: 1,
            override_tex: None,
            material_id: 0,
            probe_id: 0,
        });
    scratch
        .transparent_model_draws
        .push(forward::TransparentSubmeshDraw {
            distance_sq: 42.0, // Equal distance submesh draw
            handle: handle_b,
            submesh_index: 2,
            buffer_offset: 10,
            instance_index: 2,
            override_tex: None,
            material_id: 0,
            probe_id: 0,
        });

    scratch.sort_transparent_model_draws();

    assert_eq!(scratch.transparent_model_draws.len(), 5);
    assert_eq!(scratch.transparent_model_draws[0].distance_sq, 150.0);
    assert_eq!(scratch.transparent_model_draws[1].distance_sq, 42.0);
    assert_eq!(scratch.transparent_model_draws[2].distance_sq, 42.0);
    assert_eq!(scratch.transparent_model_draws[3].distance_sq, 15.0);
    assert_eq!(scratch.transparent_model_draws[4].distance_sq, 0.5);

    // Invariant: strictly monotonically non-increasing (farthest first)
    for i in 1..scratch.transparent_model_draws.len() {
        assert!(
            scratch.transparent_model_draws[i - 1].distance_sq
                >= scratch.transparent_model_draws[i].distance_sq
        );
    }
}

#[test]
fn test_render_frame_scratch_sort_extreme_floats_and_infinities() {
    let mut scratch = RenderFrameScratch::default();
    let handle = crate::asset::AssetHandle::default();

    let extreme_values = [
        f32::NEG_INFINITY,
        10.0,
        f32::INFINITY,
        0.0,
        f32::NAN,
        100.0,
        -5.0,
    ];

    for &val in &extreme_values {
        scratch
            .transparent_model_draws
            .push(forward::TransparentSubmeshDraw {
                distance_sq: val,
                handle,
                submesh_index: 0,
                buffer_offset: 0,
                instance_index: 0,
                override_tex: None,
                material_id: 0,
                probe_id: 0,
            });
    }

    // Must sort without panic using IEEE-754 total_cmp
    scratch.sort_transparent_model_draws();
    assert_eq!(scratch.transparent_model_draws.len(), extreme_values.len());

    // In total_cmp ordering, positive infinity is greater than real numbers, and real numbers are greater than -inf
    assert!(
        scratch.transparent_model_draws[0].distance_sq.is_nan()
            || scratch.transparent_model_draws[0].distance_sq.is_infinite()
    );
}

#[test]
fn test_resolve_surface_target_size_prevents_window_maximize_scissor_mismatch() {
    // When swapchain texture is still 800x600 while OS window.inner_size() has jumped to 2516x1440,
    // the authoritative swapchain texture dimensions (800, 600) must be returned so set_scissor_rect
    // never exceeds the bound render target.
    assert_eq!(
        resolve_surface_target_size((800, 600), (2516, 1440)),
        (800, 600)
    );

    // Zero or uninitialized texture dimensions fall back safely to configured size.
    assert_eq!(
        resolve_surface_target_size((0, 600), (1920, 1080)),
        (1920, 1080)
    );
    assert_eq!(
        resolve_surface_target_size((800, 0), (1920, 1080)),
        (1920, 1080)
    );
    assert_eq!(
        resolve_surface_target_size((0, 0), (1280, 720)),
        (1280, 720)
    );
}

#[test]
fn test_viewport_target_dimensions_exact_pixels_and_bounds() {
    // Non-multiple-of-64 fullscreen viewport body (1920x1080 minus 32px titlebar and 2px border)
    // must keep exact 1:1 physical pixel size instead of stretching to a 1920x1088 bucket.
    let fs_body = ae_camera::ViewportRect {
        min_x: 1.0,
        min_y: 33.0,
        max_x: 1919.0,
        max_y: 1079.0,
    };
    assert_eq!(viewport_target_dimensions(fs_body, 1.0), (1918, 1046));
    assert_eq!(viewport_target_dimensions(fs_body, 1.25), (2398, 1308));

    // Non-positive/non-finite scale falls back safely to 1.0; malformed rects collapse to (0, 0).
    assert_eq!(viewport_target_dimensions(fs_body, f32::NAN), (1918, 1046));
    assert_eq!(viewport_target_dimensions(fs_body, -2.0), (1918, 1046));
    assert_eq!(
        viewport_target_dimensions(
            ae_camera::ViewportRect {
                min_x: 100.0,
                min_y: 100.0,
                max_x: 50.0,
                max_y: 100.0,
            },
            1.0,
        ),
        (0, 0)
    );
    assert_eq!(
        viewport_target_dimensions(
            ae_camera::ViewportRect {
                min_x: 0.0,
                min_y: 0.0,
                max_x: f32::INFINITY,
                max_y: 100.0,
            },
            1.0,
        ),
        (0, 0)
    );
}

#[test]
fn test_needs_viewport_target_sync_detects_post_process_drift() {
    assert!(needs_viewport_target_sync(
        None,
        Some((1918, 1046)),
        (1918, 1046)
    ));
    assert!(needs_viewport_target_sync(
        Some((1918, 1046)),
        Some((1280, 720)),
        (1918, 1046)
    ));
    assert!(needs_viewport_target_sync(
        Some((720, 452)),
        Some((720, 452)),
        (1918, 1046)
    ));
    assert!(!needs_viewport_target_sync(
        Some((1918, 1046)),
        Some((1918, 1046)),
        (1918, 1046)
    ));
    assert!(!needs_viewport_target_sync(
        Some((1918, 1046)),
        None,
        (1918, 1046)
    ));
}
