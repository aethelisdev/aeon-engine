// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Internal composition subtrees, synchronization helpers, and `UiLayerKind::Toast` presentation
//! management for [`UiScrollBar`], [`UiScrollView`], [`UiSplitter`], and [`UiToast`].

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiAnchor, UiButton, UiDirtyFlags, UiElement, UiPanel, UiScrollBar, UiScrollOrientation,
    UiScrollView, UiScrollVisibility, UiSplitter, UiSplitterOrientation, UiText, UiToast,
};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::input_feel::{ScrollAxisState, ScrollFeelConfig, ScrollStepOutcome};
use ae_ui_flow::layers::{LocalPlayerId, UiLayerKind, UiLayerStack};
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

/// Spawned internal composition nodes for [`UiScrollBar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiScrollBarSubtree {
    /// Background scrollbar rail (`UiPanel`, `.scrollbar-track`).
    pub track_panel: Entity,
    /// Proportionally sized draggable thumb (`UiPanel`, `.scrollbar-thumb`).
    pub thumb_panel: Entity,
}

/// Spawned internal composition nodes for [`UiScrollView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiScrollViewSubtree {
    /// Clipped viewport container (`UiPanel`, `.scrollview-viewport`).
    pub viewport_panel: Entity,
    /// Translated content root inside viewport (`.scrollview-content`).
    pub content_root: Entity,
    /// Embedded vertical [`UiScrollBar`] child (`.scrollview-vbar`).
    pub vertical_bar: Entity,
    /// Embedded horizontal [`UiScrollBar`] child (`.scrollview-hbar`).
    pub horizontal_bar: Entity,
}

/// Spawned internal composition nodes for [`UiSplitter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSplitterSubtree {
    /// First resizable pane container (`UiPanel`, `.splitter-first`).
    pub first_pane: Entity,
    /// Draggable separator handle bar (`UiPanel`, `.splitter-handle`).
    pub handle_panel: Entity,
    /// Second resizable pane container (`UiPanel`, `.splitter-second`).
    pub second_pane: Entity,
}

/// Spawned internal composition nodes for [`UiToast`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiToastSubtree {
    /// Topmost toast card (`UiPanel`, `.toast-banner`).
    pub banner_panel: Entity,
    /// Heading label (`UiText`, `.toast-title`).
    pub title_text: Entity,
    /// Body message label (`UiText`, `.toast-body`).
    pub body_text: Entity,
    /// Close button (`UiButton`, `.toast-dismiss`).
    pub dismiss_button: Entity,
    /// Active `UiLayerKind::Toast` layer ID while shown.
    pub active_layer_id: Option<u64>,
}

/// Spawns `UiScrollBar` rail + proportional thumb nodes with selector classes.
pub fn spawn_scrollbar_subtree(world: &mut World, entity: Entity) -> Option<UiScrollBarSubtree> {
    let bar = world.get_cloned::<UiScrollBar>(entity).ok()?;
    ensure_host_style(world, entity, "UiScrollBar", "scrollbar-root");

    let track_panel = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [12.0, 120.0])
        },
        UiPanel {
            background_color: bar.track_color,
            ..Default::default()
        },
        UiStyleRef::new("UiPanel").with_class("scrollbar-track"),
    ));
    let thumb_panel = world.spawn((
        Parent(track_panel),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [12.0, 30.0])
        },
        UiPanel {
            background_color: bar.thumb_color,
            ..Default::default()
        },
        UiStyleRef::new("UiPanel").with_class("scrollbar-thumb"),
    ));

    let sub = UiScrollBarSubtree {
        track_panel,
        thumb_panel,
    };
    let _ = world.insert_one(entity, sub);
    let _ = sync_scrollbar_subtree(world, entity, None);
    Some(sub)
}

