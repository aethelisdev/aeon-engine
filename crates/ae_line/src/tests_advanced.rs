// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests for cross-sections (`MultiPlane`, `Tube`, `CustomProfile`), cap winding, CW reversal,
//! per-point attributes with `NaN` sanitization, closed-loop twist continuity, dual `uv1`,
//! adaptive subdivision (`max_depth` & behind-camera guard), and zero-allocation reuse.

use crate::{
    AdaptiveSubdivideConfig, LineProjection, LineScratchBuffer, LineViewParams, adaptive_subdivide,
    f16_to_f32, tessellate_line_renderer,
};
use ae_plugin_api::{
    LineAlignment, LineCrossSection, LineLightingMode, LinePointAttributes, LineRenderer,
    LineSubdivision, LineTextureMode, LineTwistCurve, WidthKey,
};
use glam::{Mat4, Vec3};

#[test]
fn test_cross_sections_multi_plane_tube_cap_winding_and_cw_custom_profile() {
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 4.0]]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 1.0, 0.0]));
    line.lighting_mode = LineLightingMode::Lit;
    line.width_multiplier = 2.0;

    let mut scratch = LineScratchBuffer::new();
    let view = LineViewParams::default();

    // MultiPlane with clamped planes=1 -> 2 planes, 2 spine pts -> 8 verts, 12 indices.
    line.set_cross_section(LineCrossSection::MultiPlane { planes: 1 });
    let mp_stats = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert_eq!(mp_stats.vertex_count, 8);
    assert_eq!(mp_stats.index_count, 12);
    assert_eq!(scratch.uv1_vertices.len(), mp_stats.vertex_count);

    // Tube with 6 sides -> body (14) + 2 end caps (14) = 28 verts.
    line.set_cross_section(LineCrossSection::Tube { sides: 6 });
    let tube_stats = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert_eq!(tube_stats.vertex_count, 28);
    assert_eq!(scratch.lighting_vertices.len(), 28);
    assert_eq!(scratch.uv1_vertices.len(), 28);

    // Verify start cap triangles face -Z and end cap triangles face +Z (CCW outward winding).
    let idx_len = scratch.indices.len();
    let start_cap_start = idx_len - 12 * 3;
    let end_cap_start = idx_len - 6 * 3;
    for base in (start_cap_start..end_cap_start).step_by(3) {
        let p0 = Vec3::from_array(scratch.vertices[scratch.indices[base] as usize].position);
        let p1 = Vec3::from_array(scratch.vertices[scratch.indices[base + 1] as usize].position);
        let p2 = Vec3::from_array(scratch.vertices[scratch.indices[base + 2] as usize].position);
        assert!((p1 - p0).cross(p2 - p0).z < -1e-4, "start cap must face -Z");
    }
    for base in (end_cap_start..idx_len).step_by(3) {
        let p0 = Vec3::from_array(scratch.vertices[scratch.indices[base] as usize].position);
        let p1 = Vec3::from_array(scratch.vertices[scratch.indices[base + 1] as usize].position);
        let p2 = Vec3::from_array(scratch.vertices[scratch.indices[base + 2] as usize].position);
        assert!((p1 - p0).cross(p2 - p0).z > 1e-4, "end cap must face +Z");
    }

    // CW offset CustomProfile reverses to CCW outward winding and caps around centroid (x=2).
    line.set_cross_section(LineCrossSection::CustomProfile(vec![
        [1.5, -0.5],
        [1.5, 0.5],
        [2.5, 0.5],
        [2.5, -0.5],
    ]));
    let prof_stats = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert!(prof_stats.vertex_count > 10);
    // First body vertex normal must point outward from centroid x=2 (negative/positive away).
    let v0 = Vec3::from_array(scratch.vertices[0].position);
    let n0 = Vec3::new(
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[0]),
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[1]),
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[2]),
    );
    // Entity side is -X, so x=2 in profile sits at world x=-2.
    let from_centroid = Vec3::new(v0.x - (-2.0), v0.y, 0.0);
    assert!(
        n0.dot(from_centroid) > 0.0,
        "CW profile normal must point outward"
    );

    // Empty/NaN custom profile falls back cleanly to Planar.
    line.set_cross_section(LineCrossSection::CustomProfile(vec![[f32::NAN, 0.0]]));
    assert_eq!(
        tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch).vertex_count,
        4
    );

    // 80-vertex custom profile (>64) stays strictly zero-allocation on warm frames.
    let poly_80: Vec<[f32; 2]> = (0..80)
        .map(|k| {
            let a = (k as f32 / 80.0) * core::f32::consts::TAU;
            [a.cos(), a.sin()]
        })
        .collect();
    line.set_cross_section(LineCrossSection::CustomProfile(poly_80));
    let _ = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    let cap_before = scratch.total_capacity_elements();
    let _ = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert_eq!(scratch.total_capacity_elements(), cap_before);
}

