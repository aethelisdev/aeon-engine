// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Directional navigation solver (`Explicit`/`Automatic`), `UiVirtualList` overflow scroll &
//! slot rebinding handoff, and shoulder/tab group focus cycling (`U3.2a`).

use super::types::{UiNavDirection, UiNavLinks, UiNavMode, UiNavStepOutcome, UiShoulderDirection};
use crate::layers::{
    LocalPlayerId, UiFocusManager, UiLayerStack, is_descendant_or_self, is_node_focusable,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiElement, UiRect};
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use ae_ui_core::virtual_list::{
    UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation, VirtualSlotAssignment,
};

const PERPENDICULAR_WEIGHT: f32 = 2.0;

/// Binding state connecting a pooled visual slot list to its [`UiVirtualListController`] for
/// Gamepad/Keyboard focus overflow scrolling.
#[derive(Debug, Clone)]
pub struct UiVirtualListNavHost {
    /// Scrollable virtual list container entity.
    pub container_entity: Entity,
    /// Main-axis viewport extent in logical pixels (`height` for vertical, `width` for horizontal).
    pub viewport_main_extent: f32,
    /// Fixed pool of reusable child widget slot entities attached inside the list viewport.
    pub pooled_slots: Vec<Entity>,
    /// Current active `(item_index, bound_slot_entity)` visible slot bindings.
    pub active_bindings: Vec<(usize, Entity)>,
    /// Data item index currently owning focus inside the list, if any.
    pub active_item_index: Option<usize>,
    /// Wrap focus around from last item back to `0` (and vice versa) instead of exiting list.
    pub wrap_around: bool,
}

impl UiVirtualListNavHost {
    /// Creates a new navigation host backed by `pooled_slots` inside `container_entity`.
    #[must_use]
    pub fn new(
        container_entity: Entity,
        viewport_main_extent: f32,
        pooled_slots: Vec<Entity>,
    ) -> Self {
        Self {
            container_entity,
            viewport_main_extent,
            pooled_slots,
            active_bindings: Vec::new(),
            active_item_index: None,
            wrap_around: false,
        }
    }

    /// Rebinds `pooled_slots` sequentially onto the currently visible [`VirtualSlotAssignment`]s.
    ///
    /// Returns the pooled [`Entity`] mapped to `target_item_index`, if `target_item_index` is in
    /// view and at least one pool slot is available.
    pub fn sync_visible_bindings(&mut self, list: &UiVirtualListController) -> Option<Entity> {
        let mut assignments: Vec<VirtualSlotAssignment> = Vec::new();
        list.compute_visible_slots(self.viewport_main_extent, &mut assignments);
        self.active_bindings.clear();

        if self.pooled_slots.is_empty() || assignments.is_empty() {
            return None;
        }

        // Preserve modulo pool indexing cleanly so items keep stable pool slots across minor nudges.
        let pool_len = self.pooled_slots.len();
        let count = assignments.len().min(pool_len);
        for slot in assignments.iter().take(count) {
            let slot_entity = self.pooled_slots[slot.item_index % pool_len];
            self.active_bindings.push((slot.item_index, slot_entity));
        }

        self.active_item_index.and_then(|target| {
            self.active_bindings
                .iter()
                .find(|(idx, _)| *idx == target)
                .map(|(_, e)| *e)
        })
    }

    /// Returns the data item index currently bound to `slot_entity`, if any.
    #[must_use]
    pub fn item_for_slot(&self, slot_entity: Entity) -> Option<usize> {
        self.active_bindings
            .iter()
            .find(|(_, e)| *e == slot_entity)
            .map(|(idx, _)| *idx)
    }
}

/// Internal result emitted by [`step_virtual_list_navigation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiVirtualListNavOutcome {
    /// List navigated cleanly to `item_index` and bound focus onto `slot_entity`.
    MovedToItem {
        /// New active dataset item index.
        item_index: usize,
        /// Pooled visual slot entity now representing `item_index`.
        slot_entity: Entity,
        /// `true` when `scroll_offset` shifted to keep `item_index` visible.
        scrolled: bool,
    },
    /// Navigation hit the start or end boundary of the list with `wrap_around == false`.
    ExitedBoundary,
    /// List contains zero items or zero pooled slots.
    Empty,
}

