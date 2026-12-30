// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive golden geometry, negative/fault-injection, holonomy, circumscribing SDF,
//! sub-pixel AA, non-uniform scale, baking, and zero-allocation tests for `ae_line`.

use crate::*;
use ae_plugin_api::{
    LineAlignment, LineCapStyle, LineColorGradient, LineCornerStyle, LineLightingMode,
    LineRenderer, LineSubdivision, LineTextureMode, LineWidthCurve,
};
use core::f32::consts::PI;
use glam::{Mat4, Vec3};

#[test]
fn test_vertex_sizes_and_f16_hdr_roundtrip() {
    assert_eq!(core::mem::size_of::<LineVertex>(), 32);
    assert_eq!(core::mem::size_of::<LineLightingVertex>(), 16);

    for v in [0.0_f32, 0.5, 1.0, 3.5, 42.25, -1.25] {
        let h = f32_to_f16(v);
        let back = f16_to_f32(h);
        assert!((back - v).abs() < 0.05, "v={v}, back={back}");
    }
    // NaN -> 0.0, Inf -> finite max (no HDR bloom poisoning).
    assert_eq!(f16_to_f32(f32_to_f16(f32::NAN)), 0.0);
    assert_eq!(f16_to_f32(f32_to_f16(f32::INFINITY)), 65_504.0);
    assert_eq!(f16_to_f32(f32_to_f16(f32::NEG_INFINITY)), -65_504.0);

    // Float16x2 SDF packing preserves r_outer = 1/cos(PI/8) and sqrt(2) > 1.0 without clamping.
    for r_outer in [1.0 / (PI / 8.0).cos(), core::f32::consts::SQRT_2] {
        let packed = pack_sdf_edge([r_outer, -r_outer]);
        let unpacked = unpack_sdf_edge(packed);
        assert!((unpacked[0] - r_outer).abs() < 0.001);
        assert!((unpacked[1] + r_outer).abs() < 0.001);
    }
    assert_eq!(pack_sdf_edge([f32::NAN, 0.0]), [0, 0]);
}

#[test]
fn test_gpu_local_transform_eligibility_and_aabb_projection() {
    use ae_plugin_api::LineSpace;
    let moved = Mat4::from_translation(Vec3::new(10.0, 2.0, -5.0));
    let uniform = Mat4::from_scale(Vec3::splat(3.0));
    let non_uniform = Mat4::from_scale(Vec3::new(3.0, 1.0, 1.0));
    let mirrored = Mat4::from_scale(Vec3::splat(-1.0));
    let singular = Mat4::from_scale(Vec3::new(0.0, f32::NAN, 1.0));

    assert!(!can_use_gpu_local_transform(LineSpace::World, moved, true));
    assert!(can_use_gpu_local_transform(LineSpace::Local, moved, false));
    assert!(can_use_gpu_local_transform(
        LineSpace::Local,
        uniform,
        false
    ));
    assert!(!can_use_gpu_local_transform(
        LineSpace::Local,
        mirrored,
        true
    ));
    assert!(!can_use_gpu_local_transform(
        LineSpace::Local,
        non_uniform,
        false
    ));
    assert!(can_use_gpu_local_transform(
        LineSpace::Local,
        non_uniform,
        true
    ));
    assert!(has_non_uniform_scale(singular));

    let local = LineAabb {
        min: Vec3::new(-1.0, -2.0, 0.0),
        max: Vec3::new(1.0, 2.0, 4.0),
    };
    let world = transform_aabb(local, moved);
    assert_eq!(world.min, Vec3::new(9.0, 0.0, -5.0));
    assert_eq!(world.max, Vec3::new(11.0, 4.0, -1.0));
    assert!(!transform_aabb(LineAabb::EMPTY, moved).is_valid());
}

