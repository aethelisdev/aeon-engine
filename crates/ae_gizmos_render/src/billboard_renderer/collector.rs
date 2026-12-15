// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Isolated ECS Billboard Vertex Collector
//!
//! Queries only marker-bearing archetypes (`Light`, `AudioSource`, `AudioListener`) instead of
//! scanning all positioned scene entities, preserving priority deduplication and zero-allocation
//! scratch buffer reuse.

use ae_ecs::Entity;
use ae_gizmos::{BillboardIconType, BillboardVertex};
use std::collections::HashSet;

const SELECTION_HASH_THRESHOLD: usize = 16;

const BILLBOARD_QUAD_CORNERS: [([f32; 2], [f32; 2]); 6] = [
    ([-1.0, -1.0], [0.0, 0.0]),
    ([1.0, -1.0], [1.0, 0.0]),
    ([1.0, 1.0], [1.0, 1.0]),
    ([-1.0, -1.0], [0.0, 0.0]),
    ([1.0, 1.0], [1.0, 1.0]),
    ([-1.0, 1.0], [0.0, 1.0]),
];

/// Scratch-backed lookup adapter keeping small selection checks linear and large selections `O(1)`.
enum SelectionLookup<'a> {
    Slice(&'a [Entity]),
    Set(&'a HashSet<Entity>),
}

impl<'a> SelectionLookup<'a> {
    fn from_slice(selected_entities: &'a [Entity], scratch: &'a mut HashSet<Entity>) -> Self {
        if selected_entities.len() <= SELECTION_HASH_THRESHOLD {
            return Self::Slice(selected_entities);
        }
        scratch.clear();
        scratch.extend(selected_entities.iter().copied());
        Self::Set(scratch)
    }

    #[inline]
    fn contains(&self, entity: Entity) -> bool {
        match self {
            Self::Slice(slice) => slice.contains(&entity),
            Self::Set(set) => set.contains(&entity),
        }
    }
}

/// Reusable scratch storage shared across billboard collection passes to avoid per-frame allocations.
#[derive(Default)]
pub(super) struct BillboardCollectScratch {
    /// Retained hash set used when active selection exceeds linear scan threshold.
    selected_set: HashSet<Entity>,
}

/// Populates camera-facing billboard quad vertices for icon-bearing ECS archetypes and computes a
/// deterministic FNV-1a `(vertex_count, byte_hash)` signature for GPU upload deduplication.
///
/// Only archetypes matching [`ae_light::Light`], [`ae_audio::AudioSource`], or
/// [`ae_audio::AudioListener`] are queried, skipping unrelated geometry entities while preserving
/// strict icon priority (`Light > AudioSource > AudioListener`) and rejecting non-finite positions.
pub(super) fn populate_billboard_vertices(
    world: &ae_ecs::World,
    selected_entities: &[Entity],
    hovered_entity: Option<Entity>,
    scratch: &mut BillboardCollectScratch,
    out_vertices: &mut Vec<BillboardVertex>,
) -> (usize, u64) {
    out_vertices.clear();
    let selection = SelectionLookup::from_slice(selected_entities, &mut scratch.selected_set);

    collect_icon_archetype::<ae_light::Light>(
        world,
        BillboardIconType::Light,
        |_, _| false,
        &selection,
        hovered_entity,
        out_vertices,
    );
    collect_icon_archetype::<ae_audio::AudioSource>(
        world,
        BillboardIconType::AudioSource,
        |w, ent| w.has::<ae_light::Light>(ent),
        &selection,
        hovered_entity,
        out_vertices,
    );
    collect_icon_archetype::<ae_audio::AudioListener>(
        world,
        BillboardIconType::Camera,
        |w, ent| w.has::<ae_light::Light>(ent) || w.has::<ae_audio::AudioSource>(ent),
        &selection,
        hovered_entity,
        out_vertices,
    );

    (out_vertices.len(), fnv1a_vertex_hash(out_vertices))
}

fn collect_icon_archetype<C: ae_ecs::Component>(
    world: &ae_ecs::World,
    icon_type: BillboardIconType,
    has_higher_priority: impl Fn(&ae_ecs::World, Entity) -> bool,
    selection: &SelectionLookup<'_>,
    hovered_entity: Option<Entity>,
    out_vertices: &mut Vec<BillboardVertex>,
) {
    for (ent, pos, global_transform, hidden, _marker) in world
        .query::<(
            Entity,
            &ae_plugin_api::Position,
            Option<&ae_plugin_api::GlobalTransform>,
            Option<&ae_plugin_api::Hidden>,
            &C,
        )>()
        .iter()
    {
        if has_higher_priority(world, ent) {
            continue;
        }
        let is_selected = selection.contains(ent);
        if hidden.is_some() && !is_selected {
            continue;
        }
        let Some(world_pos) = resolve_billboard_world_pos(pos, global_transform) else {
            continue;
        };
        let is_hover = hovered_entity == Some(ent);
        emit_billboard_quad(out_vertices, world_pos, icon_type, is_selected, is_hover);
    }
}

#[inline]
fn resolve_billboard_world_pos(
    pos: &ae_plugin_api::Position,
    global_transform: Option<&ae_plugin_api::GlobalTransform>,
) -> Option<[f32; 3]> {
    let coords = match global_transform {
        Some(gt) => [gt.0.w.x, gt.0.w.y, gt.0.w.z],
        None => [pos.x, pos.y, pos.z],
    };
    (coords[0].is_finite() && coords[1].is_finite() && coords[2].is_finite()).then_some(coords)
}

#[inline]
fn resolve_billboard_colors(
    icon_type: BillboardIconType,
    is_selected: bool,
    is_hover: bool,
) -> ([f32; 4], [f32; 4], [f32; 4]) {
    if is_selected {
        (
            [0.70, 0.45, 0.08, 0.90],
            [1.0, 0.85, 0.20, 1.0],
            [1.0, 1.0, 1.0, 1.0],
        )
    } else if is_hover {
        (
            [0.25, 0.28, 0.38, 0.90],
            [0.0, 0.85, 1.0, 0.90],
            [0.0, 0.95, 1.0, 1.0],
        )
    } else {
        (
            [0.08, 0.09, 0.13, 0.85],
            [0.30, 0.35, 0.48, 0.70],
            icon_type.default_tint(),
        )
    }
}

fn emit_billboard_quad(
    out_vertices: &mut Vec<BillboardVertex>,
    world_pos: [f32; 3],
    icon_type: BillboardIconType,
    is_selected: bool,
    is_hover: bool,
) {
    let (bg_color, border_color, icon_tint) =
        resolve_billboard_colors(icon_type, is_selected, is_hover);
    let layer = icon_type.layer_index();

    for &(quad_offset, uv) in &BILLBOARD_QUAD_CORNERS {
        out_vertices.push(BillboardVertex {
            world_pos,
            quad_offset,
            uv,
            layer,
            bg_color,
            border_color,
            icon_tint,
        });
    }
}

#[inline]
fn fnv1a_vertex_hash(vertices: &[BillboardVertex]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for &byte in bytemuck::cast_slice::<BillboardVertex, u8>(vertices) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash
}
