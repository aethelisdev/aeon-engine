// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Internal composition subtrees, row slot pooling/recycling, tree indentation syncing, and
//! deterministic column sorting for [`UiVirtualList`], [`UiTreeView`], and [`UiTable`].

use crate::registry_builtin::BuiltinWidget;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Parent, UiAnchor, UiButton, UiDirtyFlags, UiElement, UiPanel, UiRadioOption,
    UiTable, UiText, UiTreeView, UiVirtualList,
};
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::virtual_list::{
    UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation, VirtualSlotAssignment,
};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};
use ae_ui_reactive::style::UiStyleRef;
use serde::{Deserialize, Serialize};

const LAYOUT_AND_PAINT: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const PAINT_ONLY: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

/// Pooled visual row slots for a composite [`UiVirtualList`].
///
/// Reuses fixed slot ECS entities cleanly across large datasets without per-scroll entity
/// spawning or despawning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiVirtualListSubtree {
    /// Viewport root (`UiPanel`, `.virtual-list-viewport`).
    pub viewport_panel: Entity,
    /// Fixed pool of reusable item row buttons (`UiButton`, `.virtual-list-row`).
    pub row_slots: Vec<Entity>,
    /// Current logical dataset index assigned to each pool slot (`None` = inactive/hidden).
    pub bound_item_indices: Vec<Option<usize>>,
}

/// Recycling statistics produced by [`sync_virtual_list_pool`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiVirtualListSyncStats {
    /// Visible + overscan assignments evaluated from [`UiVirtualListController`].
    pub assigned_count: usize,
    /// Number of pooled ECS slots reassigned to a different dataset index.
    pub recycled_slots: usize,
}

/// Spawned internal hierarchy for a composite [`UiTreeView`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTreeViewSubtree {
    /// Scrollable/container body (`UiPanel`, `.treeview-body`).
    pub container_panel: Entity,
    /// Flattened row controls matching [`UiTreeView::visible_rows`] (`UiRadioOption`, `.tree-item`).
    pub row_entities: Vec<Entity>,
}

/// Spawned internal hierarchy for a multi-column [`UiTable`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTableSubtree {
    /// Header bar container (`UiPanel`, `.table-header-bar`).
    pub header_bar: Entity,
    /// Clickable column sort buttons (`UiButton`, `.table-header`).
    pub header_buttons: Vec<Entity>,
    /// Data row panels (`UiPanel`, `.table-row`).
    pub row_panels: Vec<Entity>,
    /// Flattened cell labels aligned row-major (`rows * cols`, `UiText`, `.table-cell`).
    pub cell_labels: Vec<Entity>,
}

/// Spawns a pooled [`UiVirtualListSubtree`] with `pool_capacity` reusable ECS row entities and
/// performs initial slot synchronization.
pub fn spawn_virtual_list_subtree(
    world: &mut World,
    entity: Entity,
    pool_capacity: usize,
) -> Option<UiVirtualListSubtree> {
    let vl = world.get_cloned::<UiVirtualList>(entity).ok()?;
    ensure_host_style(world, entity, "UiVirtualList", "virtual-list-root");

    let viewport_panel = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [280.0, vl.viewport_extent])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("virtual-list-viewport"),
    ));

    let count = pool_capacity.max(1);
    let mut row_slots = Vec::with_capacity(count);
    for _ in 0..count {
        let row = world.spawn((
            Parent(viewport_panel),
            UiElement {
                visible: false,
                pivot: [0.0, 0.0],
                ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [280.0, vl.item_extent])
            },
            UiButton::new(""),
            UiStyleRef::new("UiButton").with_class("virtual-list-row"),
        ));
        row_slots.push(row);
    }

    let sub = UiVirtualListSubtree {
        viewport_panel,
        bound_item_indices: vec![None; count],
        row_slots,
    };
    let _ = world.insert_one(entity, sub);
    let _ = sync_virtual_list_pool(world, entity, |idx| format!("Item #{idx}"), None);
    world.get_cloned::<UiVirtualListSubtree>(entity).ok()
}

