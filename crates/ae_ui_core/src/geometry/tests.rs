// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Golden-reference unit tests for NineSlice, Tiled, PreserveAspect, and Radial360 geometry.

use super::*;
use ae_plugin_api::UiRect;

#[test]
fn test_nine_slice_and_undersized_proportional_shrink_golden() {
    let uv = UiRect::new(0.0, 0.0, 1.0, 1.0);
    let mut quads = Vec::new();

    // Standard 200x100 box with 64x64 texture and [16, 16, 16, 16] borders -> 9 distinct quads
    generate_nine_slice_quads(
        UiRect::new(0.0, 0.0, 200.0, 100.0),
        [64.0, 64.0],
        [16.0, 16.0, 16.0, 16.0],
        uv,
        [1.0; 4],
        &mut quads,
    );
    assert_eq!(quads.len(), 9);
    // Top-left corner preserves exact 16x16 size & 0.25x0.25 UV slice
    assert_eq!(quads[0].rect, UiRect::new(0.0, 0.0, 16.0, 16.0));
    assert_eq!(quads[0].uv, UiRect::new(0.0, 0.0, 0.25, 0.25));
    // Center slice fills [16..184] x [16..84]
    assert_eq!(quads[4].rect, UiRect::new(16.0, 16.0, 184.0, 84.0));

    // Undersized 16x16 box with [16, 16, 16, 16] borders shrinks symmetrically to 8x8 corners (4 quads)
    generate_nine_slice_quads(
        UiRect::new(0.0, 0.0, 16.0, 16.0),
        [64.0, 64.0],
        [16.0, 16.0, 16.0, 16.0],
        uv,
        [1.0; 4],
        &mut quads,
    );
    assert_eq!(quads.len(), 4);
    assert_eq!(quads[0].rect, UiRect::new(0.0, 0.0, 8.0, 8.0));
    assert_eq!(quads[3].rect, UiRect::new(8.0, 8.0, 16.0, 16.0));
}

#[test]
fn test_preserve_aspect_tiled_and_radial360_golden_and_negative_bounds() {
    let uv = UiRect::new(0.0, 0.0, 1.0, 1.0);

    // PreserveAspect: 100x50 texture centered inside 200x200 box -> 200x100 quad at y = [50..150]
    let asp = generate_preserve_aspect_quad(
        UiRect::new(0.0, 0.0, 200.0, 200.0),
        [100.0, 50.0],
        uv,
        [1.0; 4],
    )
    .expect("valid quad");
    assert_eq!(asp.rect, UiRect::new(0.0, 50.0, 200.0, 150.0));
    assert!(
        generate_preserve_aspect_quad(
            UiRect::new(0.0, 0.0, 100.0, 100.0),
            [f32::NAN, 10.0],
            uv,
            [1.0; 4]
        )
        .is_none()
    );

    // Tiled: 50x25 box with 20x20 tile -> 3 cols x 2 rows = 6 quads, trailing col has uv_max = 0.5
    let mut tiles = Vec::new();
    generate_tiled_quads(
        UiRect::new(0.0, 0.0, 50.0, 25.0),
        [20.0, 20.0],
        uv,
        [1.0; 4],
        &mut tiles,
    );
    assert_eq!(tiles.len(), 6);
    assert!((tiles[2].rect.width() - 10.0).abs() < 1e-4);
    assert!((tiles[2].uv.max_x - 0.5).abs() < 1e-4);

    // Radial360: 25% clockwise from Top spans exact top-right quadrant [center -> top_mid -> top_right -> right_mid]
    let mut tris = Vec::new();
    generate_radial_360_triangles(
        UiRect::new(0.0, 0.0, 100.0, 100.0),
        0.25,
        UiRadialOrigin::Top,
        UiRadialFillDirection::Clockwise,
        uv,
        [1.0; 4],
        &mut tris,
    );
    assert_eq!(tris.len(), 2);
    assert_eq!(tris[0].positions[0], [50.0, 50.0]);
    assert_eq!(tris[0].positions[1], [50.0, 0.0]);
    assert_eq!(tris[0].positions[2], [100.0, 0.0]);
    assert!((tris[1].positions[2][0] - 100.0).abs() < 1e-3);
    assert!((tris[1].positions[2][1] - 50.0).abs() < 1e-3);

    // Zero / NaN Radial360 safely emits 0 triangles
    generate_radial_360_triangles(
        UiRect::new(0.0, 0.0, 100.0, 100.0),
        f32::NAN,
        UiRadialOrigin::Top,
        UiRadialFillDirection::Clockwise,
        uv,
        [1.0; 4],
        &mut tris,
    );
    assert!(tris.is_empty());
}