#[test]
fn test_empty_single_nan_and_coincident_points_return_empty() {
    let mut scratch = LineScratchBuffer::new();
    let view = LineViewParams::default();

    let mut line = LineRenderer {
        alignment: LineAlignment::TransformZ,
        ..Default::default()
    };
    assert_eq!(
        tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch).vertex_count,
        0
    );

    line.set_points(vec![[1.0, 2.0, 3.0]]);
    assert_eq!(
        tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch).vertex_count,
        0
    );

    line.set_points(vec![
        [f32::NAN, 0.0, 0.0],
        [f32::INFINITY, 1.0, 0.0],
        [0.0, 0.0, 0.0],
        [1e-7, 0.0, 0.0],
    ]);
    assert_eq!(
        tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch).vertex_count,
        0
    );

    // Disabled component outputs nothing even with valid points.
    line.enabled = false;
    line.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    assert_eq!(
        tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch).vertex_count,
        0
    );
}

#[test]
fn test_golden_flat_quad_and_arc_length_uvs() {
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0]]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_width_multiplier(2.0); // half_width = 1.0
    line.set_texture_mode(LineTextureMode::Tile {
        units_per_repeat: 2.0,
    });

    let mut scratch = LineScratchBuffer::new();
    let stats = tessellate_line_renderer(
        &line,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );
    assert_eq!(stats.vertex_count, 4);
    assert_eq!(stats.index_count, 6);
    assert!((stats.total_arc_length - 4.0).abs() < 1e-5);
    assert!(scratch.lighting_vertices.is_empty());

    // Golden coordinates: X ∈ [0, 4], Y ∈ [-1, 1], U ∈ [0, 2].
    assert_eq!(scratch.vertices[0].uv, [0.0, 0.0]);
    assert_eq!(scratch.vertices[1].uv, [0.0, 1.0]);
    assert_eq!(scratch.vertices[2].uv, [2.0, 0.0]);
    assert_eq!(scratch.vertices[3].uv, [2.0, 1.0]);
    assert!((scratch.vertices[0].position[1].abs() - 1.0).abs() < 1e-5);
    assert!((stats.aabb.min.y + 1.0).abs() < 1e-5);
    assert!((stats.aabb.max.y - 1.0).abs() < 1e-5);
}

#[test]
fn test_round_cap_circumscribes_unit_circle_even_at_4_segments() {
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_width_multiplier(2.0);
    line.set_cap_style(LineCapStyle::Round { segments: 4 });

    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(
        &line,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );

    // Every chord midpoint between consecutive outer arc vertices must sit at distance >= 1.0
    // (exact circle tangency) so SDF dist == 1.0 never clips or ripples.
    let expected_r = 1.0 / (PI / 8.0).cos();
    let outer_pts: Vec<[f32; 2]> = scratch
        .vertices
        .iter()
        .map(|v| unpack_sdf_edge(v.sdf_edge))
        .filter(|e| (e[0] * e[0] + e[1] * e[1]).sqrt() > 1.05)
        .collect();
    assert!(outer_pts.len() >= 10, "expected round cap arc vertices");
    for p in &outer_pts {
        let r = (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!(
            (r - expected_r).abs() < 0.01,
            "expected r={expected_r}, got {r}"
        );
    }
    // Check chord midpoint between first two consecutive arc points at start cap.
    let mid_x = 0.5 * (outer_pts[0][0] + outer_pts[1][0]);
    let mid_y = 0.5 * (outer_pts[0][1] + outer_pts[1][1]);
    let mid_dist = (mid_x * mid_x + mid_y * mid_y).sqrt();
    assert!(
        mid_dist >= 0.999,
        "round cap chord midpoint must stay outside unit circle, got {mid_dist}"
    );
}

#[test]
fn test_closed_loop_duplicates_uv_seam_and_closes_parallel_transport_holonomy() {
    let mut line = LineRenderer::default();
    let radius = 3.0_f32;
    let count = 24usize;
    let pts: Vec<[f32; 3]> = (0..count)
        .map(|i| {
            let t = 2.0 * PI * (i as f32 / count as f32);
            // 3D tilted trefoil-like curve with non-zero geometric holonomy.
            [radius * t.cos(), radius * t.sin(), 0.8 * (2.0 * t).sin()]
        })
        .collect();
    line.set_points(pts);
    line.set_closed_loop(true);
    line.set_alignment(LineAlignment::ParallelTransport {
        initial_normal: [0.0, 0.0, 1.0],
    });
    line.set_width_multiplier(0.4);
    line.lighting_mode = LineLightingMode::Lit;

    let mut scratch = LineScratchBuffer::new();
    let stats = tessellate_line_renderer(
        &line,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );
    assert!(stats.vertex_count > count * 2);
    assert_eq!(scratch.lighting_vertices.len(), scratch.vertices.len());

    // First seam vertex has u=0.0; duplicated closing seam vertex has u=1.0 (never wraps back to 0.0).
    let first_u = scratch.vertices[0].uv[0];
    let last_body_u = scratch.u_coords[scratch.u_coords.len() - 1];
    assert_eq!(first_u, 0.0);
    assert!((last_body_u - 1.0).abs() < 1e-5);

    // Adjacent normals along the 3D loop never flip 180°, and seam normal matches start normal.
    for i in 1..scratch.normals.len() {
        assert!(
            scratch.normals[i - 1].dot(scratch.normals[i]) > 0.5,
            "unexpected frame twist at index {i}"
        );
    }
    let seam_dot = scratch.normals[0].dot(*scratch.normals.last().expect("last normal"));
    assert!(
        seam_dot > 0.999,
        "closed-loop holonomy redistribution must match start/end normals, dot={seam_dot}"
    );
}

#[test]
fn test_sharp_180_hairpin_and_parallel_camera_stay_finite() {
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_corner_style(LineCornerStyle::Miter { limit: 4.0 });
    line.set_width_multiplier(1.0);

    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(
        &line,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );
    assert!(!scratch.vertices.is_empty());
    for v in &scratch.vertices {
        assert!(Vec3::from_array(v.position).is_finite());
        assert!(
            Vec3::from_array(v.position).length() < 10.0,
            "miter spike detected: {:?}",
            v.position
        );
    }

    // Parallel camera looking straight down the ribbon axis.
    let mut view_line = LineRenderer::default();
    view_line.set_points(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 5.0]]);
    view_line.set_alignment(LineAlignment::View);
    let view = LineViewParams {
        camera_pos: Vec3::new(0.0, 0.0, 10.0),
        camera_forward: Vec3::NEG_Z,
        ..Default::default()
    };
    tessellate_line_renderer(&view_line, Mat4::IDENTITY, &view, &mut scratch);
    for v in &scratch.vertices {
        assert!(Vec3::from_array(v.position).is_finite());
    }
}

