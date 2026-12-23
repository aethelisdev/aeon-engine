// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime lifecycle synchronization for built-in composite ECS UI widget subtrees and
//! per-entity inertial `UiScrollView` axes.

use crate::composite_color_picker::{
    UiColorPickerSubtree, spawn_color_picker_subtree, sync_color_picker_to_subtree,
};
use crate::composite_container_subtrees::{
    ScrollInertiaStep, UiScrollBarSubtree, UiScrollViewSubtree, UiSplitterSubtree,
    spawn_scrollbar_subtree, spawn_scrollview_subtree, spawn_splitter_subtree,
    step_scrollview_inertia, sync_scrollbar_subtree, sync_scrollview_subtree,
    sync_splitter_subtree,
};
use crate::composite_device_subtrees::{
    UiVirtualJoystickSubtree, spawn_joystick_subtree, sync_joystick_subtree,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    UiColorPicker, UiElement, UiScrollBar, UiScrollView, UiSplitter, UiVirtualJoystick,
};
use ae_ui_core::{ScrollAxisState, ScrollFeelConfig, UiDirtyTracker};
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

/// Ensures built-in composite widgets have spawned internal subtrees and synchronizes their
/// current ECS component state downward into subtree nodes.
///
/// Returns the count of synchronized composite widgets.
pub fn sync_composite_subtrees(world: &mut World, mut dirty: Option<&mut UiDirtyTracker>) -> usize {
    let mut synced = 0usize;

    let scrollbars: Vec<Entity> = world
        .query::<(Entity, &UiScrollBar)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in scrollbars {
        if !world.has::<UiScrollBarSubtree>(ent) {
            let _ = spawn_scrollbar_subtree(world, ent);
        }
        if sync_scrollbar_subtree(world, ent, dirty.as_deref_mut()) {
            synced += 1;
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
        if sync_scrollview_subtree(world, ent, dirty.as_deref_mut()) {
            synced += 1;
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
        if sync_splitter_subtree(world, ent, sz, dirty.as_deref_mut()) {
            synced += 1;
        }
    }

    let pickers: Vec<Entity> = world
        .query::<(Entity, &UiColorPicker)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for ent in pickers {
        if !world.has::<UiColorPickerSubtree>(ent) {
            let _ = spawn_color_picker_subtree(world, ent);
        }
        if sync_color_picker_to_subtree(world, ent, dirty.as_deref_mut()) {
            synced += 1;
        }
    }

    let sticks: Vec<(Entity, f32)> = world
        .query::<(Entity, &UiVirtualJoystick)>()
        .iter()
        .map(|(e, s)| (e, s.base_radius_px))
        .collect();
    for (ent, _radius) in sticks {
        if !world.has::<UiVirtualJoystickSubtree>(ent) {
            let _ = spawn_joystick_subtree(world, ent);
        }
        if sync_joystick_subtree(world, ent, dirty.as_deref_mut()) {
            synced += 1;
        }
    }

    synced
}

/// Steps inertial scrolling on all active [`UiScrollView`] entities tracked inside `inertia`,
/// pruning despawned entities automatically.
///
/// Returns the number of scroll views whose offset or velocity changed this frame.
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

        let synced = sync_composite_subtrees(&mut world, None);
        assert!(synced >= 2);
        assert!(world.has::<UiScrollViewSubtree>(sv));
        assert!(world.has::<UiScrollBarSubtree>(bar));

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

        // Reduce motion snaps immediately without advancing coasting velocity.
        inertia.axis_mut(sv).velocity = 300.0;
        let _ = step_all_scrollviews_inertia(&mut world, &mut inertia, 1.0 / 60.0, true, None);
        assert_eq!(inertia.axis_mut(sv).velocity, 0.0);

        // Despawned entity is pruned automatically.
        let _ = world.despawn(sv);
        let _ = step_all_scrollviews_inertia(&mut world, &mut inertia, 1.0 / 60.0, false, None);
        assert!(!inertia.axes.contains_key(&sv));
    }
}