#[test]
fn test_point_attributes_nan_index_alignment_closed_twist_dual_uv_and_adaptive_max_depth() {
    // 1. Leading NaN must NOT shift point_attributes onto the wrong control point.
    let mut line = LineRenderer::default();
    line.set_points(vec![[f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0], [5.0, 0.0, 0.0]]);
    line.set_alignment(LineAlignment::ParallelTransport {
        initial_normal: [0.0, 1.0, 0.0],
    });
    line.lighting_mode = LineLightingMode::Lit;
    line.width_multiplier = 2.0;
    line.set_texture_mode(LineTextureMode::Stretch);
    line.uv1.texture_mode = LineTextureMode::Tile {
        units_per_repeat: 1.0,
    };
    line.set_point_attributes(vec![
        LinePointAttributes {
            width_scale: 99.0, // belongs to dropped NaN point!
            ..Default::default()
        },
        LinePointAttributes {
            width_scale: 1.0,
            ..Default::default()
        },
        LinePointAttributes {
            width_scale: 2.0,
            twist_rad: core::f32::consts::FRAC_PI_2,
            ..Default::default()
        },
    ]);
    line.set_twist_curve(LineTwistCurve {
        keys: vec![
            WidthKey::new(0.0, -core::f32::consts::FRAC_PI_2),
            WidthKey::new(1.0, 0.0),
        ],
    });

    let mut scratch = LineScratchBuffer::new();
    let view = LineViewParams::default();
    tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert!((scratch.half_widths[0] - 1.0).abs() < 1e-4);
    assert!((scratch.half_widths[1] - 2.0).abs() < 1e-4);
    assert!((scratch.vertices[2].uv[0] - 1.0).abs() < 1e-4);
    assert!((scratch.uv1_vertices[2].uv1[0] - 5.0).abs() < 1e-4);

    // 2. Closed loop twist mismatch redistributes linearly so seam normal closes continuously.
    let mut closed = LineRenderer::default();
    closed.set_points(vec![
        [0.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [3.0, 3.0, 0.0],
        [0.0, 3.0, 0.0],
    ]);
    closed.closed_loop = true;
    closed.lighting_mode = LineLightingMode::Lit;
    closed.set_alignment(LineAlignment::ParallelTransport {
        initial_normal: [0.0, 0.0, 1.0],
    });
    closed.set_twist_curve(LineTwistCurve {
        keys: vec![WidthKey::new(0.0, 0.0), WidthKey::new(1.0, 1.1)],
    });
    tessellate_line_renderer(&closed, Mat4::IDENTITY, &view, &mut scratch);
    let n_first = Vec3::new(
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[0]),
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[1]),
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[2]),
    );
    let last_l = (scratch.spine_pts.len() - 1) * 2;
    let n_last = Vec3::new(
        f16_to_f32(scratch.lighting_vertices[last_l].normal_f16[0]),
        f16_to_f32(scratch.lighting_vertices[last_l].normal_f16[1]),
        f16_to_f32(scratch.lighting_vertices[last_l].normal_f16[2]),
    );
    assert!(n_first.dot(n_last) > 0.99);

    // 3. Adaptive subdivision preserves midpoint even at max_depth == 1 (never drops u1 < 1.0).
    let pts = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 2.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
    ];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    let mut src_t = Vec::new();
    adaptive_subdivide(
        &pts,
        AdaptiveSubdivideConfig {
            max_angle_deg: 2.0,
            max_screen_error_px: 0.0,
            max_depth: 1,
        },
        false,
        &view,
        &mut stack,
        &mut out,
        &mut src_t,
    );
    assert!(out.len() >= 5, "max_depth=1 must retain split midpoints");
    for w in src_t.windows(2) {
        assert!(w[0] < w[1], "adaptive src_t must be strictly increasing");
    }

    // 4. Behind-camera perspective points must not force max-depth screen-error explosion.
    let behind_view = LineViewParams {
        projection: LineProjection::Perspective { fov_y_rad: 1.0 },
        camera_pos: Vec3::new(0.0, 0.0, 10.0),
        camera_forward: Vec3::new(0.0, 0.0, 1.0), // looking away from curve at z=0
        ..Default::default()
    };
    let mut bent = LineRenderer::default();
    bent.set_points(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
    bent.set_subdivision(LineSubdivision::Adaptive {
        max_angle_deg: 80.0,
        max_screen_error_px: 0.01,
        max_depth: 6,
    });
    let _ = tessellate_line_renderer(&bent, Mat4::IDENTITY, &behind_view, &mut scratch);
    assert_eq!(scratch.spine_pts.len(), 2);
}

