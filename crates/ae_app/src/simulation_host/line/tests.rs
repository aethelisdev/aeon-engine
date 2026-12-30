// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::apply::{apply_line_commands, populate_line_read_cache};
use ae_2d::{Collider2D, ColliderShape2D};
use ae_ecs::World;
use ae_plugin_api::LineRenderer;
use ae_scripting::{ExtensionCommandQueue, LineReadCache, LineScriptCommand};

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
    let mut recycle_pool = ExtensionCommandQueue::new();
    assert_eq!(
        apply_line_commands(&mut world, cmds, &mut pending, &mut recycle_pool),
        7
    );
    assert_eq!(recycle_pool.buffer_pool_len::<Vec<[f32; 2]>>(), 1);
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

#[test]
fn test_apply_line_commands_recycles_2d_and_3d_buffers_across_cycles() {
    let mut world = World::new();
    let ent = world.spawn((LineRenderer {
        points: vec![[0.0, 0.0, 0.0]; 4],
        point_attributes: vec![ae_plugin_api::LinePointAttributes::default(); 4],
        ..Default::default()
    },));
    let bits = ent.to_bits().get();
    let mut pending = Vec::new();
    let mut pool = ExtensionCommandQueue::new();

    // First 3D swap hands previous 4-element backing buffer to the pool and clears mismatched attrs.
    let mut first_3d = Vec::with_capacity(8);
    first_3d.extend_from_slice(&[[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    let first_3d_ptr = first_3d.as_ptr();
    assert_eq!(
        apply_line_commands(
            &mut world,
            vec![LineScriptCommand::SetPoints {
                entity_bits: bits,
                points: first_3d,
            }],
            &mut pending,
            &mut pool,
        ),
        1
    );
    assert_eq!(pool.buffer_pool_len::<Vec<[f32; 3]>>(), 1);
    assert!(
        world
            .inspect::<LineRenderer, _>(ent, |l| l.point_attributes.is_empty())
            .expect("line exists")
    );

    // Second 3D swap must reuse the pooled buffer pointer returned from the first call.
    let mut reused_3d = pool.take_buffer::<Vec<[f32; 3]>>();
    let expected_cap = reused_3d.capacity();
    assert!(expected_cap >= 4);
    reused_3d.push([3.0, 1.0, 0.0]);
    let reused_ptr = reused_3d.as_ptr();
    assert_eq!(
        apply_line_commands(
            &mut world,
            vec![LineScriptCommand::SetPoints {
                entity_bits: bits,
                points: reused_3d,
            }],
            &mut pending,
            &mut pool,
        ),
        1
    );
    assert_eq!(pool.buffer_pool_len::<Vec<[f32; 3]>>(), 1);
    let returned_3d = pool.take_buffer::<Vec<[f32; 3]>>();
    assert_eq!(returned_3d.as_ptr(), first_3d_ptr);
    assert_eq!(returned_3d.len(), 0);
    assert_eq!(
        world
            .inspect::<LineRenderer, _>(ent, |l| l.points.as_ptr())
            .expect("line exists"),
        reused_ptr
    );

    // Invalid entity must still recycle its 2D and 3D buffers without leaking or panicking.
    let mut bad_2d = Vec::with_capacity(6);
    bad_2d.extend_from_slice(&[[0.0, 1.0], [2.0, 3.0]]);
    let bad_2d_ptr = bad_2d.as_ptr();
    let mut bad_3d = Vec::with_capacity(5);
    bad_3d.push([9.0, 9.0, 9.0]);
    let bad_3d_ptr = bad_3d.as_ptr();
    assert_eq!(
        apply_line_commands(
            &mut world,
            vec![
                LineScriptCommand::SetPoints2D {
                    entity_bits: 0,
                    points: bad_2d,
                    z: 0.0,
                },
                LineScriptCommand::SetPoints {
                    entity_bits: 0,
                    points: bad_3d,
                },
            ],
            &mut pending,
            &mut pool,
        ),
        0
    );
    let got_2d = pool.take_buffer::<Vec<[f32; 2]>>();
    let got_3d = pool.take_buffer::<Vec<[f32; 3]>>();
    assert_eq!(got_2d.as_ptr(), bad_2d_ptr);
    assert_eq!(got_2d.len(), 0);
    assert_eq!(got_3d.as_ptr(), bad_3d_ptr);
    assert_eq!(got_3d.len(), 0);

    // Negative/boundary: max_retained == 0 must not allocate a pool bucket.
    pool.recycle_buffer(got_2d, 0);
    assert_eq!(pool.buffer_pool_len::<Vec<[f32; 2]>>(), 0);
}
