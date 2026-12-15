// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for `DebugRenderer` collider filtering, cache signatures, and dynamic script line merging.

use super::renderer::{
    compute_debug_signature, merge_debug_vertex_slices, populate_debug_vertices,
};
use ae_gizmos::DebugLineVertex;
use std::collections::HashMap;

#[test]
fn test_selected_only_vs_show_all_and_hidden_filtering() {
    let mut world = ae_ecs::World::new();
    let selected = world.spawn((
        ae_plugin_api::Position::default(),
        ae_plugin_api::Collider::default(),
    ));
    let _unselected = world.spawn((
        ae_plugin_api::Position::new(5.0, 0.0, 0.0),
        ae_plugin_api::Collider::default(),
    ));
    let hidden = world.spawn((
        ae_plugin_api::Position::new(10.0, 0.0, 0.0),
        ae_plugin_api::Collider::default(),
        ae_plugin_api::Hidden,
    ));

    let mut cache = HashMap::new();
    let mut verts = Vec::new();

    // No selection + show_all=false must emit zero vertices
    populate_debug_vertices(&world, None, &[], false, &mut cache, &mut verts);
    assert!(verts.is_empty());

    // Default mode draws strictly selected entities (1 box = 24 vertices)
    populate_debug_vertices(&world, None, &[selected], false, &mut cache, &mut verts);
    assert_eq!(verts.len(), 24);

    // show_all=true draws visible colliders (selected + unselected = 48), skips hidden unselected
    populate_debug_vertices(&world, None, &[selected], true, &mut cache, &mut verts);
    assert_eq!(verts.len(), 48);

    // Selecting a Hidden entity still visualizes its collider wireframe
    populate_debug_vertices(&world, None, &[hidden], false, &mut cache, &mut verts);
    assert_eq!(verts.len(), 24);
}

#[test]
fn test_signature_tracks_selection_toggle_and_transform_changes() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_plugin_api::Position::default(),
        ae_plugin_api::Collider::default(),
    ));

    let sig_a = compute_debug_signature(&world, None, &[entity], false);
    let sig_b = compute_debug_signature(&world, None, &[entity], false);
    assert_eq!(sig_a, sig_b);

    let sig_all = compute_debug_signature(&world, None, &[entity], true);
    assert_ne!(sig_a, sig_all);

    let sig_empty = compute_debug_signature(&world, None, &[], false);
    assert_ne!(sig_a, sig_empty);

    let mut pos = world
        .get_copied::<ae_plugin_api::Position>(entity)
        .expect("position");
    pos.x = 3.5;
    world.insert_one(entity, pos).expect("insert pos");
    let sig_moved = compute_debug_signature(&world, None, &[entity], false);
    assert_ne!(sig_a, sig_moved);
}

#[test]
fn test_merge_debug_vertex_slices_handles_colliders_and_odd_script_vertex_trim() {
    let mut out = Vec::new();
    let collider_v = DebugLineVertex {
        position: [0.0, 0.0, 0.0],
        color: [0.0, 1.0, 0.0],
    };
    let script_v = DebugLineVertex {
        position: [1.0, 2.0, 3.0],
        color: [1.0, 0.0, 0.0],
    };

    // 3 script vertices (odd) -> safely trims to 2 vertices; Play mode skips static colliders.
    merge_debug_vertex_slices(&mut out, &[collider_v, collider_v], false, &[script_v; 3]);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].position, [1.0, 2.0, 3.0]);

    // Edit mode combines cached colliders + valid script line pairs.
    merge_debug_vertex_slices(&mut out, &[collider_v, collider_v], true, &[script_v; 2]);
    assert_eq!(out.len(), 4);
}