#[test]
fn test_local_non_uniform_scale_preserves_width_unless_opted_in() {
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_width_multiplier(1.0);
    let world = Mat4::from_scale(Vec3::new(3.0, 1.0, 1.0));

    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(&line, world, &LineViewParams::default(), &mut scratch);
    let w_independent = (scratch.vertices[1].position[1] - scratch.vertices[0].position[1]).abs();
    assert!((w_independent - 1.0).abs() < 1e-4);
    assert!((scratch.vertices[2].position[0] - 3.0).abs() < 1e-4);

    line.set_scale_width_with_transform(true);
    tessellate_line_renderer(&line, world, &LineViewParams::default(), &mut scratch);
    let w_scaled = (scratch.vertices[1].position[1] - scratch.vertices[0].position[1]).abs();
    assert!(
        w_scaled > 1.5,
        "expected width scaled when opted in, got {w_scaled}"
    );
}

#[test]
fn test_subpixel_min_screen_width_clamps_width_and_attenuates_alpha() {
    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    line.set_alignment(LineAlignment::View);
    line.set_width_multiplier(0.02); // 2 cm cable
    line.set_min_screen_width_px(2.0);
    line.set_color_gradient(LineColorGradient::solid([1.0, 1.0, 1.0, 1.0]));

    let far_view = LineViewParams {
        camera_pos: Vec3::new(0.0, 0.0, 80.0),
        camera_forward: Vec3::NEG_Z,
        camera_up: Vec3::Y,
        viewport_height_px: 1080.0,
        projection: LineProjection::Perspective {
            fov_y_rad: core::f32::consts::FRAC_PI_3,
        },
        directional_billboard: false,
    };

    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(&line, Mat4::IDENTITY, &far_view, &mut scratch);
    let width_world = (Vec3::from_array(scratch.vertices[1].position)
        - Vec3::from_array(scratch.vertices[0].position))
    .length();
    assert!(
        width_world > 0.02,
        "sub-pixel cable must expand above 2 cm to meet min_screen_width_px"
    );
    let alpha = f16_to_f32(scratch.vertices[0].color_hdr_f16[3]);
    assert!(
        alpha > 0.0 && alpha < 0.9,
        "sub-pixel alpha must attenuate proportionally, got {alpha}"
    );
}