/// Synchronizes [`UiVirtualListSubtree`] pooled slots using [`UiVirtualListController`], keeping
/// already-visible row slots pinned and recycling only evicted slots for newly visible items.
pub fn sync_virtual_list_pool(
    world: &mut World,
    entity: Entity,
    mut format_row_label: impl FnMut(usize) -> String,
    mut dirty: Option<&mut UiDirtyTracker>,
) -> UiVirtualListSyncStats {
    let Ok(vl) = world.get_cloned::<UiVirtualList>(entity) else {
        return UiVirtualListSyncStats::default();
    };
    let Ok(mut sub) = world.get_cloned::<UiVirtualListSubtree>(entity) else {
        return UiVirtualListSyncStats::default();
    };

    let size_mode = if vl.variable_extents {
        VirtualListItemSizeMode::Variable {
            estimated_extent: vl.item_extent,
        }
    } else {
        VirtualListItemSizeMode::Fixed {
            item_size: [280.0, vl.item_extent],
            cross_axis_count: vl.cross_axis_count.max(1),
        }
    };
    let mut controller = UiVirtualListController::new(VirtualListOrientation::Vertical, size_mode);
    controller.item_spacing = vl.item_spacing;
    controller.overscan_items = vl.overscan_items;
    controller.scroll_offset = vl.scroll_offset;
    controller.set_item_count(vl.item_count);
    controller.clamp_scroll(vl.viewport_extent);

    let mut assignments: Vec<VirtualSlotAssignment> = Vec::new();
    controller.compute_visible_slots(vl.viewport_extent, &mut assignments);

    let scroll = controller.scroll_offset;
    let pool_len = sub.row_slots.len();
    let max_assign = assignments.len().min(pool_len);
    let wanted = &assignments[..max_assign];

    // 1. Keep slots already displaying an active item index pinned to preserve focus & caches.
    let mut slot_used = vec![false; pool_len];
    let mut assigned_to_item = vec![false; wanted.len()];
    for (slot_idx, prev_opt) in sub.bound_item_indices.iter().enumerate() {
        if let Some(prev_item) = prev_opt
            && let Some((w_idx, _)) = wanted
                .iter()
                .enumerate()
                .find(|(wi, a)| !assigned_to_item[*wi] && a.item_index == *prev_item)
        {
            slot_used[slot_idx] = true;
            assigned_to_item[w_idx] = true;
            position_virtual_slot(
                world,
                sub.row_slots[slot_idx],
                &wanted[w_idx],
                scroll,
                dirty.as_deref_mut(),
            );
        }
    }

    // 2. Recycle free/off-window pool slots for newly entered items.
    let mut recycled_slots = 0usize;
    for (w_idx, assign) in wanted.iter().enumerate() {
        if assigned_to_item[w_idx] {
            continue;
        }
        let Some(free_slot) = slot_used.iter().position(|used| !*used) else {
            break;
        };
        slot_used[free_slot] = true;
        sub.bound_item_indices[free_slot] = Some(assign.item_index);
        let row_ent = sub.row_slots[free_slot];
        if let Ok(btn) = world.get_mut::<UiButton>(row_ent) {
            btn.text = format_row_label(assign.item_index);
        }
        position_virtual_slot(world, row_ent, assign, scroll, dirty.as_deref_mut());
        recycled_slots += 1;
    }

    // 3. Hide leftover pooled slots when visible item window is smaller than pool capacity.
    for (slot_idx, used) in slot_used.iter().enumerate() {
        if !used {
            sub.bound_item_indices[slot_idx] = None;
            set_visible(world, sub.row_slots[slot_idx], false, dirty.as_deref_mut());
        }
    }

    let _ = world.insert_one(entity, sub);
    UiVirtualListSyncStats {
        assigned_count: max_assign,
        recycled_slots,
    }
}

/// Spawns `UiTreeView` container & visible rows with indentation matching [`UiTreeView::visible_rows`].
pub fn spawn_treeview_subtree(world: &mut World, entity: Entity) -> Option<UiTreeViewSubtree> {
    let _ = world.get_cloned::<UiTreeView>(entity).ok()?;
    ensure_host_style(world, entity, "UiTreeView", "treeview-root");

    let container_panel = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [280.0, 260.0])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("treeview-body"),
    ));
    let sub = UiTreeViewSubtree {
        container_panel,
        row_entities: Vec::new(),
    };
    let _ = world.insert_one(entity, sub);
    let _ = rebuild_treeview_rows(world, entity, None);
    world.get_cloned::<UiTreeViewSubtree>(entity).ok()
}

