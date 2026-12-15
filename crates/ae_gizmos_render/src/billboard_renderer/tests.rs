// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Unit Tests for Viewport 3D Billboard Subsystem
//!
//! Validates vertex memory alignment, uniform byte layout, layer mapping,
//! and coordinate invariants.

use super::collector::{BillboardCollectScratch, populate_billboard_vertices};
use super::pipeline::billboard_vertex_layout;
use ae_gizmos::{BillboardIconType, BillboardUniform, BillboardVertex};
use cgmath::Matrix4;

#[test]
fn test_billboard_vertex_layout() {
    assert_eq!(
        std::mem::size_of::<BillboardVertex>(),
        (3 + 2 + 2 + 1 + 4 + 4 + 4) * 4
    );
    let layout = billboard_vertex_layout();
    assert_eq!(
        layout.array_stride,
        std::mem::size_of::<BillboardVertex>() as u64
    );
}

#[test]
fn test_billboard_uniform_size() {
    // 16 floats (mat4x4) + 2 floats (viewport) + 1 float (icon_size) + 1 float (pad) = 20 floats = 80 bytes
    assert_eq!(std::mem::size_of::<BillboardUniform>(), 80);
    assert_eq!(std::mem::size_of::<BillboardUniform>() % 16, 0);
}

#[test]
fn test_billboard_icon_type_layer_mappings() {
    assert_eq!(BillboardIconType::Light.layer_index(), 8.0);
    assert_eq!(BillboardIconType::Camera.layer_index(), 9.0);
    assert_eq!(BillboardIconType::AudioSource.layer_index(), 15.0);
}

#[test]
fn test_billboard_default_tints() {
    let light_tint = BillboardIconType::Light.default_tint();
    assert!(light_tint[0] > 0.5); // Yellow/warm
    assert_eq!(light_tint[3], 1.0);

    let audio_tint = BillboardIconType::AudioSource.default_tint();
    assert!(audio_tint[2] > 0.5); // Blue/cyan
    assert_eq!(audio_tint[3], 1.0);
}

#[test]
fn test_populate_billboard_vertices_reuses_capacity_and_tracks_state() {
    let mut world = ae_ecs::World::new();
    let mut collect_scratch = BillboardCollectScratch::default();
    let mut scratch = Vec::with_capacity(12);

    // Empty world yields zero vertices and deterministic empty hash
    let (empty_len, empty_hash) =
        populate_billboard_vertices(&world, &[], None, &mut collect_scratch, &mut scratch);
    assert_eq!(empty_len, 0);
    assert!(scratch.is_empty());

    // Plain geometry entities without billboard markers must not emit billboards
    for i in 0..64 {
        world.spawn((
            ae_plugin_api::Position::new(i as f32, 0.0, 0.0),
            ae_plugin_api::Shape::Cube,
        ));
    }

    let light = world.spawn((
        ae_plugin_api::Position::new(1.0, 2.0, 3.0),
        ae_light::Light::default(),
    ));
    let hidden_audio = world.spawn((
        ae_plugin_api::Position::new(4.0, 5.0, 6.0),
        ae_audio::AudioSource::default(),
        ae_plugin_api::Hidden,
    ));

    let (len_a, hash_a) =
        populate_billboard_vertices(&world, &[], None, &mut collect_scratch, &mut scratch);
    assert_eq!(len_a, 6);
    assert_ne!(hash_a, empty_hash);
    let ptr_after_first = scratch.as_ptr();
    let cap_after_first = scratch.capacity();

    // Repeated static call yields identical hash and reuses buffer without reallocating
    let (len_b, hash_b) =
        populate_billboard_vertices(&world, &[], None, &mut collect_scratch, &mut scratch);
    assert_eq!((len_b, hash_b), (len_a, hash_a));
    assert_eq!(scratch.as_ptr(), ptr_after_first);
    assert_eq!(scratch.capacity(), cap_after_first);

    // Selecting hidden audio source makes it visible (+6 vertices = 12) and alters signature
    let (len_sel, hash_sel) = populate_billboard_vertices(
        &world,
        &[hidden_audio],
        None,
        &mut collect_scratch,
        &mut scratch,
    );
    assert_eq!(len_sel, 12);
    assert_ne!(hash_sel, hash_a);

    // Hovering light alters tint signature without changing vertex count
    let (len_hov, hash_hov) =
        populate_billboard_vertices(&world, &[], Some(light), &mut collect_scratch, &mut scratch);
    assert_eq!(len_hov, 6);
    assert_ne!(hash_hov, hash_a);
}

