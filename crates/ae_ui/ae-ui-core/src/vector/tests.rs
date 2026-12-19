// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use ae_plugin_api::{UiVectorCanvas, UiVectorPathCmd, UiVectorShape};

use super::{
    UiSubpath, UiVectorMesh, UiVectorParseError, expand_subpath_stroke, flatten_vector_commands,
    parse_svg_path, tessellate_vector_canvas, tessellate_vector_canvas_checked,
    triangulate_closed_subpath,
};

fn triangle_area(tri: [[f32; 2]; 3]) -> f32 {
    let [a, b, c] = tri;
    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * 0.5
}

#[test]
fn ear_clipping_triangulates_concave_l_shape_with_exact_area() {
    // L-shape: 40x40 minus top-right 20x20 => exact area = 1600 - 400 = 1200.
    let l_shape = vec![
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 20.0],
        [20.0, 20.0],
        [20.0, 40.0],
        [0.0, 40.0],
    ];
    let mut mesh = super::UiVectorMesh::default();
    triangulate_closed_subpath(&l_shape, [1.0; 4], &mut mesh);
    assert_eq!(mesh.triangles.len(), 4);
    let total_area: f32 = mesh
        .triangles
        .iter()
        .map(|t| triangle_area(t.positions))
        .sum();
    assert!((total_area - 1200.0).abs() <= 1e-3, "got {total_area}");
}

#[test]
fn cubic_bezier_flattening_subdivides_within_tolerance_and_handles_svg_paths() {
    let cmds = parse_svg_path("M 0,0 C 0,40 40,40 40,0 L 40,-10 H 0 V 0 Z").expect("valid svg");
    assert_eq!(cmds.len(), 6);
    let subpaths = flatten_vector_commands(&cmds, 0.5);
    assert_eq!(subpaths.len(), 1);
    assert!(subpaths[0].closed);
    assert!(subpaths[0].points.len() >= 8);

    let canvas = UiVectorCanvas {
        shapes: vec![UiVectorShape {
            commands: vec![
                UiVectorPathCmd::MoveTo([0.0, 0.0]),
                UiVectorPathCmd::QuadTo {
                    ctrl: [20.0, 30.0],
                    to: [40.0, 0.0],
                },
                UiVectorPathCmd::Close,
            ],
            fill_color: Some([1.0, 0.0, 0.0, 1.0]),
            stroke_color: Some([0.0, 1.0, 0.0, 1.0]),
            stroke_width: 2.0,
        }],
        svg_path: Some("M 0 0 L 10 0 10 10 0 10 z".to_string()),
        svg_fill: Some([0.0, 0.0, 1.0, 1.0]),
        svg_stroke: None,
        svg_stroke_width: 0.0,
        tolerance_px: 0.5,
    };
    let mesh = tessellate_vector_canvas(&canvas);
    assert!(mesh.triangles.len() >= 10);
}

#[test]
fn svg_parser_and_flattener_reject_invalid_commands_missing_coords_and_nan() {
    assert_eq!(
        parse_svg_path("M 0 0 A 1 1 0 0 1 10 10"),
        Err(UiVectorParseError::UnsupportedCommand('A'))
    );
    assert!(matches!(
        parse_svg_path("M 10"),
        Err(UiVectorParseError::MissingCoordinate { .. })
    ));
    assert!(matches!(
        parse_svg_path("L 1e 4"),
        Err(UiVectorParseError::InvalidNumber { .. })
    ));
    // Compact SVG floats tokenize "1.2.3" as (1.2, 0.3), leaving trailing "4" incomplete.
    assert!(matches!(
        parse_svg_path("L 1.2.3 4"),
        Err(UiVectorParseError::MissingCoordinate { .. })
    ));
    let nan_subpaths = flatten_vector_commands(
        &[
            UiVectorPathCmd::MoveTo([f32::NAN, 0.0]),
            UiVectorPathCmd::LineTo([f32::INFINITY, 10.0]),
            UiVectorPathCmd::Close,
        ],
        -5.0,
    );
    assert!(nan_subpaths.is_empty());
}

#[test]
fn ear_clipping_handles_collinear_vertices_reversal_stroke_and_checked_svg_error() {
    // Concave L-shape with collinear midpoints along top and left edges (exact area = 1200.0).
    let pts = [
        [0.0, 0.0],
        [20.0, 0.0],
        [40.0, 0.0],
        [40.0, 20.0],
        [20.0, 20.0],
        [20.0, 40.0],
        [0.0, 40.0],
        [0.0, 20.0],
    ];
    let mut mesh = UiVectorMesh::default();
    triangulate_closed_subpath(&pts, [1.0, 1.0, 1.0, 1.0], &mut mesh);
    let area: f32 = mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.positions;
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * 0.5
        })
        .sum();
    assert!((area - 1200.0).abs() <= 1e-3, "unexpected area {area}");

    // 180-degree reversal must emit split segment quads with non-twisted positive area.
    let reversal = UiSubpath {
        points: vec![[0.0, 0.0], [20.0, 0.0], [0.0, 0.0]],
        closed: false,
    };
    let mut stroke_mesh = UiVectorMesh::default();
    expand_subpath_stroke(&reversal, 4.0, [1.0, 0.0, 0.0, 1.0], &mut stroke_mesh);
    assert_eq!(stroke_mesh.triangles.len(), 4);
    for tri in &stroke_mesh.triangles {
        let [a, b, c] = tri.positions;
        let tri_area = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * 0.5;
        assert!(tri_area > 1.0, "degenerate or twisted triangle: {tri_area}");
    }

    let (bad_mesh, err) = tessellate_vector_canvas_checked(&UiVectorCanvas {
        svg_path: Some("M 0 0 Q 10 10".to_string()),
        ..Default::default()
    });
    assert!(bad_mesh.triangles.is_empty());
    assert!(matches!(
        err,
        Some(UiVectorParseError::MissingCoordinate { .. })
    ));
}