/// Toggles `node_id` expansion on `UiTreeView` and rebuilds indented `.tree-item` rows cleanly.
pub fn toggle_treeview_node(
    world: &mut World,
    entity: Entity,
    node_id: u64,
    dirty: Option<&mut UiDirtyTracker>,
    events: &mut Vec<UiActionEvent>,
) -> bool {
    let toggled = if let Ok(tv) = world.get_mut::<UiTreeView>(entity) {
        tv.toggle_expanded(node_id)
    } else {
        return false;
    };
    if !toggled {
        return false;
    }
    let _ = rebuild_treeview_rows(world, entity, dirty);
    emit_value_changed(
        world,
        entity,
        BuiltinWidget::<UiTreeView>::static_type_name(),
        "nodes",
        events,
    );
    true
}

/// Rebuilds visible `.tree-item` rows for [`UiTreeView`] honoring `indent_px` and collapsed parents.
pub fn rebuild_treeview_rows(
    world: &mut World,
    entity: Entity,
    dirty: Option<&mut UiDirtyTracker>,
) -> usize {
    let Ok(tv) = world.get_cloned::<UiTreeView>(entity) else {
        return 0;
    };
    let Ok(mut sub) = world.get_cloned::<UiTreeViewSubtree>(entity) else {
        return 0;
    };
    for old in sub.row_entities.drain(..) {
        let _ = world.despawn(old);
    }

    let visible = tv.visible_rows();
    for (idx, row) in visible.iter().enumerate() {
        let indent = (row.depth as f32) * tv.indent_px.max(0.0);
        let row_ent = world.spawn((
            Parent(sub.container_panel),
            UiElement {
                pivot: [0.0, 0.0],
                ..UiElement::from_anchor(
                    UiAnchor::TopLeft,
                    [indent, (idx as f32) * 26.0],
                    [260.0 - indent, 24.0],
                )
            },
            UiRadioOption::new(&row.label, row.node_id.to_string())
                .selected(tv.selected_node == Some(row.node_id)),
            UiStyleRef::new("UiRadioOption").with_class("tree-item"),
        ));
        sub.row_entities.push(row_ent);
    }
    let count = sub.row_entities.len();
    if let Some(t) = dirty {
        let _ = t.mark_dirty(
            world,
            sub.container_panel,
            LAYOUT_AND_PAINT,
            DirtyReason::HierarchyChanged,
        );
    }
    let _ = world.insert_one(entity, sub);
    count
}

/// Spawns `UiTable` header bar + column header buttons + initial row/cell entities.
pub fn spawn_table_subtree(world: &mut World, entity: Entity) -> Option<UiTableSubtree> {
    let table = world.get_cloned::<UiTable>(entity).ok()?;
    ensure_host_style(world, entity, "UiTable", "table-root");

    let header_bar = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [400.0, 28.0])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("table-header-bar"),
    ));

    let mut header_buttons = Vec::with_capacity(table.columns.len());
    let mut x = 0.0f32;
    for col in &table.columns {
        let btn = world.spawn((
            Parent(header_bar),
            UiElement {
                pivot: [0.0, 0.0],
                ..UiElement::from_anchor(UiAnchor::TopLeft, [x, 0.0], [col.width_px, 28.0])
            },
            UiButton::new(&col.title),
            UiStyleRef::new("UiButton").with_class("table-header"),
        ));
        header_buttons.push(btn);
        x += col.width_px;
    }

    let mut row_panels = Vec::with_capacity(table.rows.len());
    let mut cell_labels = Vec::with_capacity(table.rows.len() * table.columns.len());
    for (r_idx, row) in table.rows.iter().enumerate() {
        let row_panel = world.spawn((
            Parent(entity),
            UiElement {
                pivot: [0.0, 0.0],
                ..UiElement::from_anchor(
                    UiAnchor::TopLeft,
                    [0.0, 30.0 + (r_idx as f32) * 24.0],
                    [x.max(100.0), 24.0],
                )
            },
            UiPanel::default(),
            UiStyleRef::new("UiPanel").with_class("table-row"),
        ));
        let mut cx = 0.0f32;
        for (c_idx, col) in table.columns.iter().enumerate() {
            let txt = row.cells.get(c_idx).map_or("", String::as_str);
            let cell = world.spawn((
                Parent(row_panel),
                UiElement {
                    pivot: [0.0, 0.0],
                    ..UiElement::from_anchor(UiAnchor::TopLeft, [cx, 0.0], [col.width_px, 24.0])
                },
                UiText::new(txt, 13.0),
                UiStyleRef::new("UiText").with_class("table-cell"),
            ));
            cell_labels.push(cell);
            cx += col.width_px;
        }
        row_panels.push(row_panel);
    }

    let sub = UiTableSubtree {
        header_bar,
        header_buttons,
        row_panels,
        cell_labels,
    };
    let _ = world.insert_one(entity, sub.clone());
    Some(sub)
}