/// Syncs thumb position and size inside [`UiScrollBarSubtree`] from [`UiScrollBar`] value/ratio.
pub fn sync_scrollbar_subtree(
    world: &mut World,
    entity: Entity,
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(bar) = world.get_cloned::<UiScrollBar>(entity) else {
        return false;
    };
    let Ok(sub) = world.get_copied::<UiScrollBarSubtree>(entity) else {
        return false;
    };
    let track_size = world
        .inspect::<UiElement, _>(sub.track_panel, |e| e.size_delta)
        .unwrap_or([12.0, 120.0]);
    let frac = bar.viewport_fraction.clamp(0.05, 1.0);
    let norm = if (bar.max - bar.min).abs() > 1e-4 {
        ((bar.value - bar.min) / (bar.max - bar.min)).clamp(0.0, 1.0)
    } else {
        0.0
    };

    if let Ok(thumb_el) = world.get_mut::<UiElement>(sub.thumb_panel) {
        match bar.orientation {
            UiScrollOrientation::Vertical => {
                let thumb_h = track_size[1] * frac;
                let travel = (track_size[1] - thumb_h).max(0.0);
                thumb_el.anchored_position = [0.0, travel * norm];
                thumb_el.size_delta = [track_size[0], thumb_h];
            }
            UiScrollOrientation::Horizontal => {
                let thumb_w = track_size[0] * frac;
                let travel = (track_size[0] - thumb_w).max(0.0);
                thumb_el.anchored_position = [travel * norm, 0.0];
                thumb_el.size_delta = [thumb_w, track_size[1]];
            }
        }
    }
    if let Some(t) = dirty {
        let _ = t.mark_dirty(
            world,
            sub.thumb_panel,
            LAYOUT_AND_PAINT,
            DirtyReason::TransformChanged,
        );
    }
    true
}

/// Spawns `UiScrollView` internal viewport, content container, and vertical/horizontal scrollbars.
pub fn spawn_scrollview_subtree(world: &mut World, entity: Entity) -> Option<UiScrollViewSubtree> {
    let sv = world.get_cloned::<UiScrollView>(entity).ok()?;
    ensure_host_style(world, entity, "UiScrollView", "scrollview-root");

    let viewport_panel = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], sv.viewport_size)
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("scrollview-viewport"),
    ));
    let content_root = world.spawn((
        Parent(viewport_panel),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], sv.content_size)
        },
        UiStyleRef::new("UiElement").with_class("scrollview-content"),
    ));
    let vertical_bar = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(
                UiAnchor::TopRight,
                [-12.0, 0.0],
                [12.0, sv.viewport_size[1]],
            )
        },
        UiScrollBar::new(UiScrollOrientation::Vertical, 0.0, 100.0),
        UiStyleRef::new("UiScrollBar").with_class("scrollview-vbar"),
    ));
    let horizontal_bar = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(
                UiAnchor::BottomLeft,
                [0.0, -12.0],
                [sv.viewport_size[0], 12.0],
            )
        },
        UiScrollBar::new(UiScrollOrientation::Horizontal, 0.0, 100.0),
        UiStyleRef::new("UiScrollBar").with_class("scrollview-hbar"),
    ));

    let sub = UiScrollViewSubtree {
        viewport_panel,
        content_root,
        vertical_bar,
        horizontal_bar,
    };
    let _ = world.insert_one(entity, sub);
    let _ = sync_scrollview_subtree(world, entity, None);
    Some(sub)
}

/// Syncs `UiScrollView` offset onto `content_root` and updates nested `UiScrollBar` ranges/visibility.
pub fn sync_scrollview_subtree(
    world: &mut World,
    entity: Entity,
    mut dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(sv) = world.get_cloned::<UiScrollView>(entity) else {
        return false;
    };
    let Ok(sub) = world.get_copied::<UiScrollViewSubtree>(entity) else {
        return false;
    };
    let max = sv.max_scroll_offset();
    if let Ok(content_el) = world.get_mut::<UiElement>(sub.content_root) {
        content_el.anchored_position = [-sv.scroll_offset[0], -sv.scroll_offset[1]];
    }

    let v_vis = match sv.vertical_bar {
        UiScrollVisibility::Auto => max[1] > 0.5,
        UiScrollVisibility::AlwaysVisible => true,
        UiScrollVisibility::Hidden => false,
    };
    let h_vis = match sv.horizontal_bar {
        UiScrollVisibility::Auto => max[0] > 0.5,
        UiScrollVisibility::AlwaysVisible => true,
        UiScrollVisibility::Hidden => false,
    };

    if let Ok(vb) = world.get_mut::<UiScrollBar>(sub.vertical_bar) {
        vb.max = max[1];
        vb.viewport_fraction = if sv.content_size[1] > 1e-4 {
            (sv.viewport_size[1] / sv.content_size[1]).clamp(0.05, 1.0)
        } else {
            1.0
        };
        let _ = vb.set_value_clamped(sv.scroll_offset[1]);
    }
    if let Ok(hb) = world.get_mut::<UiScrollBar>(sub.horizontal_bar) {
        hb.max = max[0];
        hb.viewport_fraction = if sv.content_size[0] > 1e-4 {
            (sv.viewport_size[0] / sv.content_size[0]).clamp(0.05, 1.0)
        } else {
            1.0
        };
        let _ = hb.set_value_clamped(sv.scroll_offset[0]);
    }

    set_visible(world, sub.vertical_bar, v_vis, dirty.as_deref_mut());
    set_visible(world, sub.horizontal_bar, h_vis, dirty.as_deref_mut());
    if let Some(t) = dirty {
        let _ = t.mark_dirty(
            world,
            sub.content_root,
            PAINT_ONLY,
            DirtyReason::TransformChanged,
        );
    }
    true
}

