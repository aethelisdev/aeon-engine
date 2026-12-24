// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime lifecycle synchronization for all 16 built-in composite ECS UI widget subtrees
//! (containers, menus, data widgets, device widgets, color picker, toasts) and per-entity
//! inertial `UiScrollView` axes.

use crate::composite_color_picker::{
    UiColorPickerSubtree, spawn_color_picker_subtree, sync_color_picker_to_subtree,
};
use crate::composite_container_subtrees::{
    ScrollInertiaStep, UiScrollBarSubtree, UiScrollViewSubtree, UiSplitterSubtree, UiToastSubtree,
    spawn_scrollbar_subtree, spawn_scrollview_subtree, spawn_splitter_subtree, spawn_toast_subtree,
    step_scrollview_inertia, step_toast_lifetime, sync_scrollbar_subtree, sync_scrollview_subtree,
    sync_splitter_subtree,
};
use crate::composite_data_subtrees::{
    UiTableSubtree, UiTreeViewSubtree, UiVirtualListSubtree, spawn_table_subtree,
    spawn_treeview_subtree, spawn_virtual_list_subtree, sync_virtual_list_pool,
};
use crate::composite_device_subtrees::{
    UiActionBarSubtree, UiKeybindSubtree, UiVirtualJoystickSubtree, spawn_action_bar_subtree,
    spawn_joystick_subtree, spawn_keybind_subtree, sync_action_bar_with_glyphs,
    sync_joystick_subtree,
};
use crate::composite_menu_subtrees::{
    UiContextMenuSubtree, UiDropdownSubtree, UiRadialMenuSubtree, UiTabsSubtree, UiTooltipSubtree,
    spawn_context_menu_subtree, spawn_dropdown_subtree, spawn_radial_menu_subtree,
    spawn_tabs_subtree, spawn_tooltip_subtree,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    UiActionBar, UiColorPicker, UiContextMenu, UiDropdown, UiElement, UiKeybindWidget,
    UiRadialMenu, UiScrollBar, UiScrollView, UiSplitter, UiTable, UiTabs, UiToast, UiTooltip,
    UiTreeView, UiVirtualJoystick, UiVirtualList,
};
use ae_ui_core::{
    ScrollAxisState, ScrollFeelConfig, UiDirtyTracker, UiInputDeviceFamily, UiInputGlyphSet,
};
use ae_ui_flow::{LocalPlayerId, UiLayerStack};
use std::collections::BTreeMap;

/// Persistent per-entity [`ScrollAxisState`] map driving inertial, rubber-band, snap, and
/// pull-to-refresh scrolling across active [`UiScrollView`] entities.
#[derive(Debug, Clone, Default)]
pub struct UiScrollInertiaState {
    /// Active vertical scroll axis state keyed by owning [`UiScrollView`] entity.
    pub axes: BTreeMap<Entity, ScrollAxisState>,
    /// Shared inertial feel constants applied to every stepped scroll view.
    pub config: ScrollFeelConfig,
    /// Optional sorted snap anchors applied uniformly when non-empty.
    pub snap_anchors: Vec<f32>,
}

impl UiScrollInertiaState {
    /// Creates an empty inertia state with default [`ScrollFeelConfig`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns or initializes the [`ScrollAxisState`] tracked for `entity`.
    pub fn axis_mut(&mut self, entity: Entity) -> &mut ScrollAxisState {
        self.axes.entry(entity).or_default()
    }

    /// Clears all tracked scroll axes (e.g. Play -> Edit teardown).
    pub fn clear(&mut self) {
        self.axes.clear();
    }
}

/// Optional runtime context passed into [`sync_all_composite_subtrees`].
pub struct CompositeSyncContext<'a> {
    /// Active layer stack used for toast lifetime and popup dismissal.
    pub layers: &'a mut UiLayerStack,
    /// Active hardware input family driving `UiActionBar` / `UiKeybindWidget` glyphs.
    pub device: UiInputDeviceFamily,
    /// Input glyph atlas map paired with [`Self::device`].
    pub glyph_set: &'a UiInputGlyphSet,
    /// Whether `device` changed this frame (forces action-bar glyph refresh).
    pub refresh_glyphs: bool,
    /// Frame delta time in seconds feeding `UiToast` lifetimes.
    pub dt_sec: f32,
    /// Optional dirty invalidation tracker updated by subtree sync passes.
    pub dirty: Option<&'a mut UiDirtyTracker>,
}

/// Ensures all 16 built-in composite widget families have spawned internal subtrees and steps
/// continuous sync/lifetime routines (including toasts and device prompt refreshes).
pub fn sync_all_composite_subtrees(world: &mut World, ctx: &mut CompositeSyncContext<'_>) -> usize {
    let mut synced = 0usize;
    synced += sync_container_widgets(world, ctx);
    synced += sync_menu_widgets(world);
    synced += sync_data_widgets(world, ctx.dirty.as_deref_mut());
    synced += sync_device_and_picker_widgets(world, ctx);
    synced
}