/// Sorts [`UiTable`] rows by `col_idx` and updates displayed `.table-cell` `UiText` values in-place.
pub fn sort_table_column(
    world: &mut World,
    entity: Entity,
    col_idx: usize,
    mut dirty: Option<&mut UiDirtyTracker>,
    events: &mut Vec<UiActionEvent>,
) -> bool {
    let sorted = if let Ok(table) = world.get_mut::<UiTable>(entity) {
        table.sort_by_column(col_idx)
    } else {
        return false;
    };
    if !sorted {
        return false;
    }
    let Ok(table) = world.get_cloned::<UiTable>(entity) else {
        return true;
    };
    if let Ok(sub) = world.get_cloned::<UiTableSubtree>(entity) {
        let cols = table.columns.len();
        for (r_idx, row) in table.rows.iter().enumerate() {
            for c_idx in 0..cols {
                let cell_idx = r_idx * cols + c_idx;
                let Some(&cell_ent) = sub.cell_labels.get(cell_idx) else {
                    continue;
                };
                let next_text = row.cells.get(c_idx).map_or("", String::as_str);
                if let Ok(txt) = world.get_mut::<UiText>(cell_ent) {
                    txt.text = next_text.to_string();
                }
                if let Some(t) = dirty.as_deref_mut() {
                    let _ = t.mark_dirty(world, cell_ent, PAINT_ONLY, DirtyReason::TextChanged);
                }
            }
        }
    }
    emit_value_changed(
        world,
        entity,
        BuiltinWidget::<UiTable>::static_type_name(),
        "rows",
        events,
    );
    true
}

fn position_virtual_slot(
    world: &mut World,
    slot_entity: Entity,
    assign: &VirtualSlotAssignment,
    scroll_offset: f32,
    dirty: Option<&mut UiDirtyTracker>,
) {
    if let Ok(el) = world.get_mut::<UiElement>(slot_entity) {
        el.visible = true;
        el.anchored_position = [0.0, assign.main_offset - scroll_offset];
        el.size_delta[1] = assign.main_extent;
    }
    if let Some(t) = dirty {
        let _ = t.mark_dirty(
            world,
            slot_entity,
            PAINT_ONLY,
            DirtyReason::TransformChanged,
        );
    }
}

fn ensure_host_style(world: &mut World, entity: Entity, element_type: &str, class: &str) {
    if !world.has::<UiStyleRef>(entity) {
        let _ = world.insert_one(entity, UiStyleRef::new(element_type).with_class(class));
    }
}

fn set_visible(
    world: &mut World,
    entity: Entity,
    visible: bool,
    dirty: Option<&mut UiDirtyTracker>,
) {
    let changed = if let Ok(el) = world.get_mut::<UiElement>(entity) {
        if el.visible == visible {
            false
        } else {
            el.visible = visible;
            true
        }
    } else {
        false
    };
    if changed && let Some(tracker) = dirty {
        let _ = tracker.mark_dirty(
            world,
            entity,
            LAYOUT_AND_PAINT,
            DirtyReason::HierarchyChanged,
        );
    }
}

fn emit_value_changed(
    world: &World,
    entity: Entity,
    widget_type: &str,
    property: &str,
    events: &mut Vec<UiActionEvent>,
) {
    let guid = world.get_copied::<EntityGuid>(entity).ok();
    events.push(UiActionEvent::new(
        guid,
        UiActionTrigger::ValueChanged {
            widget_type: widget_type.to_string(),
            property: property.to_string(),
        },
    ));
}
