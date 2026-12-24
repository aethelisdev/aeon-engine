// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Builds dynamic [`UiVirtualListController`] + [`UiVirtualListNavHost`] pairs matching live
//! layout dimensions and [`UiLayoutGroup`](ae_plugin_api::UiLayoutGroup) orientation.

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiLayoutGroup, UiLayoutType, UiVirtualList};
use ae_ui::core::{UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation};
use ae_ui::flow::{LocalPlayerId, UiVirtualListNavHost};
use ae_ui::widgets::UiVirtualListSubtree;

/// Builds a paired [`UiVirtualListController`] and [`UiVirtualListNavHost`] when `player`'s
/// focus sits inside a pooled [`UiVirtualList`] row slot so directional nav scrolls overflow items.
pub(crate) fn build_virtual_list_nav_host(
    world: &World,
    runtime: &UiRuntimeState,
    player: LocalPlayerId,
) -> Option<(UiVirtualListController, UiVirtualListNavHost)> {
    let focused = runtime.focus.focused_entity(player)?;
    let (list_ent, vl, row_slots, bound_indices, focused_slot_idx) = world
        .query::<(Entity, &UiVirtualList, &UiVirtualListSubtree)>()
        .iter()
        .find_map(|(e, vl, sub)| {
            sub.row_slots.iter().position(|&s| s == focused).map(|idx| {
                (
                    e,
                    vl.clone(),
                    sub.row_slots.clone(),
                    sub.bound_item_indices.clone(),
                    idx,
                )
            })
        })?;
    let orientation = world.get_copied::<UiLayoutGroup>(list_ent).map_or(
        VirtualListOrientation::Vertical,
        |lg| match lg.layout_type {
            UiLayoutType::Horizontal => VirtualListOrientation::Horizontal,
            UiLayoutType::Vertical | UiLayoutType::Grid => VirtualListOrientation::Vertical,
        },
    );
    let cross_count = vl.cross_axis_count.max(1);
    let (extent, cross_extent) =
        runtime
            .layout
            .get(list_ent)
            .map_or(
                (vl.viewport_extent, vl.item_extent.max(64.0)),
                |n| match orientation {
                    VirtualListOrientation::Vertical => (n.rect.height(), n.rect.width()),
                    VirtualListOrientation::Horizontal => (n.rect.width(), n.rect.height()),
                },
            );
    let extent = extent.max(1.0);
    let cross_item_size = (cross_extent / cross_count as f32).max(1.0);
    let size_mode = if vl.variable_extents {
        VirtualListItemSizeMode::Variable {
            estimated_extent: vl.item_extent,
        }
    } else {
        let item_size = match orientation {
            VirtualListOrientation::Vertical => [cross_item_size, vl.item_extent],
            VirtualListOrientation::Horizontal => [vl.item_extent, cross_item_size],
        };
        VirtualListItemSizeMode::Fixed {
            item_size,
            cross_axis_count: cross_count,
        }
    };
    let mut controller = UiVirtualListController::new(orientation, size_mode);
    controller.item_spacing = vl.item_spacing;
    controller.overscan_items = vl.overscan_items;
    controller.scroll_offset = vl.scroll_offset;
    controller.set_item_count(vl.item_count);
    controller.clamp_scroll(extent);

    let mut host = UiVirtualListNavHost::new(list_ent, extent, row_slots);
    for (slot_idx, item_idx_opt) in bound_indices.iter().enumerate() {
        if let (Some(item_idx), Some(&slot_ent)) = (*item_idx_opt, host.pooled_slots.get(slot_idx))
        {
            host.active_bindings.push((item_idx, slot_ent));
            if slot_idx == focused_slot_idx {
                host.active_item_index = Some(item_idx);
            }
        }
    }
    Some((controller, host))
}