/// Convenience helper for headless callers synchronizing container/device/picker widgets without
/// providing a full [`CompositeSyncContext`].
pub fn sync_composite_subtrees(world: &mut World, dirty: Option<&mut UiDirtyTracker>) -> usize {
    let mut layers = UiLayerStack::new();
    let glyphs = UiInputGlyphSet::new();
    let mut ctx = CompositeSyncContext {
        layers: &mut layers,
        device: UiInputDeviceFamily::KeyboardMouse,
        glyph_set: &glyphs,
        refresh_glyphs: false,
        dt_sec: 0.0,
        dirty,
    };
    sync_all_composite_subtrees(world, &mut ctx)
}

fn sync_container_widgets(world: &mut World, ctx: &mut CompositeSyncContext<'_>) -> usize {
    let mut count = 0usize;
    let scrollbars: Vec<Entity> = world
        .query::<(Entity, &UiScrollBar)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in scrollbars {
        if !world.has::<UiScrollBarSubtree>(ent) {
            let _ = spawn_scrollbar_subtree(world, ent);
        }
        if sync_scrollbar_subtree(world, ent, ctx.dirty.as_deref_mut()) {
            count += 1;
        }
    }
    let scrollviews: Vec<Entity> = world
        .query::<(Entity, &UiScrollView)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in scrollviews {
        if !world.has::<UiScrollViewSubtree>(ent) {
            let _ = spawn_scrollview_subtree(world, ent);
        }
        if sync_scrollview_subtree(world, ent, ctx.dirty.as_deref_mut()) {
            count += 1;
        }
    }
    let splitters: Vec<(Entity, [f32; 2])> = world
        .query::<(Entity, &UiSplitter)>()
        .iter()
        .map(|(e, _)| {
            let sz = world
                .get_copied::<UiElement>(e)
                .map_or([240.0, 120.0], |el| el.size_delta);
            (e, sz)
        })
        .collect();
    for (ent, sz) in splitters {
        if !world.has::<UiSplitterSubtree>(ent) {
            let _ = spawn_splitter_subtree(world, ent, sz);
        }
        if sync_splitter_subtree(world, ent, sz, ctx.dirty.as_deref_mut()) {
            count += 1;
        }
    }
    let toasts: Vec<Entity> = world
        .query::<(Entity, &UiToast)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in toasts {
        if !world.has::<UiToastSubtree>(ent) {
            let _ = spawn_toast_subtree(world, ent, Some(ctx.layers), LocalPlayerId(0));
            count += 1;
        }
        if ctx.dt_sec > 0.0 {
            let _ =
                step_toast_lifetime(world, ent, ctx.dt_sec, ctx.layers, ctx.dirty.as_deref_mut());
        }
    }
    count
}

fn sync_menu_widgets(world: &mut World) -> usize {
    let mut count = 0usize;
    let dropdowns: Vec<Entity> = world
        .query::<(Entity, &UiDropdown)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiDropdownSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in dropdowns {
        if spawn_dropdown_subtree(world, ent).is_some() {
            count += 1;
        }
    }
    let tabs: Vec<Entity> = world
        .query::<(Entity, &UiTabs)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiTabsSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in tabs {
        if spawn_tabs_subtree(world, ent).is_some() {
            count += 1;
        }
    }
    let tooltips: Vec<Entity> = world
        .query::<(Entity, &UiTooltip)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiTooltipSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in tooltips {
        if spawn_tooltip_subtree(world, ent).is_some() {
            count += 1;
        }
    }
    let menus: Vec<Entity> = world
        .query::<(Entity, &UiContextMenu)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiContextMenuSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in menus {
        if spawn_context_menu_subtree(world, ent).is_some() {
            count += 1;
        }
    }
    let radials: Vec<Entity> = world
        .query::<(Entity, &UiRadialMenu)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiRadialMenuSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in radials {
        if spawn_radial_menu_subtree(world, ent).is_some() {
            count += 1;
        }
    }
    count
}

fn sync_data_widgets(world: &mut World, mut dirty: Option<&mut UiDirtyTracker>) -> usize {
    let mut count = 0usize;
    let vlists: Vec<Entity> = world
        .query::<(Entity, &UiVirtualList)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in vlists {
        if !world.has::<UiVirtualListSubtree>(ent)
            && spawn_virtual_list_subtree(world, ent, 16).is_some()
        {
            count += 1;
        }
        let stats = sync_virtual_list_pool(
            world,
            ent,
            |idx| format!("Item {idx}"),
            dirty.as_deref_mut(),
        );
        if stats.recycled_slots > 0 {
            count += 1;
        }
    }
    let trees: Vec<Entity> = world
        .query::<(Entity, &UiTreeView)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiTreeViewSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in trees {
        if spawn_treeview_subtree(world, ent).is_some() {
            count += 1;
        }
    }
    let tables: Vec<Entity> = world
        .query::<(Entity, &UiTable)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiTableSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in tables {
        if spawn_table_subtree(world, ent).is_some() {
            count += 1;
        }
    }
    count
}