#[test]
fn test_simplify_polyline_and_bake_apis() {
    let raw = vec![
        [0.0, 0.0, 0.0],
        [1.0, 0.01, 0.0],
        [2.0, 0.0, 0.0],
        [3.0, 2.0, 0.0],
    ];
    let simplified = simplify_polyline(&raw, 0.1);
    assert_eq!(simplified.len(), 3);
    assert_eq!(simplified[0], [0.0, 0.0, 0.0]);
    assert_eq!(simplified[2], [3.0, 2.0, 0.0]);

    // Negative tolerance keeps finite points unchanged.
    assert_eq!(simplify_polyline(&raw, -1.0).len(), 4);

    let mut line = LineRenderer::default();
    line.set_points(raw);
    line.set_alignment(LineAlignment::TransformZ);
    line.set_subdivision(LineSubdivision::CatmullRom {
        subdivisions_per_segment: 4,
        alpha: 0.5,
    });
    let baked = bake_to_model_data(&line, Mat4::IDENTITY, &LineViewParams::default());
    assert_eq!(baked.positions.len(), baked.normals.len());
    assert_eq!(baked.positions.len(), baked.uvs.len());
    assert_eq!(baked.positions.len(), baked.colors.len());
    assert!(!baked.indices.is_empty());
    assert!(baked.aabb.is_valid());

    let poly2d = bake_to_polyline_collider_2d(&line, Mat4::IDENTITY, 0.05);
    assert!(poly2d.len() >= 3);
}

#[test]
fn test_steady_state_scratch_buffer_zero_reallocation() {
    let mut line = LineRenderer::default();
    line.set_points(
        (0..32)
            .map(|i| [i as f32 * 0.25, (i as f32 * 0.4).sin(), 0.0])
            .collect(),
    );
    line.set_width_curve(LineWidthCurve::endpoints(0.5, 1.5));
    line.set_corner_style(LineCornerStyle::Round { segments: 4 });
    line.set_cap_style(LineCapStyle::Round { segments: 4 });

    let mut scratch = LineScratchBuffer::new();
    let view = LineViewParams::default();
    // Warm-up call sizes internal buffers once.
    tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    let warmed_cap = scratch.total_capacity_elements();
    assert!(warmed_cap > 0);

    // 20 subsequent frames must perform zero capacity growth (zero heap reallocation).
    for _ in 0..20 {
        tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
        assert_eq!(scratch.total_capacity_elements(), warmed_cap);
    }
}

#[test]
fn test_inner_bow_tie_clamping_on_short_sharp_corner() {
    let mut line = LineRenderer::default();
    // Very short adjacent segments (0.5) with wide ribbon (width = 2.0, half = 1.0) and sharp 90° turn.
    line.set_points(vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.5, 0.5, 0.0]]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_corner_style(LineCornerStyle::Miter { limit: 10.0 });
    line.set_width_multiplier(2.0);

    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(
        &line,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );
    for v in &scratch.vertices {
        let p = Vec3::from_array(v.position);
        assert!(p.is_finite());
        assert!(
            p.x <= 2.0 && p.x >= -1.0 && p.y <= 2.0 && p.y >= -1.5,
            "sharp short corner folded or spiked unexpectedly: {p:?}"
        );
    }
    // Inner corner (index 2 = left vertex at corner (0.5, 0.0)) must not fold behind p_prev.x=0.0 or past p_next.y=0.5.
    let inner = Vec3::from_array(scratch.vertices[2].position);
    assert!(
        inner.x >= -1e-4 && inner.x <= 0.501 && inner.y >= -1e-4 && inner.y <= 0.501,
        "inner corner folded outside adjacent segments: {inner:?}"
    );
}

