// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use ae_plugin_api::{ColliderShape2D, CompoundPart2D};
use glam::Vec2;
use rapier2d::prelude::*;

use crate::geometry::shapes::{ShapeBuildError2D, ShapeScaleCache2D, build_rapier_shape};
use crate::world::Physics2DWorld;

#[test]
fn test_concave_l_polygon_vhacd_preserves_open_pocket() {
    // L-shaped concave polygon: lower horizontal arm [0..4, 0..1], left vertical tower [0..1, 0..4].
    let l_shape = ColliderShape2D::Polygon {
        points: vec![
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 1.0],
            [1.0, 1.0],
            [1.0, 4.0],
            [0.0, 4.0],
        ],
        edge_radius: 0.0,
    };

    let shared = build_rapier_shape(&l_shape, Vec2::ONE).expect("L polygon VHACD must succeed");
    assert!(
        shared.as_compound().is_some(),
        "concave polygon must decompose into convex parts"
    );

    let mut world = Physics2DWorld::new(Vec2::new(0.0, -9.81));
    let ground = world
        .rigid_body_set
        .insert(RigidBodyBuilder::fixed().build());
    world.collider_set.insert_with_parent(
        ColliderBuilder::new(shared).build(),
        ground,
        &mut world.rigid_body_set,
    );

    // Drop a ball into the concave pocket at (2.5, 3.0): if convex-hull wrapped, it would get
    // stuck high on the diagonal chamfer (~y=2.5); real VHACD lets it land cleanly on the shelf y=1.0!
    let ball = world.rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(2.5, 3.0))
            .build(),
    );
    world.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.25).build(),
        ball,
        &mut world.rigid_body_set,
    );

    for _ in 0..90 {
        world.step(1.0 / 60.0);
    }
    let pos = world.rigid_body_set.get(ball).expect("ball").translation();
    assert!(
        pos.y > 1.15 && pos.y < 1.45,
        "ball should fall inside concave L pocket and rest on shelf y=1.0 (+r=0.25); y={}",
        pos.y
    );
}

#[test]
fn test_uniform_edge_radius_and_nested_compound_flattening() {
    let circle = build_rapier_shape(
        &ColliderShape2D::Circle {
            radius: 0.5,
            edge_radius: 0.25,
        },
        Vec2::ONE,
    )
    .expect("circle with edge_radius");
    assert!((circle.as_ball().expect("ball").radius - 0.75).abs() < 1e-6);

    let rounded_seg = build_rapier_shape(
        &ColliderShape2D::Segment {
            a: [0.0, 0.0],
            b: [2.0, 0.0],
            edge_radius: 0.1,
        },
        Vec2::ONE,
    )
    .expect("segment with edge_radius");
    assert!(
        rounded_seg.as_capsule().is_some(),
        "segment with edge_radius > 0 must compile to a smooth capsule"
    );

    // Nested Compound + Polyline must flatten safely without panicking on CompositeShape nesting!
    let nested = ColliderShape2D::Compound {
        parts: vec![
            CompoundPart2D {
                position: [1.0, 0.0],
                rotation_rad: 0.0,
                shape: ColliderShape2D::Compound {
                    parts: vec![CompoundPart2D {
                        position: [0.0, 1.0],
                        rotation_rad: 0.0,
                        shape: ColliderShape2D::Circle {
                            radius: 0.3,
                            edge_radius: 0.0,
                        },
                    }],
                },
            },
            CompoundPart2D {
                position: [0.0, 0.0],
                rotation_rad: 0.0,
                shape: ColliderShape2D::Polyline {
                    vertices: vec![[0.0, 0.0], [1.0, 0.0], [2.0, 1.0]],
                    closed: false,
                    edge_radius: 0.0,
                },
            },
        ],
    };
    let built = build_rapier_shape(&nested, Vec2::ONE).expect("flattened compound must succeed");
    assert_eq!(built.as_compound().expect("compound").shapes().len(), 3);
}

#[test]
fn test_negative_scale_winding_scale_cache_and_degenerate_rejections() {
    // Odd reflection (scale.x = -1.0) flips polygon winding safely back to CCW.
    let tri = ColliderShape2D::Triangle {
        a: [0.0, 0.0],
        b: [2.0, 0.0],
        c: [0.0, 2.0],
        edge_radius: 0.0,
    };
    let mirrored = build_rapier_shape(&tri, Vec2::new(-1.0, 1.0)).expect("mirrored triangle");
    assert!(mirrored.as_triangle().is_some());

    // Scale cache detects changes deterministically.
    let mut cache = ShapeScaleCache2D::default();
    assert!(cache.check_and_update(10, Vec2::ONE));
    assert!(!cache.check_and_update(10, Vec2::ONE));
    assert!(cache.check_and_update(10, Vec2::new(-1.0, 1.0)));

    // Negative / malformed inputs must cleanly fail without panicking.
    assert_eq!(
        build_rapier_shape(
            &ColliderShape2D::Circle {
                radius: 1.0,
                edge_radius: -0.1,
            },
            Vec2::ONE
        )
        .unwrap_err(),
        ShapeBuildError2D::InvalidEdgeRadius
    );
    assert_eq!(
        build_rapier_shape(
            &ColliderShape2D::Cuboid {
                half_extents: [f32::NAN, 1.0],
                edge_radius: 0.0,
            },
            Vec2::ONE
        )
        .unwrap_err(),
        ShapeBuildError2D::NonFiniteFloat
    );
    assert_eq!(
        build_rapier_shape(
            &ColliderShape2D::Polygon {
                points: vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]],
                edge_radius: 0.0,
            },
            Vec2::ONE
        )
        .unwrap_err(),
        ShapeBuildError2D::DegeneratePolygon
    );
    assert_eq!(
        build_rapier_shape(&ColliderShape2D::Compound { parts: Vec::new() }, Vec2::ONE)
            .unwrap_err(),
        ShapeBuildError2D::EmptyCompound
    );
}