/// Descriptor bundling per-frame parameters for [`step_scrollview_inertia`].
#[derive(Debug, Clone, Copy)]
pub struct ScrollInertiaStep<'a> {
    /// Inertial decay, rubber-band, snap, and pull-to-refresh parameters.
    pub config: &'a ScrollFeelConfig,
    /// Fixed or variable frame delta time in seconds.
    pub dt_sec: f32,
    /// Optional sorted snap anchor offsets in logical pixels.
    pub snap_anchors: &'a [f32],
    /// When `true`, suppresses inertial coasting and snaps immediately.
    pub reduce_motion: bool,
}

/// Steps inertial, rubber-band, snap, and pull-to-refresh scrolling on a [`UiScrollView`] entity's
/// vertical axis and synchronizes the clamped offset onto its subtree.
pub fn step_scrollview_inertia(
    world: &mut World,
    entity: Entity,
    scroll_state: &mut ScrollAxisState,
    params: &ScrollInertiaStep<'_>,
    dirty: Option<&mut UiDirtyTracker>,
) -> ScrollStepOutcome {
    if let Ok(sv) = world.get_mut::<UiScrollView>(entity) {
        scroll_state.set_max_scroll(sv.max_scroll_offset()[1]);
    }
    let outcome = scroll_state.step(
        params.dt_sec,
        params.config,
        params.snap_anchors,
        params.reduce_motion,
    );
    if let Ok(sv) = world.get_mut::<UiScrollView>(entity) {
        let max_y = sv.max_scroll_offset()[1];
        sv.scroll_offset[1] = if scroll_state.offset.is_finite() {
            scroll_state.offset.clamp(0.0, max_y)
        } else {
            0.0
        };
        sv.velocity[1] = if scroll_state.velocity.is_finite() {
            scroll_state.velocity
        } else {
            0.0
        };
    }
    let _ = sync_scrollview_subtree(world, entity, dirty);
    outcome
}

/// Spawns `UiSplitter` first pane, handle bar, and second pane with selector classes.
pub fn spawn_splitter_subtree(
    world: &mut World,
    entity: Entity,
    total_size: [f32; 2],
) -> Option<UiSplitterSubtree> {
    let _ = world.get_cloned::<UiSplitter>(entity).ok()?;
    ensure_host_style(world, entity, "UiSplitter", "splitter-root");

    let first_pane = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], total_size)
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("splitter-first"),
    ));
    let handle_panel = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [6.0, total_size[1]])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("splitter-handle"),
    ));
    let second_pane = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], total_size)
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("splitter-second"),
    ));

    let sub = UiSplitterSubtree {
        first_pane,
        handle_panel,
        second_pane,
    };
    let _ = world.insert_one(entity, sub);
    let _ = sync_splitter_subtree(world, entity, total_size, None);
    Some(sub)
}

