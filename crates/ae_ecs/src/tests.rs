// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic unit and fault-injection tests for the swappable `ae_ecs` layer.

use crate::{
    ComponentError, Entity, EntityBuilder, EntityCommandBuffer, NoSuchEntity, QueryOneError,
    Without, World,
};

#[derive(Debug, Clone, Copy, PartialEq)]
struct Position(f32, f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Velocity(f32, f32, f32);

#[derive(Debug, Clone, PartialEq)]
struct Label(String);

#[test]
fn test_world_spawn_query_builder_and_mutations() {
    let mut world = World::new();
    let e1 = world.spawn((Position(1.0, 2.0, 3.0), Velocity(4.0, 0.0, -2.0)));

    let mut builder = EntityBuilder::new();
    builder
        .add(Position(10.0, 0.0, 0.0))
        .add(Label("Runner".to_string()));
    assert!(builder.has::<Label>());
    let e2 = world.spawn(builder.build());

    assert_eq!(world.len(), 2);
    assert!(world.contains(e1));
    assert!(world.contains(e2));

    // Mutate via query_mut including ae_ecs::Entity + Option<&Velocity>
    let mut visited_ids = Vec::new();
    for (ent, pos, vel) in world.query_mut::<(Entity, &mut Position, Option<&Velocity>)>() {
        visited_ids.push(ent);
        if let Some(v) = vel {
            pos.0 += v.0;
            pos.1 += v.1;
            pos.2 += v.2;
        }
    }
    assert_eq!(visited_ids.len(), 2);
    assert_eq!(
        world.get_copied::<Position>(e1),
        Ok(Position(5.0, 2.0, 1.0))
    );
    assert_eq!(
        world.get_copied::<Position>(e2),
        Ok(Position(10.0, 0.0, 0.0))
    );

    // Direct exclusive &mut reference mutation without borrow guard wrapper
    world
        .get_mut::<Position>(e2)
        .expect("e2 position mutable ref")
        .1 = 7.0;
    assert_eq!(world.inspect::<Position, f32>(e2, |p| p.1), Ok(7.0));

    // Reconstruct entity bits roundtrip
    let bits = e1.to_bits().get();
    assert_eq!(Entity::from_bits(bits), Some(e1));

    // Command buffer deferred insert/remove/despawn
    let mut cmds = EntityCommandBuffer::new();
    cmds.insert_one(e2, Velocity(1.0, 2.0, 3.0));
    cmds.despawn(e1);
    assert_eq!(cmds.len(), 2);
    cmds.apply(&mut world);
    assert!(cmds.is_empty());

    assert!(!world.contains(e1));
    assert_eq!(
        world.get_copied::<Velocity>(e2),
        Ok(Velocity(1.0, 2.0, 3.0))
    );
}

#[test]
fn test_ecs_rejects_dangling_zero_bits_and_missing_components() {
    let mut world = World::new();
    let live = world.spawn((Position(0.0, 0.0, 0.0),));

    // Negative / fault-injection: zero bits never form a valid entity
    assert_eq!(Entity::from_bits(0), None);

    // Negative: operating on DANGLING entity safely returns NoSuchEntity / Unsatisfied
    assert!(!world.contains(Entity::DANGLING));
    assert_eq!(world.despawn(Entity::DANGLING), Err(NoSuchEntity));
    assert!(matches!(
        world.inspect::<Position, f32>(Entity::DANGLING, |p| p.0),
        Err(ComponentError::NoSuchEntity)
    ));
    assert_eq!(
        world.insert_one(Entity::DANGLING, Position(1.0, 1.0, 1.0)),
        Err(NoSuchEntity)
    );

    // Negative: removing or querying an absent component reports MissingComponent / Unsatisfied
    assert!(matches!(
        world.remove_one::<Velocity>(live),
        Err(ComponentError::MissingComponent(_))
    ));
    assert_eq!(
        world.query_one_mut::<&Velocity>(live),
        Err(QueryOneError::Unsatisfied)
    );
    assert_eq!(
        world.get_mut::<Velocity>(live),
        Err(QueryOneError::Unsatisfied)
    );
    assert_eq!(
        world.query_one_mut::<&Position>(Entity::DANGLING),
        Err(QueryOneError::NoSuchEntity)
    );
}

#[test]
fn test_world_structural_revision_tracks_mutations_and_separates_instances() {
    let mut world_a = World::new();
    let world_b = World::default();
    assert_ne!(world_a.structural_revision(), world_b.structural_revision());

    let rev0 = world_a.structural_revision();
    let e = world_a.spawn((Position(1.0, 2.0, 3.0),));
    let rev1 = world_a.structural_revision();
    assert!(rev1 > rev0);

    // Failed operations against dead/missing components must not bump structural revision.
    assert!(matches!(
        world_a.remove_one::<Velocity>(e),
        Err(ComponentError::MissingComponent(_))
    ));
    assert_eq!(world_a.despawn(Entity::DANGLING), Err(NoSuchEntity));
    assert_eq!(world_a.structural_revision(), rev1);

    assert_eq!(world_a.insert_one(e, Velocity(0.0, 1.0, 0.0)), Ok(()));
    let rev2 = world_a.structural_revision();
    assert!(rev2 > rev1);

    assert_eq!(
        world_a.remove_one::<Velocity>(e),
        Ok(Velocity(0.0, 1.0, 0.0))
    );
    let rev3 = world_a.structural_revision();
    assert!(rev3 > rev2);

    assert_eq!(world_a.despawn(e), Ok(()));
    let rev4 = world_a.structural_revision();
    assert!(rev4 > rev3);

    world_a.clear();
    assert!(world_a.structural_revision() > rev4);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HiddenMarker;

#[test]
fn test_query_batches_parallel_scope_without_filter_and_zero_batch_clamp() {
    let empty_world = World::new();
    let mut visited_empty = 0usize;
    empty_world.query_chunks::<(&Position, Without<HiddenMarker>)>(0, |batch| {
        visited_empty += batch.count();
    });
    assert_eq!(visited_empty, 0);

    let mut world = World::new();
    assert_eq!(
        world
            .spawn_batch((0..500).map(|i| (Position(i as f32, 1.0, 0.0),)))
            .count(),
        500
    );
    assert_eq!(
        world
            .spawn_batch((0..20).map(|_| (Position(999.0, 999.0, 999.0), HiddenMarker)))
            .count(),
        20
    );

    // Negative / clamp guard: batch_size = 0 clamps to 1 without panicking.
    let clamped_batches = world
        .query::<(Entity, &Position, Without<HiddenMarker>)>()
        .iter_batched(0)
        .count();
    assert_eq!(clamped_batches, 500);

    // Parallel Send + Sync batch execution across OS threads via collect_batches_into.
    let mut query = world.query::<(Entity, &Position, Without<HiddenMarker>)>();
    let mut batches = Vec::with_capacity(16);
    query.collect_batches_into(64, &mut batches);
    let cap_before = batches.capacity();

    let per_batch_sums: Vec<(usize, f64)> = std::thread::scope(|scope| {
        let handles: Vec<_> = batches
            .into_iter()
            .map(|batch| {
                scope.spawn(move || {
                    batch.fold((0usize, 0.0f64), |(cnt, sum), (_ent, pos, _)| {
                        (cnt + 1, sum + f64::from(pos.0))
                    })
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("worker must finish"))
            .collect()
    });

    let total_count: usize = per_batch_sums.iter().map(|(c, _)| *c).sum();
    let total_x: f64 = per_batch_sums.iter().map(|(_, s)| *s).sum();
    assert_eq!(total_count, 500);
    // Arithmetic series sum(0..500) = 499 * 500 / 2 = 124_750
    assert!((total_x - 124_750.0).abs() < 1e-6);

    // Scratch capacity reuse on repeat batch collection.
    let mut reuse_vec = Vec::with_capacity(cap_before);
    query.collect_batches_into(64, &mut reuse_vec);
    assert_eq!(reuse_vec.capacity(), cap_before);
}

#[test]
fn test_archetype_chunks_metadata_and_scoped_column_slices() {
    let mut world = World::new();
    let visible_ents: Vec<Entity> = world
        .spawn_batch((0..8).map(|i| (Position(i as f32, 0.0, 0.0),)))
        .collect();
    let hidden_ent = world.spawn((Position(42.0, 0.0, 0.0), HiddenMarker));

    assert_eq!(world.archetype_count(), 3); // Includes built-in empty `()` archetype + 2 populated archetypes
    assert_eq!(world.archetypes().filter(|c| !c.is_empty()).count(), 2);

    let mut visible_chunks = 0usize;
    let mut skipped_hidden_chunks = 0usize;
    for chunk in world.archetypes() {
        if chunk.is_empty() {
            assert!(!chunk.satisfies::<(&Position, Without<HiddenMarker>)>());
            continue;
        }
        if chunk.has::<HiddenMarker>() {
            skipped_hidden_chunks += 1;
            assert!(!chunk.satisfies::<(&Position, Without<HiddenMarker>)>());
            assert_eq!(chunk.len(), 1);
            continue;
        }
        visible_chunks += 1;
        assert!(chunk.satisfies::<(&Position, Without<HiddenMarker>)>());
        assert!(!chunk.is_empty());
        assert_eq!(chunk.entity_ids().len(), visible_ents.len());
        let sum_x = chunk
            .inspect_column::<Position, f32>(|positions| positions.iter().map(|p| p.0).sum())
            .expect("Position column present");
        assert!((sum_x - 28.0).abs() < 1e-6);
        assert!(
            chunk
                .inspect_column::<Velocity, usize>(|s| s.len())
                .is_none()
        );
    }
    assert_eq!(visible_chunks, 1);
    assert_eq!(skipped_hidden_chunks, 1);

    // Emptying an archetype preserves valid chunk metadata (`is_empty() == true`).
    assert_eq!(world.despawn(hidden_ent), Ok(()));
    assert!(
        world
            .archetypes()
            .any(|c| c.has::<HiddenMarker>() && c.is_empty())
    );
}