#[test]
fn test_f16_subnormal_precision_and_overflow_safety() {
    // Subnormal values that previously corrupted via (113 - exp) shift bug.
    for v in [
        1e-5_f32,
        3e-5,
        6.097555e-5,
        6.103_515_3e-5,
        5.9604645e-8,
        PI.sin(),
    ] {
        let h = f32_to_f16(v);
        let back = f16_to_f32(h);
        assert!(
            back.is_finite() && (back - v).abs() <= v.abs() * 0.01 + 1e-6,
            "f16 subnormal mismatch: v={v}, bits={h:#06x}, back={back}"
        );
    }
    // Exact subnormal-to-normal rounding carry at exp=112, mant=0x7FF000 -> 0x0400 (2^-14).
    let carry_in = f32::from_bits((112u32 << 23) | 0x007F_F000);
    assert_eq!(f32_to_f16(carry_in), 0x0400);
    // Max subnormal rounding up must never panic in debug builds.
    let max_sub = f32::from_bits((112u32 << 23) | 0x007F_FFFF);
    assert_eq!(f32_to_f16(max_sub), 0x0400);
}

#[test]
fn test_all_triangle_windings_face_positive_normal_and_square_cap_sdf() {
    let view = LineViewParams::default();
    let expected_n = Vec3::Z;

    for corner in [
        LineCornerStyle::Miter { limit: 4.0 },
        LineCornerStyle::Bevel,
        LineCornerStyle::Round { segments: 4 },
    ] {
        for cap in [
            LineCapStyle::Flat,
            LineCapStyle::Square,
            LineCapStyle::Round { segments: 4 },
        ] {
            for pts in [
                // Left turn (+X -> +Y)
                vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 3.0, 0.0]],
                // Right turn (+X -> -Y)
                vec![[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, -3.0, 0.0]],
            ] {
                let mut line = LineRenderer::default();
                line.set_points(pts);
                line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
                line.set_width_multiplier(1.0);
                line.set_corner_style(corner);
                line.set_cap_style(cap);

                let mut scratch = LineScratchBuffer::new();
                tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
                assert!(!scratch.indices.is_empty());

                // Every triangle must have CCW winding facing +Z.
                for tri in scratch.indices.as_chunks::<3>().0 {
                    let v0 = Vec3::from_array(scratch.vertices[tri[0] as usize].position);
                    let v1 = Vec3::from_array(scratch.vertices[tri[1] as usize].position);
                    let v2 = Vec3::from_array(scratch.vertices[tri[2] as usize].position);
                    let cross = (v1 - v0).cross(v2 - v0);
                    assert!(
                        cross.dot(expected_n) >= -1e-6,
                        "back-facing triangle for corner={corner:?}, cap={cap:?}, dot={}",
                        cross.dot(expected_n)
                    );
                }

                // Square caps must never emit sdf_edge length > 1.0 (which would round corners).
                if matches!(cap, LineCapStyle::Square)
                    && !matches!(corner, LineCornerStyle::Round { .. })
                {
                    for v in &scratch.vertices {
                        let e = unpack_sdf_edge(v.sdf_edge);
                        let dist = (e[0] * e[0] + e[1] * e[1]).sqrt();
                        assert!(
                            dist <= 1.001,
                            "Square cap vertex rounded by SDF > 1.0: {e:?} (dist={dist})"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn test_closed_square_with_miter_has_four_sharp_corners_without_bevel_joins() {
    let mut line = LineRenderer::default();
    line.set_points(vec![
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 4.0, 0.0],
        [0.0, 4.0, 0.0],
    ]);
    line.set_closed_loop(true);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_corner_style(LineCornerStyle::Miter { limit: 4.0 });
    line.set_width_multiplier(1.0);

    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(
        &line,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );
    // 5 spine entries (0,1,2,3,4=seam duplicate) * 2 vertices = 10 vertices, 4 quads = 24 indices.
    assert_eq!(scratch.vertices.len(), 10);
    assert_eq!(scratch.indices.len(), 24);
    assert_eq!(scratch.vertices[0].uv[0], 0.0);
    assert!((scratch.vertices[8].uv[0] - 1.0).abs() < 1e-5);
}

#[test]
fn test_subdivided_wide_curve_keeps_clean_miters_without_spurious_bevels() {
    let mut line = LineRenderer::default();
    line.set_points(vec![
        [0.0, 0.0, 0.0],
        [2.0, 0.3, 0.0],
        [4.0, 0.0, 0.0],
        [6.0, -0.3, 0.0],
    ]);
    line.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    line.set_corner_style(LineCornerStyle::Miter { limit: 4.0 });
    line.set_width_multiplier(1.2); // wider than each subdivided span (~0.25)
    line.set_subdivision(LineSubdivision::CatmullRom {
        subdivisions_per_segment: 8,
        alpha: 0.5,
    });

    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(
        &line,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );
    // True inner projection half_w * tan(turn/2) stays tiny on gentle bends, so zero bevel joins.
    let expected_verts = scratch.spine_pts.len() * 2;
    assert_eq!(
        scratch.vertices.len(),
        expected_verts,
        "gentle subdivided curve must stay pure miter (no spurious bevel splits)"
    );
}

#[test]
fn test_closed_bake_deduplicates_seam_shear_transform_z_and_round_cap_v() {
    // 1. Closed-loop 2D polyline bake omits the redundant tail vertex.
    let mut closed = LineRenderer::default();
    closed.set_closed_loop(true);
    closed.set_points(vec![
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ]);
    let poly = bake_to_polyline_collider_2d(&closed, Mat4::IDENTITY, 0.01);
    assert_eq!(poly.len(), 4);

    // 2. TransformZ uses cofactor normal under shear so normal stays orthogonal to local XY plane.
    let shear = Mat4::from_cols(
        Vec3::new(1.0, 0.0, 0.0).extend(0.0),
        Vec3::new(0.0, 1.0, 0.0).extend(0.0),
        Vec3::new(1.5, 0.0, 1.0).extend(0.0),
        Vec3::ZERO.extend(1.0),
    );
    let mut sheared = LineRenderer::default();
    sheared.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    sheared.set_alignment(LineAlignment::TransformZ);
    sheared.lighting_mode = LineLightingMode::Lit;
    let mut scratch = LineScratchBuffer::new();
    tessellate_line_renderer(&sheared, shear, &LineViewParams::default(), &mut scratch);
    assert!(!scratch.lighting_vertices.is_empty());
    let n0 = scratch.lighting_vertices[0].normal_f16;
    let ny = f16_to_f32(n0[1]);
    let nx = f16_to_f32(n0[0]);
    let nz = f16_to_f32(n0[2]);
    // Local XY plane is still world XY despite X-shear on Z, so normal must remain (0, 0, 1).
    assert!(nx.abs() < 1e-3 && ny.abs() < 1e-3 && (nz - 1.0).abs() < 1e-3);

    // 3. Round cap outer vertices span full V range [0.0, 1.0] even at segments = 2.
    let mut capped = LineRenderer::default();
    capped.set_points(vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    capped.set_alignment(LineAlignment::FixedNormal([0.0, 0.0, 1.0]));
    capped.set_cap_style(LineCapStyle::Round { segments: 2 });
    tessellate_line_renderer(
        &capped,
        Mat4::IDENTITY,
        &LineViewParams::default(),
        &mut scratch,
    );
    let min_v = scratch
        .vertices
        .iter()
        .map(|v| v.uv[1])
        .fold(f32::INFINITY, f32::min);
    let max_v = scratch
        .vertices
        .iter()
        .map(|v| v.uv[1])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(min_v <= 1e-5 && (max_v - 1.0).abs() <= 1e-5);
}

#[test]
fn test_hairpin_bevel_round_width_bake_dedup_and_texture_modes() {
    let view = LineViewParams::default();
    let mut scratch = LineScratchBuffer::new();

    for corner in [
        LineCornerStyle::Bevel,
        LineCornerStyle::Round { segments: 4 },
    ] {
        let mut hairpin = LineRenderer {
            alignment: LineAlignment::FixedNormal([0.0, 0.0, 1.0]),
            width_multiplier: 2.0,
            corner_style: corner,
            cap_style: LineCapStyle::Flat,
            ..Default::default()
        };
        hairpin.set_points(vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
        let stats = tessellate_line_renderer(&hairpin, Mat4::IDENTITY, &view, &mut scratch);
        assert!(stats.vertex_count >= 6);
        assert!(
            scratch
                .vertices
                .iter()
                .all(|v| Vec3::from_array(v.position).is_finite())
        );
        let tail = &scratch.vertices[scratch.vertices.len() - 2..];
        let end_w =
            (Vec3::from_array(tail[0].position) - Vec3::from_array(tail[1].position)).length();
        assert!(
            (end_w - 2.0).abs() < 1e-3,
            "corner={corner:?}, end_w={end_w}"
        );
    }

    let mut round_corner = LineRenderer {
        alignment: LineAlignment::FixedNormal([0.0, 0.0, 1.0]),
        corner_style: LineCornerStyle::Round { segments: 4 },
        cap_style: LineCapStyle::Flat,
        ..Default::default()
    };
    round_corner.set_points(vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0]]);
    let _ = tessellate_line_renderer(&round_corner, Mat4::IDENTITY, &view, &mut scratch);
    assert!(scratch.vertices.iter().any(|v| {
        let e = unpack_sdf_edge(v.sdf_edge);
        (e[0] * e[0] + e[1] * e[1]).sqrt() > 1.01
    }));

    let mut loop_line = LineRenderer {
        closed_loop: true,
        alignment: LineAlignment::ParallelTransport {
            initial_normal: [0.0, 1.0, 0.0],
        },
        subdivision: LineSubdivision::CatmullRom {
            subdivisions_per_segment: 4,
            alpha: 0.5,
        },
        ..Default::default()
    };
    loop_line.set_points(vec![
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 4.0, 0.0],
        [0.0, 4.0, 0.0],
    ]);
    let baked_2d = bake_to_polyline_collider_2d(&loop_line, Mat4::IDENTITY, 1000.0);
    assert!(
        baked_2d.len() <= 1,
        "expected deduped [A, A], got {baked_2d:?}"
    );
    let _ = tessellate_line_renderer(&loop_line, Mat4::IDENTITY, &view, &mut scratch);
    assert!(
        scratch
            .vertices
            .iter()
            .all(|v| Vec3::from_array(v.position).is_finite())
    );

    for tex_mode in [
        LineTextureMode::DistributePerSegment,
        LineTextureMode::RepeatPerSegment { repeats: 2.0 },
    ] {
        let mut px_line = LineRenderer {
            alignment: LineAlignment::View,
            width_mode: ae_plugin_api::LineWidthMode::ScreenPixels,
            width_multiplier: 8.0,
            texture_mode: tex_mode,
            ..Default::default()
        };
        px_line.set_points(vec![[0.0, 0.0, -5.0], [2.0, 0.0, -5.0], [5.0, 0.0, -5.0]]);
        let stats = tessellate_line_renderer(&px_line, Mat4::IDENTITY, &view, &mut scratch);
        assert!(stats.index_count > 0);
        let max_u = scratch
            .vertices
            .iter()
            .map(|v| v.uv[0])
            .fold(0.0_f32, f32::max);
        match tex_mode {
            LineTextureMode::DistributePerSegment => assert!((max_u - 1.0).abs() < 1e-3),
            LineTextureMode::RepeatPerSegment { repeats } => {
                assert!((max_u - repeats * 2.0).abs() < 1e-3)
            }
            _ => {}
        }
    }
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
fn test_cross_sections_multi_plane_tube_custom_profile_and_clamping() {
    use ae_plugin_api::LineCrossSection;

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

    // Tube with 6 sides -> body (7 * 2 = 14) + 2 end caps (2 * (1 + 6) = 14) = 28 verts.
    line.set_cross_section(LineCrossSection::Tube { sides: 6 });
    let tube_stats = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert_eq!(tube_stats.vertex_count, 28);
    assert_eq!(scratch.lighting_vertices.len(), 28);
    assert_eq!(scratch.uv1_vertices.len(), 28);
    // Outward radial normals on body ring 0 must point away from spine axis (x, y).
    for k in 0..6 {
        let p = Vec3::from_array(scratch.vertices[k].position);
        let n = Vec3::new(
            f16_to_f32(scratch.lighting_vertices[k].normal_f16[0]),
            f16_to_f32(scratch.lighting_vertices[k].normal_f16[1]),
            f16_to_f32(scratch.lighting_vertices[k].normal_f16[2]),
        );
        let radial = Vec3::new(p.x, p.y, 0.0).normalize();
        assert!(n.dot(radial) > 0.99);
    }

    // Closed CustomProfile square + empty/NaN fallback to Planar.
    line.set_cross_section(LineCrossSection::CustomProfile(vec![
        [-0.5, -0.5],
        [0.5, -0.5],
        [0.5, 0.5],
        [-0.5, 0.5],
    ]));
    let prof_stats = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert!(prof_stats.vertex_count > 10);
    assert_eq!(scratch.uv1_vertices.len(), prof_stats.vertex_count);

    line.set_cross_section(LineCrossSection::CustomProfile(vec![[f32::NAN, 0.0]]));
    let fallback_stats = tessellate_line_renderer(&line, Mat4::IDENTITY, &view, &mut scratch);
    assert_eq!(fallback_stats.vertex_count, 4);
}

#[test]
fn test_point_attributes_signed_twist_dual_uv_and_adaptive_subdivision() {
    use ae_plugin_api::{LineCrossSection, LinePointAttributes, LineTwistCurve, WidthKey};

    let mut line = LineRenderer::default();
    line.set_points(vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0]]);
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
            width_scale: 1.0,
            color: [1.0, 0.0, 0.0, 1.0],
            twist_rad: 0.0,
        },
        LinePointAttributes {
            width_scale: 2.0,
            color: [0.0, 1.0, 0.0, 0.5],
            twist_rad: core::f32::consts::FRAC_PI_2,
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

    // UV0 Stretch ends at 1.0 while independent UV1 Tile (1 unit) ends at 5.0!
    assert!((scratch.vertices[2].uv[0] - 1.0).abs() < 1e-4);
    assert!((scratch.uv1_vertices[2].uv1[0] - 5.0).abs() < 1e-4);
    assert_eq!(core::mem::size_of::<crate::LineUv1Vertex>(), 8);

    // Signed twist rotates start normal (-PI/2) and end normal (+PI/2) opposite directions.
    let n_start = Vec3::new(
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[0]),
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[1]),
        f16_to_f32(scratch.lighting_vertices[0].normal_f16[2]),
    );
    let n_end = Vec3::new(
        f16_to_f32(scratch.lighting_vertices[2].normal_f16[0]),
        f16_to_f32(scratch.lighting_vertices[2].normal_f16[1]),
        f16_to_f32(scratch.lighting_vertices[2].normal_f16[2]),
    );
    assert!(n_start.dot(n_end) < -0.9);
    // Point attribute width_scale doubles end width relative to start.
    assert!((scratch.half_widths[1] - scratch.half_widths[0] * 2.0).abs() < 1e-4);

    // Adaptive subdivision: straight line stays sparse; sharp bend refines densely.
    let mut straight = LineRenderer::default();
    straight.set_alignment(LineAlignment::TransformZ);
    straight.set_points(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
    straight.set_subdivision(LineSubdivision::Adaptive {
        max_angle_deg: 8.0,
        max_screen_error_px: 0.0,
        max_depth: 5,
    });
    assert!(straight.is_static_cacheable());
    let s_stats = tessellate_line_renderer(&straight, Mat4::IDENTITY, &view, &mut scratch);

    let mut bent = LineRenderer::default();
    bent.set_points(vec![
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 4.0, 0.0],
        [6.0, 4.0, 0.0],
    ]);
    bent.set_subdivision(LineSubdivision::Adaptive {
        max_angle_deg: 8.0,
        max_screen_error_px: 1.0,
        max_depth: 5,
    });
    assert!(!bent.is_static_cacheable());
    bent.set_cross_section(LineCrossSection::Tube { sides: 6 });
    let b_stats = tessellate_line_renderer(&bent, Mat4::IDENTITY, &view, &mut scratch);
    assert!(b_stats.vertex_count > s_stats.vertex_count * 4);

    // Zero steady-state heap allocation on repeated adaptive Tube tessellation.
    let cap_before = scratch.total_capacity_elements();
    let _ = tessellate_line_renderer(&bent, Mat4::IDENTITY, &view, &mut scratch);
    assert_eq!(scratch.total_capacity_elements(), cap_before);
}