/// Positions and sizes `first_pane`, `handle_panel`, and `second_pane` using [`UiSplitter::resolve_pane_extents`].
pub fn sync_splitter_subtree(
    world: &mut World,
    entity: Entity,
    total_size: [f32; 2],
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(sp) = world.get_cloned::<UiSplitter>(entity) else {
        return false;
    };
    let Ok(sub) = world.get_copied::<UiSplitterSubtree>(entity) else {
        return false;
    };
    let total_axis = match sp.orientation {
        UiSplitterOrientation::Horizontal => total_size[0],
        UiSplitterOrientation::Vertical => total_size[1],
    };
    let (first_px, second_px) = sp.resolve_pane_extents(total_axis);
    let handle_px = sp.handle_thickness_px.max(0.0);

    match sp.orientation {
        UiSplitterOrientation::Horizontal => {
            set_rect(world, sub.first_pane, [0.0, 0.0], [first_px, total_size[1]]);
            set_rect(
                world,
                sub.handle_panel,
                [first_px, 0.0],
                [handle_px, total_size[1]],
            );
            set_rect(
                world,
                sub.second_pane,
                [first_px + handle_px, 0.0],
                [second_px, total_size[1]],
            );
        }
        UiSplitterOrientation::Vertical => {
            set_rect(world, sub.first_pane, [0.0, 0.0], [total_size[0], first_px]);
            set_rect(
                world,
                sub.handle_panel,
                [0.0, first_px],
                [total_size[0], handle_px],
            );
            set_rect(
                world,
                sub.second_pane,
                [0.0, first_px + handle_px],
                [total_size[0], second_px],
            );
        }
    }
    if let Ok(hp) = world.get_mut::<UiPanel>(sub.handle_panel) {
        hp.background_color = sp.handle_color;
    }
    if let Some(t) = dirty {
        for child in [sub.first_pane, sub.handle_panel, sub.second_pane] {
            let _ = t.mark_dirty(
                world,
                child,
                LAYOUT_AND_PAINT,
                DirtyReason::ConstraintChanged,
            );
        }
    }
    true
}

/// Spawns `UiToast` banner (`banner_panel`, `title_text`, `body_text`, `dismiss_button`) and
/// optionally mounts it atop [`UiLayerKind::Toast`].
pub fn spawn_toast_subtree(
    world: &mut World,
    entity: Entity,
    layers: Option<&mut UiLayerStack>,
    player: LocalPlayerId,
) -> Option<UiToastSubtree> {
    let toast = world.get_cloned::<UiToast>(entity).ok()?;
    ensure_host_style(world, entity, "UiToast", "toast-root");

    let banner_panel = world.spawn((
        Parent(entity),
        UiElement {
            visible: toast.is_visible,
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopRight, [-20.0, 20.0], [320.0, 72.0])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("toast-banner"),
    ));
    let title_text = world.spawn((
        Parent(banner_panel),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [12.0, 8.0], [260.0, 22.0])
        },
        UiText::new(toast.title, 15.0),
        UiStyleRef::new("UiText").with_class("toast-title"),
    ));
    let body_text = world.spawn((
        Parent(banner_panel),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [12.0, 34.0], [296.0, 30.0])
        },
        UiText::new(toast.message, 13.0),
        UiStyleRef::new("UiText").with_class("toast-body"),
    ));
    let dismiss_button = world.spawn((
        Parent(banner_panel),
        UiElement {
            visible: toast.dismissible,
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopRight, [-28.0, 8.0], [20.0, 20.0])
        },
        UiButton::new("X"),
        UiStyleRef::new("UiButton").with_class("toast-dismiss"),
    ));

    let active_layer_id = if toast.is_visible {
        layers.map(|stk| stk.push_layer(UiLayerKind::Toast, banner_panel, Some(player), 100, false))
    } else {
        None
    };

    let sub = UiToastSubtree {
        banner_panel,
        title_text,
        body_text,
        dismiss_button,
        active_layer_id,
    };
    let _ = world.insert_one(entity, sub);
    Some(sub)
}

/// Advances [`UiToast::tick`], automatically hiding and removing its `UiLayerKind::Toast` layer on
/// expiration.
pub fn step_toast_lifetime(
    world: &mut World,
    entity: Entity,
    dt_sec: f32,
    layers: &mut UiLayerStack,
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(expired) = world.mutate::<UiToast, _>(entity, |t| t.tick(dt_sec)) else {
        return false;
    };
    if !expired {
        return false;
    }
    if let Ok(mut sub) = world.get_copied::<UiToastSubtree>(entity) {
        if let Some(layer_id) = sub.active_layer_id.take() {
            let _ = layers.pop_by_id(layer_id);
        }
        set_visible(world, sub.banner_panel, false, dirty);
        let _ = world.insert_one(entity, sub);
    }
    true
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

fn set_rect(world: &mut World, entity: Entity, pos: [f32; 2], size: [f32; 2]) {
    if let Ok(el) = world.get_mut::<UiElement>(entity) {
        el.anchored_position = pos;
        el.size_delta = size;
    }
}