/// Steps Gamepad/Keyboard navigation inside a [`UiVirtualListController`] + [`UiVirtualListNavHost`].
///
/// When advancing past the last currently visible slot (e.g., item 5 of 100), advances the dataset
/// index to `5 + 1`, calls `list.scroll_into_view(...)`, rebinds the recycled slot pool onto the
/// shifted window, and returns the exact pooled `slot_entity` receiving focus!
pub fn step_virtual_list_navigation(
    dir: UiNavDirection,
    list: &mut UiVirtualListController,
    host: &mut UiVirtualListNavHost,
) -> UiVirtualListNavOutcome {
    let total_items = total_item_count(list, host.viewport_main_extent);
    if total_items == 0 || host.pooled_slots.is_empty() {
        return UiVirtualListNavOutcome::Empty;
    }

    let lanes = match list.size_mode {
        VirtualListItemSizeMode::Fixed {
            cross_axis_count, ..
        } => cross_axis_count.max(1) as isize,
        VirtualListItemSizeMode::Variable { .. } => 1,
    };

    let delta: isize = match (list.orientation, dir) {
        (VirtualListOrientation::Vertical, UiNavDirection::Down)
        | (VirtualListOrientation::Horizontal, UiNavDirection::Right) => lanes,
        (VirtualListOrientation::Vertical, UiNavDirection::Up)
        | (VirtualListOrientation::Horizontal, UiNavDirection::Left) => -lanes,
        (VirtualListOrientation::Vertical, UiNavDirection::Right)
        | (VirtualListOrientation::Horizontal, UiNavDirection::Down) => {
            if lanes > 1 {
                1
            } else {
                return UiVirtualListNavOutcome::ExitedBoundary;
            }
        }
        (VirtualListOrientation::Vertical, UiNavDirection::Left)
        | (VirtualListOrientation::Horizontal, UiNavDirection::Up) => {
            if lanes > 1 {
                -1
            } else {
                return UiVirtualListNavOutcome::ExitedBoundary;
            }
        }
    };

    let current = host
        .active_item_index
        .unwrap_or(0)
        .min(total_items.saturating_sub(1)) as isize;
    let max_idx = (total_items - 1) as isize;
    let raw_next = current + delta;

    let next_idx = if raw_next < 0 || raw_next > max_idx {
        if host.wrap_around {
            if raw_next < 0 { max_idx as usize } else { 0 }
        } else {
            return UiVirtualListNavOutcome::ExitedBoundary;
        }
    } else {
        raw_next as usize
    };

    let prev_scroll = list.scroll_offset;
    list.scroll_into_view(next_idx, host.viewport_main_extent);
    let scrolled = (list.scroll_offset - prev_scroll).abs() > 1e-4;
    host.active_item_index = Some(next_idx);

    let Some(slot_entity) = host.sync_visible_bindings(list) else {
        return UiVirtualListNavOutcome::Empty;
    };

    UiVirtualListNavOutcome::MovedToItem {
        item_index: next_idx,
        slot_entity,
        scrolled,
    }
}

/// Evaluates directional Gamepad/Keyboard focus movement for `player` across `layout`.
///
/// 1. If current focus sits inside `virtual_list` and movement stays within the dataset, delegates
///    to [`step_virtual_list_navigation`] and updates `focus` to the newly bound slot.
/// 2. Checks `UiNavLinks` when mode permits `Explicit` navigation.
/// 3. Falls back cleanly to weighted geometric half-space nearest-neighbor search (`Automatic`),
///    strictly confined inside any active modal trap (`layers.top_focus_trap_root(player)`).
pub fn step_directional_navigation(
    player: LocalPlayerId,
    dir: UiNavDirection,
    world: &World,
    layout: &SolvedCanvasLayout,
    focus: &mut UiFocusManager,
    layers: &UiLayerStack,
    virtual_list: Option<(&mut UiVirtualListController, &mut UiVirtualListNavHost)>,
) -> UiNavStepOutcome {
    let Some(current) = focus.reconcile_focus_or_fallback(player, world, layout, layers) else {
        return UiNavStepOutcome::Unchanged;
    };

    // 1. VirtualList boundary & slot overflow handoff if current focus is a bound list slot.
    if let Some((list, host)) = virtual_list
        && let Some(item_idx) = host.item_for_slot(current)
    {
        host.active_item_index = Some(item_idx);
        if let UiVirtualListNavOutcome::MovedToItem {
            item_index,
            slot_entity,
            scrolled,
        } = step_virtual_list_navigation(dir, list, host)
        {
            focus.set_focus(player, Some(slot_entity), world, layout, layers);
            return UiNavStepOutcome::VirtualListHandled {
                list_entity: host.container_entity,
                item_index,
                slot_entity,
                scrolled,
            };
        }
    }

    let trap_root = layers.top_focus_trap_root(player);

    // 2. Explicit UiNavLinks check if attached and permitted by UiNavMode.
    if let Ok(links) = world.get_copied::<UiNavLinks>(current) {
        if matches!(
            links.mode,
            UiNavMode::Explicit | UiNavMode::ExplicitOrAutomatic
        ) && let Some(explicit_target) = links.target_for(dir)
            && is_nav_target_valid(world, layout, explicit_target, trap_root)
        {
            focus.set_focus(player, Some(explicit_target), world, layout, layers);
            return UiNavStepOutcome::Moved(explicit_target);
        }
        if links.mode == UiNavMode::Explicit {
            return UiNavStepOutcome::Unchanged;
        }
    }

    // 3. Geometric half-space weighted nearest-neighbor search (`Automatic`).
    let Some(cur_node) = layout.get(current) else {
        return UiNavStepOutcome::Unchanged;
    };
    let cur_center = rect_center(cur_node.rect);
    let unit = dir.unit_vector();

    let mut best: Option<(f32, i32, u64, Entity)> = None;
    for &cand in layout.ordered_entities() {
        if cand == current || !is_nav_target_valid(world, layout, cand, trap_root) {
            continue;
        }
        let Some(cand_node) = layout.get(cand) else {
            continue;
        };
        let cand_center = rect_center(cand_node.rect);
        let dx = cand_center[0] - cur_center[0];
        let dy = cand_center[1] - cur_center[1];

        let primary = dx * unit[0] + dy * unit[1];
        if primary <= 1e-3 || !primary.is_finite() {
            continue;
        }
        let perp = (dx * (-unit[1]) + dy * unit[0]).abs();
        let score = primary + PERPENDICULAR_WEIGHT * perp;
        let tab = world
            .get_copied::<UiElement>(cand)
            .ok()
            .and_then(|e| e.tab_index)
            .unwrap_or(i32::MAX);
        let bits = cand.to_bits().get();

        let better = match best {
            None => true,
            Some((b_score, b_tab, b_bits, _)) => {
                (score < b_score - 1e-4)
                    || ((score - b_score).abs() <= 1e-4
                        && (tab < b_tab || (tab == b_tab && bits < b_bits)))
            }
        };
        if better {
            best = Some((score, tab, bits, cand));
        }
    }

    if let Some((_, _, _, next)) = best {
        focus.set_focus(player, Some(next), world, layout, layers);
        UiNavStepOutcome::Moved(next)
    } else {
        UiNavStepOutcome::Unchanged
    }
}