#[test]
fn test_simplify_polyline_removed_indices_closed_loop_nan_and_deep_iterative() {
    use crate::spline::simplify_polyline_removed_indices;

    // Non-finite endpoint is removed without destroying valid interior vertices.
    let with_nan = [
        [f32::NAN, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [2.0, 0.0, 0.0],
    ];
    assert_eq!(
        simplify_polyline_removed_indices(&with_nan, false, 0.1),
        vec![0]
    );

    // Closed loop keeps >= 3 finite vertices even under very large tolerance.
    let quad = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ];
    assert_eq!(
        simplify_polyline_removed_indices(&quad, true, 100.0).len(),
        1
    );

    // Deep collinear polyline (5,000 points) runs iteratively without stack overflow.
    let deep: Vec<[f32; 3]> = (0..5000).map(|i| [i as f32, 0.0, 0.0]).collect();
    assert_eq!(
        simplify_polyline_removed_indices(&deep, false, 0.1).len(),
        4998
    );

    // Closed 10x10 square with tiny tolerance must preserve all 4 corners (no lost corner m - 1).
    let big_square = [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
    ];
    assert!(simplify_polyline_removed_indices(&big_square, true, 0.001).is_empty());

    // m == 2 with a leading NaN vertex must still report the non-finite index for removal.
    let two_finite_one_nan = [[f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
    assert_eq!(
        simplify_polyline_removed_indices(&two_finite_one_nan, false, 0.1),
        vec![0]
    );
}

#[test]
fn test_asymmetric_cw_profile_uv_order_and_non_finite_constant_curve_sanitization() {
    use ae_plugin_api::{ColorStop, LineColorGradient, LineWidthCurve};

    // Asymmetric CW rectangle (edges: 1.0, 4.0, 1.0, 4.0 -> perimeter 10.0).
    // After reversing to CCW, edge lengths between consecutive ring vertices must match V deltas.
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 2.0]]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 1.0, 0.0]));
    line.width_multiplier = 2.0; // half_w = 1.0 so profile coords map 1:1 to world units.
    line.set_cross_section(LineCrossSection::CustomProfile(vec![
        [0.0, 0.0],
        [0.0, 1.0],
        [4.0, 1.0],
        [4.0, 0.0],
    ]));
    let mut scratch = LineScratchBuffer::new();
    let view = LineViewParams::default();
    tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);

    for k in 0..4 {
        let p0 = Vec3::from_array(scratch.vertices[k].position);
        let p1 = Vec3::from_array(scratch.vertices[k + 1].position);
        let seg_len = p0.distance(p1);
        let dv = scratch.vertices[k + 1].uv[1] - scratch.vertices[k].uv[1];
        assert!(
            (dv - seg_len / 10.0).abs() < 1e-4,
            "reversed CW profile edge {k} length {seg_len} must match dv {dv}"
        );
    }

    // Equal 2-key INFINITY width and negative/INFINITY RGB gradient must sanitize cleanly.
    let mut bad = LineRenderer::default();
    bad.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    bad.width_curve = LineWidthCurve {
        keys: vec![
            WidthKey::new(0.0, f32::INFINITY),
            WidthKey::new(1.0, f32::INFINITY),
        ],
    };
    bad.color_gradient = LineColorGradient {
        stops: vec![
            ColorStop::new(0.0, [-2.0, f32::INFINITY, 0.5, 1.0]),
            ColorStop::new(1.0, [-2.0, f32::INFINITY, 0.5, 1.0]),
        ],
    };
    tessellate_line_renderer(&bad, Mat4::IDENTITY, &view, &mut scratch);
    assert!(scratch.half_widths.iter().all(|w| w.is_finite()));
    assert!(
        scratch
            .colors
            .iter()
            .all(|c| c.iter().all(|ch| ch.is_finite() && *ch >= 0.0))
    );
}
