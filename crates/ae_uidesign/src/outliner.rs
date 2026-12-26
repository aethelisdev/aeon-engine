// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure headless UI Outliner model, component-driven kind detection, cycle-safe DFS hierarchy
//! traversal, and search filtering for the Aeon UI Designer.

use crate::state::UiDesignerState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Name, Parent, UiActionBar, UiButton, UiCanvas, UiCanvasRenderMode, UiCheckbox, UiColorPicker,
    UiContextMenu, UiDropdown, UiElement, UiImage, UiKeybindWidget, UiPanel, UiProgressBar,
    UiRadialMenu, UiScrollView, UiSlider, UiSpinBox, UiSplitter, UiTable, UiTabs, UiText,
    UiTextInput, UiToast, UiTreeView, UiVirtualJoystick, UiVirtualList,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_OUTLINER_DEPTH: usize = 64;

/// Component-driven summary row projected for one [`UiCanvas`] or [`UiElement`] inside the UI
/// Outliner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiOutlinerRow {
    /// Owning ECS entity handle.
    pub entity: Entity,
    /// Display name from [`Name`] or deterministic entity-ID fallback.
    pub name: String,
    /// Static kind label derived from attached UI components (zero name heuristics).
    pub kind_label: &'static str,
    /// Hierarchy indentation depth (`0` for root UI nodes).
    pub depth: usize,
    /// Canvas stacking order (`UiCanvas::sorting_order` or `UiElement::z_index`).
    pub z_index: i32,
    /// Local visibility flag (`UiElement::visible`, always `true` for [`UiCanvas`] roots).
    pub visible: bool,
    /// Effective visibility after evaluating all ancestor [`UiElement::visible`] flags.
    pub effectively_visible: bool,
    /// `true` when this row represents a [`UiCanvas`] root entity rather than a [`UiElement`].
    pub is_canvas: bool,
    /// `true` when this row is a [`UiCanvas`] configured with [`UiCanvasRenderMode::WorldSpace`].
    pub is_world_space_canvas: bool,
    /// Whether interaction/dragging is locked in [`UiDesignerState::locked_entities`].
    pub locked: bool,
    /// Whether this node owns at least one child node in the UI Outliner.
    pub has_children: bool,
}