fn sync_device_and_picker_widgets(world: &mut World, ctx: &mut CompositeSyncContext<'_>) -> usize {
    let mut count = 0usize;
    let pickers: Vec<Entity> = world
        .query::<(Entity, &UiColorPicker)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in pickers {
        if !world.has::<UiColorPickerSubtree>(ent) {
            let _ = spawn_color_picker_subtree(world, ent);
        }
        if sync_color_picker_to_subtree(world, ent, ctx.dirty.as_deref_mut()) {
            count += 1;
        }
    }
    let sticks: Vec<Entity> = world
        .query::<(Entity, &UiVirtualJoystick)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in sticks {
        if !world.has::<UiVirtualJoystickSubtree>(ent) {
            let _ = spawn_joystick_subtree(world, ent);
        }
        if sync_joystick_subtree(world, ent, ctx.dirty.as_deref_mut()) {
            count += 1;
        }
    }
    let bars: Vec<Entity> = world
        .query::<(Entity, &UiActionBar)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in bars {
        if !world.has::<UiActionBarSubtree>(ent) {
            let _ = spawn_action_bar_subtree(world, ent, ctx.device, ctx.glyph_set);
            count += 1;
        } else if ctx.refresh_glyphs {
            let _ = sync_action_bar_with_glyphs(
                world,
                ent,
                ctx.device,
                ctx.glyph_set,
                ctx.dirty.as_deref_mut(),
            );
            count += 1;
        }
    }
    let binds: Vec<Entity> = world
        .query::<(Entity, &UiKeybindWidget)>()
        .iter()
        .filter(|(e, _)| !world.has::<UiKeybindSubtree>(*e))
        .map(|(e, _)| e)
        .collect();
    for ent in binds {
        if spawn_keybind_subtree(world, ent, ctx.device).is_some() {
            count += 1;
        }
    }
    count
}

/// Steps inertial scrolling on all active [`UiScrollView`] entities tracked inside `inertia`,
/// pruning despawned entities automatically.
pub fn step_all_scrollviews_inertia(
    world: &mut World,
    inertia: &mut UiScrollInertiaState,
    dt_sec: f32,
    reduce_motion: bool,
    mut dirty: Option<&mut UiDirtyTracker>,
) -> usize {
    inertia
        .axes
        .retain(|ent, _| world.contains(*ent) && world.has::<UiScrollView>(*ent));
    let keys: Vec<Entity> = inertia.axes.keys().copied().collect();
    let step = ScrollInertiaStep {
        config: &inertia.config,
        dt_sec,
        snap_anchors: &inertia.snap_anchors,
        reduce_motion,
    };
    let mut moved = 0usize;
    for ent in keys {
        if let Some(axis) = inertia.axes.get_mut(&ent) {
            let outcome = step_scrollview_inertia(world, ent, axis, &step, dirty.as_deref_mut());
            if outcome.changed {
                moved += 1;
            }
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_composite_lifecycle_sync_and_scroll_inertia_step_and_prune() {
        let mut world = World::new();
        let sv = world.spawn((
            UiElement::default(),
            UiScrollView::new([200.0, 100.0], [200.0, 500.0]),
        ));
        let bar = world.spawn((UiElement::default(), UiScrollBar::default()));
        let dd = world.spawn((UiElement::default(), UiDropdown::default()));
        let vl = world.spawn((UiElement::default(), UiVirtualList::default()));
        let ab = world.spawn((UiElement::default(), UiActionBar::default()));

        let synced = sync_composite_subtrees(&mut world, None);
        assert!(synced >= 5);
        assert!(world.has::<UiScrollViewSubtree>(sv));
        assert!(world.has::<UiScrollBarSubtree>(bar));
        assert!(world.has::<UiDropdownSubtree>(dd));
        assert!(world.has::<UiVirtualListSubtree>(vl));
        assert!(world.has::<UiActionBarSubtree>(ab));

        let mut inertia = UiScrollInertiaState::new();
        inertia.axis_mut(sv).velocity = 400.0;
        let moved = step_all_scrollviews_inertia(&mut world, &mut inertia, 1.0 / 60.0, false, None);
        assert_eq!(moved, 1);
        assert!(
            world
                .get_cloned::<UiScrollView>(sv)
                .expect("sv")
                .scroll_offset[1]
                > 0.0
        );

        inertia.axis_mut(sv).velocity = 300.0;
        let _ = step_all_scrollviews_inertia(&mut world, &mut inertia, 1.0 / 60.0, true, None);
        assert_eq!(inertia.axis_mut(sv).velocity, 0.0);

        let _ = world.despawn(sv);
        let _ = step_all_scrollviews_inertia(&mut world, &mut inertia, 1.0 / 60.0, false, None);
        assert!(!inertia.axes.contains_key(&sv));
    }
}