#[test]
fn test_populate_billboard_vertices_deduplicates_priority_and_respects_order() {
    let mut world = ae_ecs::World::new();
    let mut collect_scratch = BillboardCollectScratch::default();
    let mut scratch = Vec::with_capacity(24);

    // Entity with all three markers must emit only Light (highest priority)
    world.spawn((
        ae_plugin_api::Position::new(1.0, 0.0, 0.0),
        ae_light::Light::default(),
        ae_audio::AudioSource::default(),
        ae_audio::AudioListener,
    ));
    // Entity with AudioSource + AudioListener must emit only AudioSource
    world.spawn((
        ae_plugin_api::Position::new(2.0, 0.0, 0.0),
        ae_audio::AudioSource::default(),
        ae_audio::AudioListener,
    ));
    // Entity with only AudioListener must emit Camera icon
    world.spawn((
        ae_plugin_api::Position::new(3.0, 0.0, 0.0),
        ae_audio::AudioListener,
    ));

    let (len, _) =
        populate_billboard_vertices(&world, &[], None, &mut collect_scratch, &mut scratch);
    assert_eq!(len, 18);
    assert_eq!(scratch[0].layer, BillboardIconType::Light.layer_index());
    assert_eq!(
        scratch[6].layer,
        BillboardIconType::AudioSource.layer_index()
    );
    assert_eq!(scratch[12].layer, BillboardIconType::Camera.layer_index());
}

#[test]
fn test_populate_billboard_vertices_uses_global_transform_and_rejects_non_finite() {
    let mut world = ae_ecs::World::new();
    let mut collect_scratch = BillboardCollectScratch::default();
    let mut scratch = Vec::new();

    world.spawn((
        ae_plugin_api::Position::new(1.0, 2.0, 3.0),
        ae_plugin_api::GlobalTransform(Matrix4::from_translation(cgmath::Vector3::new(
            10.0, 20.0, 30.0,
        ))),
        ae_light::Light::default(),
    ));
    // Negative fault-injection cases: NaN/Infinity Position and NaN GlobalTransform
    world.spawn((
        ae_plugin_api::Position::new(f32::NAN, 0.0, 0.0),
        ae_light::Light::default(),
    ));
    world.spawn((
        ae_plugin_api::Position::new(0.0, f32::INFINITY, 0.0),
        ae_audio::AudioSource::default(),
    ));
    world.spawn((
        ae_plugin_api::Position::new(0.0, 0.0, 0.0),
        ae_plugin_api::GlobalTransform(Matrix4::from_translation(cgmath::Vector3::new(
            0.0,
            0.0,
            f32::NEG_INFINITY,
        ))),
        ae_audio::AudioListener,
    ));

    let (len, _) =
        populate_billboard_vertices(&world, &[], None, &mut collect_scratch, &mut scratch);
    assert_eq!(len, 6);
    assert_eq!(scratch[0].world_pos, [10.0, 20.0, 30.0]);
    assert!(
        scratch
            .iter()
            .all(|v| v.world_pos.iter().all(|c| c.is_finite()))
    );
}

#[test]
fn test_populate_billboard_vertices_large_selection_and_non_icon_isolation() {
    let mut world = ae_ecs::World::new();
    let mut collect_scratch = BillboardCollectScratch::default();
    let mut scratch = Vec::with_capacity(12);
    let mut selected = Vec::with_capacity(24);

    for i in 0..1000 {
        let cube = world.spawn((
            ae_plugin_api::Position::new(i as f32, 0.0, 0.0),
            ae_plugin_api::Shape::Cube,
        ));
        if i < 20 {
            selected.push(cube);
        }
    }

    let hidden_audio = world.spawn((
        ae_plugin_api::Position::new(5.0, 6.0, 7.0),
        ae_audio::AudioSource::default(),
        ae_plugin_api::Hidden,
    ));
    selected.push(hidden_audio);

    let (len, hash_first) =
        populate_billboard_vertices(&world, &selected, None, &mut collect_scratch, &mut scratch);
    assert_eq!(len, 6);
    assert_eq!(scratch[0].border_color, [1.0, 0.85, 0.20, 1.0]);

    let (len_second, hash_second) =
        populate_billboard_vertices(&world, &selected, None, &mut collect_scratch, &mut scratch);
    assert_eq!((len_second, hash_second), (len, hash_first));
}