/// Derives a static UI node kind label purely from attached ECS components.
///
/// Never inspects entity names (`Rule 10`).
#[must_use]
pub fn detect_ui_element_kind(world: &World, entity: Entity) -> &'static str {
    if let Ok(canvas) = world.get_copied::<UiCanvas>(entity) {
        return if matches!(canvas.render_mode, UiCanvasRenderMode::WorldSpace { .. }) {
            "WorldSpace"
        } else {
            "Canvas"
        };
    }
    if world.has::<UiButton>(entity) {
        "Button"
    } else if world.has::<UiTextInput>(entity) {
        "Input"
    } else if world.has::<UiSlider>(entity) {
        "Slider"
    } else if world.has::<UiSpinBox>(entity) {
        "SpinBox"
    } else if world.has::<UiCheckbox>(entity) {
        "Checkbox"
    } else if world.has::<UiProgressBar>(entity) {
        "Progress"
    } else if world.has::<UiDropdown>(entity) {
        "Dropdown"
    } else if world.has::<UiTabs>(entity) {
        "Tabs"
    } else if world.has::<UiVirtualList>(entity) {
        "VirtualList"
    } else if world.has::<UiTreeView>(entity) {
        "TreeView"
    } else if world.has::<UiTable>(entity) {
        "Table"
    } else if world.has::<UiColorPicker>(entity) {
        "ColorPicker"
    } else if world.has::<UiScrollView>(entity) {
        "ScrollView"
    } else if world.has::<UiSplitter>(entity) {
        "Splitter"
    } else if world.has::<UiContextMenu>(entity) {
        "ContextMenu"
    } else if world.has::<UiRadialMenu>(entity) {
        "RadialMenu"
    } else if world.has::<UiToast>(entity) {
        "Toast"
    } else if world.has::<UiVirtualJoystick>(entity) {
        "Joystick"
    } else if world.has::<UiActionBar>(entity) {
        "ActionBar"
    } else if world.has::<UiKeybindWidget>(entity) {
        "Keybind"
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

/// Returns `true` only when `entity` and every ancestor [`UiElement`] along its `Parent` chain
/// have `visible == true`. Cycle-safe and bounded by [`MAX_OUTLINER_DEPTH`].
#[must_use]
pub fn is_ui_element_effectively_visible(world: &World, entity: Entity) -> bool {
    let mut current = Some(entity);
    for _ in 0..MAX_OUTLINER_DEPTH {
        let Some(ent) = current else {
            break;
        };
        if let Ok(visible) = world.inspect::<UiElement, _>(ent, |e| e.visible)
            && !visible
        {
            return false;
        }
        let parent = world.get_copied::<Parent>(ent).ok().map(|p| p.0);
        if parent == Some(ent) {
            break;
        }
        current = parent;
    }
    true
}

/// Returns the nearest ancestor (or self) [`UiCanvas`] entity owning `entity`, if any.
#[must_use]
pub fn owning_ui_canvas(world: &World, entity: Entity) -> Option<Entity> {
    let mut current = Some(entity);
    for _ in 0..MAX_OUTLINER_DEPTH {
        let ent = current?;
        if world.has::<UiCanvas>(ent) {
            return Some(ent);
        }
        let parent = world.get_copied::<Parent>(ent).ok().map(|p| p.0);
        if parent == Some(ent) {
            break;
        }
        current = parent;
    }
    None
}

/// Selects the default 2D [`UiCanvas`] displayed on the UI Designer board: prefers the owning
/// non-`WorldSpace` canvas of any currently selected entity, otherwise the first non-`WorldSpace`
/// canvas ordered by `(sorting_order, entity_bits)`.
#[must_use]
pub fn default_designer_canvas(world: &World, selected: &[Entity]) -> Option<Entity> {
    for &ent in selected {
        if let Some(canvas_ent) = owning_ui_canvas(world, ent)
            && let Ok(canvas) = world.get_copied::<UiCanvas>(canvas_ent)
            && !matches!(canvas.render_mode, UiCanvasRenderMode::WorldSpace { .. })
        {
            return Some(canvas_ent);
        }
    }
    world
        .query::<(Entity, &UiCanvas)>()
        .iter()
        .filter(|(_, c)| !matches!(c.render_mode, UiCanvasRenderMode::WorldSpace { .. }))
        .min_by_key(|(ent, c)| (c.sorting_order, ent.to_bits().get()))
        .map(|(ent, _)| ent)
}

/// Returns `true` when `entity` belongs in the active 2D UI Designer canvas view.
///
/// Honors ancestor `UiElement::visible` chains, isolates the active `ScreenSpace` [`UiCanvas`]
/// when present, and always excludes elements owned by 3D `WorldSpace` canvases.
#[must_use]
pub fn should_draw_in_designer_canvas(
    world: &World,
    entity: Entity,
    active_canvas: Option<Entity>,
) -> bool {
    if !is_ui_element_effectively_visible(world, entity) {
        return false;
    }
    let owner = owning_ui_canvas(world, entity);
    if let Some(canvas_ent) = owner
        && world
            .get_copied::<UiCanvas>(canvas_ent)
            .is_ok_and(|c| matches!(c.render_mode, UiCanvasRenderMode::WorldSpace { .. }))
    {
        return false;
    }
    match active_canvas {
        Some(target) => owner == Some(target),
        None => true,
    }
}

/// Collects all [`UiElement`] entries eligible for rendering on the active 2D UI Designer canvas
/// sorted deterministically by ascending `(z_index, entity_bits)`.
#[must_use]
pub fn collect_designer_canvas_elements(
    world: &World,
    active_canvas: Option<Entity>,
) -> Vec<(Entity, UiElement)> {
    let mut items: Vec<(Entity, UiElement)> = world
        .query::<(Entity, &UiElement)>()
        .iter()
        .filter(|(ent, _)| should_draw_in_designer_canvas(world, *ent, active_canvas))
        .map(|(ent, elem)| (ent, *elem))
        .collect();
    items.sort_by_key(|(ent, elem)| (elem.z_index, ent.to_bits().get()));
    items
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

struct OutlinerNodeEntry {
    entity: Entity,
    order: i32,
    visible: bool,
    is_canvas: bool,
    is_world_space_canvas: bool,
}

struct OutlinerVisitCtx<'a> {
    world: &'a World,
    locked_entities: &'a BTreeSet<Entity>,
    nodes: &'a BTreeMap<u64, OutlinerNodeEntry>,
    children_map: &'a BTreeMap<Option<u64>, Vec<u64>>,
    visited: BTreeSet<u64>,
    rows: Vec<UiOutlinerRow>,
}

/// Collects all [`UiCanvas`] and [`UiElement`] entities in deterministic, cycle-safe DFS hierarchy
/// order, filtered by `search_query` while keeping matching ancestors intact.
#[must_use]
pub fn collect_ui_outliner_rows_filtered(
    world: &World,
    search_query: &str,
    locked_entities: &BTreeSet<Entity>,
) -> Vec<UiOutlinerRow> {
    let mut nodes: BTreeMap<u64, OutlinerNodeEntry> = BTreeMap::new();
    for (ent, canvas) in world.query::<(Entity, &UiCanvas)>().iter() {
        let is_world_space_canvas =
            matches!(canvas.render_mode, UiCanvasRenderMode::WorldSpace { .. });
        nodes.insert(
            ent.to_bits().get(),
            OutlinerNodeEntry {
                entity: ent,
                order: canvas.sorting_order,
                visible: true,
                is_canvas: true,
                is_world_space_canvas,
            },
        );
    }
    for (ent, elem) in world.query::<(Entity, &UiElement)>().iter() {
        nodes
            .entry(ent.to_bits().get())
            .or_insert(OutlinerNodeEntry {
                entity: ent,
                order: elem.z_index,
                visible: elem.visible,
                is_canvas: false,
                is_world_space_canvas: false,
            });
    }
    if nodes.is_empty() {
        return Vec::new();
    }

    let mut children_map: BTreeMap<Option<u64>, Vec<u64>> = BTreeMap::new();
    for (&bits, entry) in &nodes {
        let parent_key = world
            .get_copied::<Parent>(entry.entity)
            .ok()
            .map(|p| p.0.to_bits().get())
            .filter(|p_bits| *p_bits != bits && nodes.contains_key(p_bits));
        children_map.entry(parent_key).or_default().push(bits);
    }
    for kids in children_map.values_mut() {
        kids.sort_by_key(|bits| {
            let n = &nodes[bits];
            (!n.is_canvas, n.order, *bits)
        });
    }

    let mut ctx = OutlinerVisitCtx {
        world,
        locked_entities,
        nodes: &nodes,
        children_map: &children_map,
        visited: BTreeSet::new(),
        rows: Vec::with_capacity(nodes.len()),
    };
    if let Some(roots) = children_map.get(&None) {
        for &root_bits in roots {
            visit_subtree(&mut ctx, root_bits, 0, true);
        }
    }
    // Recover disconnected cyclic subgraphs deterministically so no entity vanishes silently.
    for &bits in nodes.keys() {
        if !ctx.visited.contains(&bits) {
            visit_subtree(&mut ctx, bits, 0, true);
        }
    }

    filter_rows_with_ancestors(&ctx.rows, search_query)
}

/// Collects all [`UiCanvas`] and [`UiElement`] entities in deterministic, cycle-safe DFS hierarchy
/// order, filtered by `state.outliner_search` while keeping matching ancestors intact.
#[must_use]
pub fn collect_ui_outliner_rows(world: &World, state: &UiDesignerState) -> Vec<UiOutlinerRow> {
    collect_ui_outliner_rows_filtered(world, &state.outliner_search, &state.locked_entities)
}

fn visit_subtree(ctx: &mut OutlinerVisitCtx<'_>, bits: u64, depth: usize, ancestor_visible: bool) {
    if depth >= MAX_OUTLINER_DEPTH || !ctx.visited.insert(bits) {
        return;
    }
    let Some(entry) = ctx.nodes.get(&bits) else {
        return;
    };
    let entity = entry.entity;
    let effectively_visible = ancestor_visible && entry.visible;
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
        z_index: entry.order,
        visible: entry.visible,
        effectively_visible,
        is_canvas: entry.is_canvas,
        is_world_space_canvas: entry.is_world_space_canvas,
        locked: ctx.locked_entities.contains(&entity),
        has_children: kids.is_some_and(|k| !k.is_empty()),
    });
    if let Some(child_list) = kids {
        for &child_bits in child_list {
            visit_subtree(ctx, child_bits, depth + 1, effectively_visible);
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