/// Cycles focus cleanly along `tab_index` + pre-order traversal for `Tab` / `Shift+Tab` / shoulder
/// triggers (`LB`/`RB`) strictly inside the active modal trap.
pub fn step_shoulder_tab_cycle(
    player: LocalPlayerId,
    dir: UiShoulderDirection,
    world: &World,
    layout: &SolvedCanvasLayout,
    focus: &mut UiFocusManager,
    layers: &UiLayerStack,
) -> Option<Entity> {
    let trap_root = layers.top_focus_trap_root(player);
    let mut focusables: Vec<(i32, usize, Entity)> = layout
        .ordered_entities()
        .iter()
        .enumerate()
        .filter_map(|(order_idx, &entity)| {
            if !is_nav_target_valid(world, layout, entity, trap_root) {
                return None;
            }
            let tab = world
                .get_copied::<UiElement>(entity)
                .ok()
                .and_then(|e| e.tab_index)
                .unwrap_or(i32::MAX);
            Some((tab, order_idx, entity))
        })
        .collect();

    if focusables.is_empty() {
        return None;
    }
    focusables.sort_by_key(|(tab, order, _)| (*tab, *order));

    let cur = focus.focused_entity(player);
    let next = match cur.and_then(|c| focusables.iter().position(|(_, _, e)| *e == c)) {
        Some(idx) => {
            let next_idx = match dir {
                UiShoulderDirection::Next => (idx + 1) % focusables.len(),
                UiShoulderDirection::Prev => {
                    if idx == 0 {
                        focusables.len() - 1
                    } else {
                        idx - 1
                    }
                }
            };
            focusables[next_idx].2
        }
        None => focusables[0].2,
    };

    focus.set_focus(player, Some(next), world, layout, layers)
}

/// Cycles an explicit list of sibling tab headers (`LB`/`RB`) and returns `(new_index, tab_entity)`.
///
/// Returns `None` if `tab_headers` is empty.
#[must_use]
pub fn step_tab_group_cycle(
    active_index: usize,
    tab_headers: &[Entity],
    dir: UiShoulderDirection,
) -> Option<(usize, Entity)> {
    let len = tab_headers.len();
    if len == 0 {
        return None;
    }
    let clamped = active_index.min(len - 1);
    let next_idx = match dir {
        UiShoulderDirection::Next => (clamped + 1) % len,
        UiShoulderDirection::Prev => {
            if clamped == 0 {
                len - 1
            } else {
                clamped - 1
            }
        }
    };
    Some((next_idx, tab_headers[next_idx]))
}

fn is_nav_target_valid(
    world: &World,
    layout: &SolvedCanvasLayout,
    entity: Entity,
    trap_root: Option<Entity>,
) -> bool {
    let Some(node) = layout.get(entity) else {
        return false;
    };
    if !node.visible || node.rect.width() <= 0.0 || node.rect.height() <= 0.0 {
        return false;
    }
    if !is_node_focusable(world, entity) {
        return false;
    }
    if let Some(root) = trap_root
        && !is_descendant_or_self(world, entity, root)
    {
        return false;
    }
    true
}

fn total_item_count(list: &UiVirtualListController, viewport_main_extent: f32) -> usize {
    // Infer dataset item count cleanly from total_content_extent / stride without altering public VirtualList API,
    // or check VirtualList::total_content_extent. Wait: let's add `item_count(&self) -> usize` onto UiVirtualListController!
    let _ = (list, viewport_main_extent);
    list.item_count()
}

#[inline]
const fn rect_center(rect: UiRect) -> [f32; 2] {
    [
        (rect.min_x + rect.max_x) * 0.5,
        (rect.min_y + rect.max_y) * 0.5,
    ]
}
