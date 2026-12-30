// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::apply::{apply_line_commands, populate_line_read_cache};
use ae_2d::{Collider2D, ColliderShape2D};
use ae_ecs::World;
use ae_plugin_api::LineRenderer;
use ae_scripting::{LineReadCache, LineScriptCommand};

#[test]
fn test_apply_line_commands_updates_ecs_cache_and_bakes_collider_2d() {
    let mut world = World::new();
    let src = world.spawn((LineRenderer::default(),));
    let dst = world.spawn((LineRenderer::default(),));
    let src_bits = src.to_bits().get();
    let dst_bits = dst.to_bits().get();

    let cmds = vec![
        LineScriptCommand::SetPoints2D {
            entity_bits: src_bits,
            points: vec![[0.0, 0.0], [2.0, 0.0], [2.0, 3.0]],
            z: 0.5,
        },
        LineScriptCommand::SetPoint {
            entity_bits: src_bits,
            index: 1,
            point: [4.0, 0.0, 0.5],
        },
        // Out-of-bounds SetPoint must not increment applied count.
        LineScriptCommand::SetPoint {
            entity_bits: src_bits,
            index: 99,
            point: [0.0, 0.0, 0.0],
        },
        LineScriptCommand::SetWidthMultiplier {
            entity_bits: src_bits,
            width: 0.8,
        },
        LineScriptCommand::SetClosedLoop {
            entity_bits: src_bits,
            closed: true,
        },
        LineScriptCommand::SetSorting {
            entity_bits: src_bits,
            sorting_layer: Some(2),
            order_in_layer: Some(-3),
        },
        LineScriptCommand::BakeToCollider2D {
            entity_bits: src_bits,
            tolerance: 0.0,
        },
        LineScriptCommand::BakeToModel {
            entity_bits: src_bits,
            target_entity_bits: dst_bits,
        },
    ];

    let mut pending = Vec::new();
    assert_eq!(apply_line_commands(&mut world, cmds, &mut pending), 7);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].source_entity, src);
    assert_eq!(pending[0].target_entity, dst);

    let line = world.get_cloned::<LineRenderer>(src).expect("line exists");
    assert_eq!(line.points.len(), 3);
    assert_eq!(line.points[1], [4.0, 0.0, 0.5]);
    assert!((line.width_multiplier - 0.8).abs() < 1e-6);
    assert!(line.closed_loop);
    assert_eq!(line.sorting_layer, 2);
    assert_eq!(line.order_in_layer, -3);

    let col = world
        .get_cloned::<Collider2D>(src)
        .expect("collider baked onto entity");
    match col.shape {
        ColliderShape2D::Polyline {
            vertices,
            closed,
            edge_radius,
        } => {
            assert_eq!(vertices.len(), 3);
            assert!(closed);
            assert_eq!(edge_radius, 0.0);
        }
        other => panic!("expected Polyline, got {other:?}"),
    }

    let mut cache = LineReadCache::new();
    populate_line_read_cache(&world, &mut cache);
    assert_eq!(cache.snapshot(src_bits).map(|s| s.point_count), Some(3));
}
