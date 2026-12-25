// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure headless UI Outliner model, component-driven kind detection, cycle-safe DFS hierarchy
//! traversal, and search filtering for the Aeon UI Designer.

use crate::state::UiDesignerState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Name, Parent, UiButton, UiCheckbox, UiElement, UiImage, UiPanel, UiProgressBar, UiSlider,
    UiText, UiTextInput,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_OUTLINER_DEPTH: usize = 64;

/// Component-driven summary row projected for one [`UiElement`] inside the UI Outliner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiOutlinerRow {
    /// Owning ECS entity handle.
    pub entity: Entity,
    /// Display name from [`Name`] or deterministic entity-ID fallback.
    pub name: String,
    /// Static kind label derived from attached UI components (zero name heuristics).
    pub kind_label: &'static str,
    /// Hierarchy indentation depth (`0` for root UI elements).
    pub depth: usize,
    /// Canvas stacking order (`UiElement::z_index`).
    pub z_index: i32,
    /// Current visibility flag (`UiElement::visible`).
    pub visible: bool,
    /// Whether interaction/dragging is locked in [`UiDesignerState::locked_entities`].
    pub locked: bool,
    /// Whether this element owns at least one child [`UiElement`].
    pub has_children: bool,
}

/// Derives a static UI element kind label purely from attached ECS components.
///
/// Never inspects entity names (`Rule 10`).
#[must_use]
pub fn detect_ui_element_kind(world: &World, entity: Entity) -> &'static str {
    if world.has::<UiButton>(entity) {
        "Button"
    } else if world.has::<UiTextInput>(entity) {
        "Input"
    } else if world.has::<UiSlider>(entity) {
        "Slider"
    } else if world.has::<UiCheckbox>(entity) {
        "Checkbox"
    } else if world.has::<UiProgressBar>(entity) {
        "Progress"
    } else if world.has::<UiImage>(entity) {
        "Image"
    } else if world.has::<UiText>(entity) {
        "Text"
    } else if world.has::<UiPanel>(entity) {
        "Panel"
    } else {
        "Element"
    }
}

/// Case-insensitive substring filter matching either element name or component kind label.
#[must_use]
pub fn matches_outliner_query(name: &str, kind_label: &str, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    let needle = trimmed.to_ascii_lowercase();
    name.to_ascii_lowercase().contains(&needle) || kind_label.to_ascii_lowercase().contains(&needle)
}

struct OutlinerVisitCtx<'a> {
    world: &'a World,
    locked_entities: &'a BTreeSet<Entity>,
    elements: &'a BTreeMap<u64, (Entity, i32, bool)>,
    children_map: &'a BTreeMap<Option<u64>, Vec<u64>>,
    visited: BTreeSet<u64>,
    rows: Vec<UiOutlinerRow>,
}

/// Collects all [`UiElement`] entities in deterministic, cycle-safe DFS hierarchy order,
/// filtered by `search_query` while keeping matching ancestors intact.
#[must_use]
pub fn collect_ui_outliner_rows_filtered(
    world: &World,
    search_query: &str,
    locked_entities: &BTreeSet<Entity>,
) -> Vec<UiOutlinerRow> {
    let mut elements: BTreeMap<u64, (Entity, i32, bool)> = BTreeMap::new();
    for (ent, elem) in world.query::<(Entity, &UiElement)>().iter() {
        elements.insert(ent.to_bits().get(), (ent, elem.z_index, elem.visible));
    }
    if elements.is_empty() {
        return Vec::new();
    }

    let mut children_map: BTreeMap<Option<u64>, Vec<u64>> = BTreeMap::new();
    for (&bits, &(ent, _, _)) in &elements {
        let parent_key = world
            .get_copied::<Parent>(ent)
            .ok()
            .map(|p| p.0.to_bits().get())
            .filter(|p_bits| *p_bits != bits && elements.contains_key(p_bits));
        children_map.entry(parent_key).or_default().push(bits);
    }
    for kids in children_map.values_mut() {
        kids.sort_by_key(|bits| (elements[bits].1, *bits));
    }

    let mut ctx = OutlinerVisitCtx {
        world,
        locked_entities,
        elements: &elements,
        children_map: &children_map,
        visited: BTreeSet::new(),
        rows: Vec::with_capacity(elements.len()),
    };
    if let Some(roots) = children_map.get(&None) {
        for &root_bits in roots {
            visit_subtree(&mut ctx, root_bits, 0);
        }
    }
    // Recover disconnected cyclic subgraphs deterministically so no entity vanishes silently.
    for &bits in elements.keys() {
        if !ctx.visited.contains(&bits) {
            visit_subtree(&mut ctx, bits, 0);
        }
    }

    filter_rows_with_ancestors(&ctx.rows, search_query)
}

/// Collects all [`UiElement`] entities in deterministic, cycle-safe DFS hierarchy order,
/// filtered by `state.outliner_search` while keeping matching ancestors intact.
#[must_use]
pub fn collect_ui_outliner_rows(world: &World, state: &UiDesignerState) -> Vec<UiOutlinerRow> {
    collect_ui_outliner_rows_filtered(world, &state.outliner_search, &state.locked_entities)
}

fn visit_subtree(ctx: &mut OutlinerVisitCtx<'_>, bits: u64, depth: usize) {
    if depth >= MAX_OUTLINER_DEPTH || !ctx.visited.insert(bits) {
        return;
    }
    let Some(&(entity, z_index, visible)) = ctx.elements.get(&bits) else {
        return;
    };
    let name = ctx
        .world
        .inspect::<Name, _>(entity, |n| n.0.clone())
        .unwrap_or_else(|_| format!("Entity {}", entity.to_bits().get()));
    let kind_label = detect_ui_element_kind(ctx.world, entity);
    let kids = ctx.children_map.get(&Some(bits));
    ctx.rows.push(UiOutlinerRow {
        entity,
        name,
        kind_label,
        depth,
        z_index,
        visible,
        locked: ctx.locked_entities.contains(&entity),
        has_children: kids.is_some_and(|k| !k.is_empty()),
    });
    if let Some(child_list) = kids {
        for &child_bits in child_list {
            visit_subtree(ctx, child_bits, depth + 1);
        }
    }
}

fn filter_rows_with_ancestors(rows: &[UiOutlinerRow], query: &str) -> Vec<UiOutlinerRow> {
    if query.trim().is_empty() {
        return rows.to_vec();
    }
    let mut keep = vec![false; rows.len()];
    let mut ancestors: Vec<usize> = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        while ancestors.len() > row.depth {
            let _ = ancestors.pop();
        }
        if matches_outliner_query(&row.name, row.kind_label, query) {
            keep[idx] = true;
            for &anc_idx in &ancestors {
                keep[anc_idx] = true;
            }
        }
        if ancestors.len() == row.depth {
            ancestors.push(idx);
        }
    }
    rows.iter()
        .enumerate()
        .filter(|&(i, _)| keep[i])
        .map(|(_, row)| row.clone())
        .collect()
}
