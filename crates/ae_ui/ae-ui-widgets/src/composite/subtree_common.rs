// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared ECS helpers for pooled composite widget subtrees (style attachment, visibility toggle
//! with dirty tracking, and `ValueChanged` action event emission).

use ae_ecs::{Entity, World};
use ae_plugin_api::{EntityGuid, UiDirtyFlags, UiElement};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};
use ae_ui_reactive::style::UiStyleRef;

const LAYOUT_AND_PAINT: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    style_dirty: false,
    render_transform_dirty: false,
    semantics_dirty: false,
};

/// Attaches a default [`UiStyleRef`] onto `entity` if none is currently present.
pub(crate) fn ensure_host_style(
    world: &mut World,
    entity: Entity,
    element_type: &str,
    class: &str,
) {
    if !world.has::<UiStyleRef>(entity) {
        let _ = world.insert_one(entity, UiStyleRef::new(element_type).with_class(class));
    }
}

/// Updates `UiElement::visible` on `entity` and marks `LAYOUT_AND_PAINT` with
/// [`DirtyReason::HierarchyChanged`] when visibility actually changes.
pub(crate) fn set_visible(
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

/// Appends a [`UiActionTrigger::ValueChanged`] event carrying `entity`'s [`EntityGuid`].
pub(crate) fn emit_value_changed(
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
