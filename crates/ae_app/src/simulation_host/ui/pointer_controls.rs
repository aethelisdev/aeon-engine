// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live pointer drag updates (`UiSlider`, `UiScrollBar`, `UiSplitter`, `UiVirtualJoystick`),
//! popup/menu/toast/action-bar subtree activations, active [`UiKeybindWidget`] key capture,
//! and virtualized list navigation host lookup.

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_input::KeyCode;
use ae_plugin_api::{
    EntityGuid, Parent, UiActionBar, UiButton, UiContextMenu, UiDirtyFlags, UiElement,
    UiKeybindWidget, UiRadialMenu, UiScrollBar, UiScrollOrientation, UiScrollView, UiSlider,
    UiSplitter, UiSplitterOrientation, UiText, UiToast, UiVirtualJoystick, UiVirtualList,
};
#[cfg(feature = "scripting")]
use ae_scripting::{UiScriptDragKind, UiScriptEvent, UiScriptValue};
use ae_ui::core::dirty::DirtyReason;
use ae_ui::core::virtual_list::{
    UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation,
};
use ae_ui::flow::{
    LocalPlayerId, UiActionEvent, UiActionTrigger, UiDragPayload, UiDragPayloadKind,
    UiDropAcceptance, UiVirtualListNavHost,
};
use ae_ui::widgets::{
    KeybindCapture, UiActionBarSubtree, UiContextMenuSubtree, UiRadialMenuSubtree,
    UiScrollBarSubtree, UiSplitterSubtree, UiToastSubtree, UiVirtualJoystickSubtree,
    UiVirtualListSubtree, commit_keybind_capture, sync_color_picker_from_child,
    sync_joystick_subtree, sync_scrollbar_subtree, sync_splitter_subtree,
};

const PAINT_ONLY: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const LAYOUT_AND_PAINT: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

/// Collects the immediate parent and grandparent entities (up to 2 ancestor hops) so nested
/// composite subtree child buttons (`popup_panel` -> `dropdown`, `tab_bar` -> `tabs`, etc.)
/// resolve back to their owning composite widget entity cleanly.
pub(crate) fn collect_ancestor_hosts(world: &World, child: Entity) -> [Option<Entity>; 2] {
    let parent = world.inspect::<Parent, _>(child, |p| p.0).ok();
    let grandparent = parent.and_then(|p| world.inspect::<Parent, _>(p, |gp| gp.0).ok());
    [parent, grandparent]
}

/// Applies live pointer-drag updates while a `UiSlider`, `UiScrollBar`, `UiSplitter`, or
/// `UiVirtualJoystick` target is pressed, and recenters active joysticks on release.
pub fn handle_live_pointer_drag_controls(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    pressed_entity: Option<Entity>,
    pointer_pos: [f32; 2],
    is_pressed: bool,
) {
    if !pointer_pos[0].is_finite() || !pointer_pos[1].is_finite() {
        return;
    }
    if !is_pressed {
        recenter_released_joysticks(world, runtime);
        return;
    }
    let Some(target) = pressed_entity else {
        return;
    };
    runtime.ensure_layout_solved(world);
    let mut emitted_actions = Vec::new();
    update_dragged_slider(world, runtime, target, pointer_pos, &mut emitted_actions);
    update_dragged_scrollbar(world, runtime, target, pointer_pos, &mut emitted_actions);
    update_dragged_splitter(world, runtime, target, pointer_pos);
    update_dragged_joystick(world, runtime, target, pointer_pos);
    super::widget_dispatch::forward_action_events(world, runtime, &emitted_actions);
}

fn update_dragged_slider(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    target: Entity,
    pointer_pos: [f32; 2],
    emitted_actions: &mut Vec<UiActionEvent>,
) {
    let Ok(slider) = world.get_cloned::<UiSlider>(target) else {
        return;
    };
    let Some(node) = runtime.layout.get(target) else {
        return;
    };
    let width = node.rect.width();
    if width <= 1e-4 {
        return;
    }
    let norm = ((pointer_pos[0] - node.rect.min_x) / width).clamp(0.0, 1.0);
    let raw = slider.min + norm * (slider.max - slider.min);
    let stepped = if let Some(step) = slider.step
        && step > 0.0
    {
        (raw / step).round() * step
    } else {
        raw
    };
    let next_val = stepped.clamp(slider.min.min(slider.max), slider.min.max(slider.max));
    if (next_val - slider.value).abs() <= 1e-4 {
        return;
    }
    let _ = world.mutate::<UiSlider, _>(target, |s| s.value = next_val);
    let _ = runtime
        .dirty_tracker
        .mark_dirty(world, target, PAINT_ONLY, DirtyReason::StyleChanged);
    #[cfg(feature = "scripting")]
    runtime
        .pending_script_events
        .push(UiScriptEvent::ValueChanged {
            entity_bits: target.to_bits().get(),
            widget_type: "UiSlider".to_owned(),
            property: "value".to_owned(),
            value: UiScriptValue::Float(next_val),
        });
    let _ = sync_color_picker_from_child(
        world,
        target,
        Some(&mut runtime.dirty_tracker),
        emitted_actions,
    );
}

fn resolve_scrollbar_host(world: &World, target: Entity) -> Option<(Entity, UiScrollBarSubtree)> {
    if let Ok(sub) = world.get_copied::<UiScrollBarSubtree>(target) {
        return Some((target, sub));
    }
    for host in collect_ancestor_hosts(world, target).into_iter().flatten() {
        if let Ok(sub) = world.get_copied::<UiScrollBarSubtree>(host)
            && (target == sub.track_panel || target == sub.thumb_panel)
        {
            return Some((host, sub));
        }
    }
    None
}

fn update_dragged_scrollbar(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    target: Entity,
    pointer_pos: [f32; 2],
    emitted_actions: &mut Vec<UiActionEvent>,
) {
    let Some((bar_ent, sub)) = resolve_scrollbar_host(world, target) else {
        return;
    };
    let Ok(bar) = world.get_cloned::<UiScrollBar>(bar_ent) else {
        return;
    };
    if !bar.is_enabled {
        return;
    }
    let Some(rect) = runtime
        .layout
        .get(sub.track_panel)
        .or_else(|| runtime.layout.get(bar_ent))
        .map(|n| n.rect)
    else {
        return;
    };
    let norm = match bar.orientation {
        UiScrollOrientation::Vertical if rect.height() > 1e-4 => {
            ((pointer_pos[1] - rect.min_y) / rect.height()).clamp(0.0, 1.0)
        }
        UiScrollOrientation::Horizontal if rect.width() > 1e-4 => {
            ((pointer_pos[0] - rect.min_x) / rect.width()).clamp(0.0, 1.0)
        }
        _ => return,
    };
    let next_val = (bar.min + norm * (bar.max - bar.min)).clamp(bar.min, bar.max);
    if (next_val - bar.value).abs() <= 1e-4 {
        return;
    }
    let _ = world.mutate::<UiScrollBar, _>(bar_ent, |b| b.value = next_val);
    let _ = sync_scrollbar_subtree(world, bar_ent, Some(&mut runtime.dirty_tracker));
    let guid = world.get_copied::<EntityGuid>(bar_ent).ok();
    emitted_actions.push(UiActionEvent::new(
        guid,
        UiActionTrigger::ValueChanged {
            widget_type: "UiScrollBar".to_owned(),
            property: "value".to_owned(),
        },
    ));
    #[cfg(feature = "scripting")]
    runtime
        .pending_script_events
        .push(UiScriptEvent::ValueChanged {
            entity_bits: bar_ent.to_bits().get(),
            widget_type: "UiScrollBar".to_owned(),
            property: "value".to_owned(),
            value: UiScriptValue::Float(next_val),
        });
}

fn update_dragged_splitter(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    target: Entity,
    pointer_pos: [f32; 2],
) {
    let sp_ent = if world.has::<UiSplitter>(target) {
        target
    } else {
        let Some(host) = collect_ancestor_hosts(world, target)
            .into_iter()
            .flatten()
            .find(|&h| {
                world
                    .get_copied::<UiSplitterSubtree>(h)
                    .is_ok_and(|sub| sub.handle_panel == target)
            })
        else {
            return;
        };
        host
    };
    let Ok(sp) = world.get_cloned::<UiSplitter>(sp_ent) else {
        return;
    };
    if !sp.is_enabled {
        return;
    }
    let Some(rect) = runtime.layout.get(sp_ent).map(|n| n.rect) else {
        return;
    };
    let total = match sp.orientation {
        UiSplitterOrientation::Horizontal => rect.width(),
        UiSplitterOrientation::Vertical => rect.height(),
    };
    if total <= 1e-4 {
        return;
    }
    let raw_ratio = match sp.orientation {
        UiSplitterOrientation::Horizontal => (pointer_pos[0] - rect.min_x) / total,
        UiSplitterOrientation::Vertical => (pointer_pos[1] - rect.min_y) / total,
    };
    let min_ratio = (sp.min_first_px / total).clamp(0.05, 0.9);
    let max_ratio = (1.0 - (sp.min_second_px / total)).clamp(min_ratio, 0.95);
    let next_ratio = raw_ratio.clamp(min_ratio, max_ratio);
    if (next_ratio - sp.split_ratio).abs() <= 1e-4 {
        return;
    }
    let _ = world.mutate::<UiSplitter, _>(sp_ent, |s| s.split_ratio = next_ratio);
    let _ = sync_splitter_subtree(
        world,
        sp_ent,
        [rect.width(), rect.height()],
        Some(&mut runtime.dirty_tracker),
    );
}

fn update_dragged_joystick(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    target: Entity,
    pointer_pos: [f32; 2],
) {
    let stick_ent = if world.has::<UiVirtualJoystick>(target) {
        target
    } else {
        let Some(host) = collect_ancestor_hosts(world, target)
            .into_iter()
            .flatten()
            .find(|&h| {
                world
                    .get_copied::<UiVirtualJoystickSubtree>(h)
                    .is_ok_and(|sub| target == sub.base_panel || target == sub.knob_panel)
            })
        else {
            return;
        };
        host
    };
    let Ok(stick) = world.get_cloned::<UiVirtualJoystick>(stick_ent) else {
        return;
    };
    if !stick.is_enabled {
        return;
    }
    let base_target = world
        .get_copied::<UiVirtualJoystickSubtree>(stick_ent)
        .map_or(stick_ent, |s| s.base_panel);
    let Some(rect) = runtime
        .layout
        .get(base_target)
        .or_else(|| runtime.layout.get(stick_ent))
        .map(|n| n.rect)
    else {
        return;
    };
    let center = [
        (rect.min_x + rect.max_x) * 0.5,
        (rect.min_y + rect.max_y) * 0.5,
    ];
    let radius = stick.base_radius_px.max(1.0);
    let dx = (pointer_pos[0] - center[0]) / radius;
    let dy = (pointer_pos[1] - center[1]) / radius;
    let mag = (dx * dx + dy * dy).sqrt();
    let axis = if mag <= stick.deadzone_ratio {
        [0.0, 0.0]
    } else if mag > 1.0 {
        [dx / mag, dy / mag]
    } else {
        [dx, dy]
    };
    let _ = world.mutate::<UiVirtualJoystick, _>(stick_ent, |j| j.normalized_axis = axis);
    let _ = sync_joystick_subtree(world, stick_ent, Some(&mut runtime.dirty_tracker));
}

fn recenter_released_joysticks(world: &mut World, runtime: &mut UiRuntimeState) {
    let sticks: Vec<Entity> = world
        .query::<(Entity, &UiVirtualJoystick)>()
        .iter()
        .filter_map(|(e, j)| {
            (j.recenter_on_release && (j.normalized_axis[0] != 0.0 || j.normalized_axis[1] != 0.0))
                .then_some(e)
        })
        .collect();
    for ent in sticks {
        let _ = world.mutate::<UiVirtualJoystick, _>(ent, |j| {
            j.normalized_axis = [0.0, 0.0];
            j.active_pointer_id = None;
        });
        let _ = sync_joystick_subtree(world, ent, Some(&mut runtime.dirty_tracker));
    }
}

/// Handles clicks targeting `UiContextMenu`, `UiRadialMenu`, `UiToast`, and `UiActionBar`
/// child buttons (`item_buttons`, `sector_buttons`, `dismiss_button`, `slot_buttons`).
pub(crate) fn activate_extra_composite_children(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    child: Entity,
    events: &mut Vec<UiActionEvent>,
) -> bool {
    for parent in collect_ancestor_hosts(world, child).into_iter().flatten() {
        if let Ok(mut sub) = world.get_cloned::<UiContextMenuSubtree>(parent)
            && let Some(idx) = sub.item_buttons.iter().position(|&b| b == child)
            && let Ok(item_info) = world.inspect::<UiContextMenu, _>(parent, |m| {
                m.items
                    .get(idx)
                    .map(|it| (it.id.clone(), it.is_enabled && !it.is_separator))
            })
            && let Some((id, ready)) = item_info
            && ready
        {
            let _ = world.mutate::<UiContextMenu, _>(parent, |m| m.is_open = false);
            if let Some(lid) = sub.active_layer_id.take() {
                let _ = runtime.layers.pop_by_id(lid);
            }
            set_entity_visible(world, runtime, sub.popup_panel, false);
            let _ = world.insert_one(parent, sub);
            let guid = world.get_copied::<EntityGuid>(parent).ok();
            events.push(UiActionEvent::new(
                guid,
                UiActionTrigger::Custom { name: id },
            ));
            return true;
        }
        if let Ok(mut sub) = world.get_cloned::<UiRadialMenuSubtree>(parent)
            && let Some(idx) = sub.sector_buttons.iter().position(|&b| b == child)
            && let Ok(item_info) = world.inspect::<UiRadialMenu, _>(parent, |r| {
                r.items.get(idx).map(|it| (it.id.clone(), it.is_enabled))
            })
            && let Some((id, ready)) = item_info
            && ready
        {
            let _ = world.mutate::<UiRadialMenu, _>(parent, |r| r.is_open = false);
            if let Some(lid) = sub.active_layer_id.take() {
                let _ = runtime.layers.pop_by_id(lid);
            }
            set_entity_visible(world, runtime, sub.ring_panel, false);
            let _ = world.insert_one(parent, sub);
            let guid = world.get_copied::<EntityGuid>(parent).ok();
            events.push(UiActionEvent::new(
                guid,
                UiActionTrigger::Custom { name: id },
            ));
            return true;
        }
        if let Ok(mut sub) = world.get_copied::<UiToastSubtree>(parent)
            && child == sub.dismiss_button
        {
            let _ = world.mutate::<UiToast, _>(parent, |t| t.is_visible = false);
            if let Some(lid) = sub.active_layer_id.take() {
                let _ = runtime.layers.pop_by_id(lid);
            }
            set_entity_visible(world, runtime, sub.banner_panel, false);
            let _ = world.insert_one(parent, sub);
            let guid = world.get_copied::<EntityGuid>(parent).ok();
            events.push(UiActionEvent::new(
                guid,
                UiActionTrigger::Custom {
                    name: "toast_dismissed".to_owned(),
                },
            ));
            return true;
        }
        if let Ok(sub) = world.get_cloned::<UiActionBarSubtree>(parent)
            && let Some(idx) = sub.slot_buttons.iter().position(|&b| b == child)
            && let Ok(slot_info) = world.inspect::<UiActionBar, _>(parent, |bar| {
                bar.slots.get(idx).map(|s| {
                    (
                        s.action_name.clone(),
                        bar.is_enabled && s.is_enabled && s.cooldown_remaining_sec <= 0.0,
                    )
                })
            })
            && let Some((action_name, ready)) = slot_info
            && ready
        {
            let guid = world.get_copied::<EntityGuid>(parent).ok();
            events.push(UiActionEvent::new(
                guid,
                UiActionTrigger::Custom { name: action_name },
            ));
            return true;
        }
    }
    false
}

fn set_entity_visible(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity: Entity,
    visible: bool,
) {
    if world
        .mutate::<UiElement, _>(entity, |el| el.visible = visible)
        .is_ok()
    {
        let _ = runtime.dirty_tracker.mark_dirty(
            world,
            entity,
            LAYOUT_AND_PAINT,
            DirtyReason::HierarchyChanged,
        );
    }
}

/// Captures a newly pressed physical [`KeyCode`] into any listening [`UiKeybindWidget`].
///
/// Returns `true` when at least one listening widget consumed the key event.
pub fn capture_listening_keybinds(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    key: KeyCode,
) -> bool {
    let listening: Vec<Entity> = world
        .query::<(Entity, &UiKeybindWidget)>()
        .iter()
        .filter_map(|(e, kb)| kb.is_listening.then_some(e))
        .collect();
    if listening.is_empty() {
        return false;
    }
    let label = format!("{key:?}");
    let device = runtime.interaction.device_cursor_policy.active_device;
    let mut events = Vec::new();
    let mut consumed = false;
    for ent in listening {
        if commit_keybind_capture(
            world,
            ent,
            KeybindCapture {
                device,
                asset_key: label.as_str(),
                captured_label: label.as_str(),
            },
            &mut runtime.interaction.input_glyphs,
            Some(&mut runtime.dirty_tracker),
            &mut events,
        ) {
            consumed = true;
            #[cfg(feature = "scripting")]
            runtime
                .pending_script_events
                .push(UiScriptEvent::ValueChanged {
                    entity_bits: ent.to_bits().get(),
                    widget_type: "UiKeybindWidget".to_owned(),
                    property: "keyboard_binding".to_owned(),
                    value: UiScriptValue::Text(label.clone()),
                });
        }
    }
    super::widget_dispatch::forward_action_events(world, runtime, &events);
    consumed
}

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
    let extent = runtime
        .layout
        .get(list_ent)
        .map_or(vl.viewport_extent, |n| n.rect.height())
        .max(1.0);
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

/// Initiates or completes a Play-mode left-button drag-and-drop operation across hosts.
pub fn handle_pointer_drag_and_drop(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    player: LocalPlayerId,
    pressed: bool,
    hit_entity: Option<Entity>,
    logical_pos: [f32; 2],
) {
    if pressed {
        if let Some(hit) = hit_entity
            && world.has::<UiDropAcceptance>(hit)
        {
            let label = world
                .inspect::<UiButton, _>(hit, |b| b.text.clone())
                .or_else(|_| world.inspect::<UiText, _>(hit, |t| t.text.clone()))
                .unwrap_or_else(|_| format!("entity_{}", hit.to_bits().get()));
            let tag = world
                .inspect::<ae_ui::reactive::style::UiStyleRef, _>(hit, |s| {
                    s.classes
                        .first()
                        .cloned()
                        .unwrap_or_else(|| s.element_type.clone())
                })
                .unwrap_or_else(|_| "ui_drag".to_owned());
            runtime.interaction.begin_drag_press(
                player,
                UiDragPayload {
                    source_entity: hit,
                    kind: UiDragPayloadKind::EntityRef {
                        entity_bits: hit.to_bits().get(),
                    },
                    label,
                    tag,
                },
                logical_pos,
            );
        }
    } else if let Some((drop_target, _payload)) =
        runtime
            .interaction
            .release_drag_pointer(world, player, &mut runtime.feedback_queue)
    {
        #[cfg(feature = "scripting")]
        super::widget_dispatch::dispatch_ui_trigger_event(
            world,
            runtime,
            Some(drop_target),
            UiActionTrigger::DragDropped,
            Some("drag_dropped".to_owned()),
        );
        #[cfg(not(feature = "scripting"))]
        let _ = drop_target;
    }
}

/// Drains buffered drag-and-drop events into typed [`UiScriptEvent::DragEvent`] callbacks.
pub fn emit_drag_script_events(runtime: &mut UiRuntimeState) {
    #[cfg(not(feature = "scripting"))]
    {
        runtime.interaction.drag_events.clear();
    }
    #[cfg(feature = "scripting")]
    for ev in runtime.interaction.drag_events.drain(..) {
        use ae_ui::flow::UiDragEvent;
        let pkey = |player_idx: u8| {
            runtime
                .interaction
                .last_drag_payload_key
                .get(&player_idx)
                .cloned()
                .unwrap_or_default()
        };
        let mapped = match ev {
            UiDragEvent::DragStart { player, source, .. } => Some(UiScriptEvent::DragEvent {
                source_bits: source.to_bits().get(),
                target_bits: 0,
                kind: UiScriptDragKind::Start,
                payload_key: pkey(player.0),
            }),
            UiDragEvent::DragOver {
                player,
                target,
                accepted,
                ..
            } if accepted => Some(UiScriptEvent::DragEvent {
                source_bits: 0,
                target_bits: target.to_bits().get(),
                kind: UiScriptDragKind::Over,
                payload_key: pkey(player.0),
            }),
            UiDragEvent::Drop {
                player,
                source,
                target,
                ..
            } => Some(UiScriptEvent::DragEvent {
                source_bits: source.to_bits().get(),
                target_bits: target.to_bits().get(),
                kind: UiScriptDragKind::Drop,
                payload_key: pkey(player.0),
            }),
            UiDragEvent::DragCancel { player, source, .. } => Some(UiScriptEvent::DragEvent {
                source_bits: source.to_bits().get(),
                target_bits: 0,
                kind: UiScriptDragKind::Cancel,
                payload_key: pkey(player.0),
            }),
            UiDragEvent::DragLeave {
                previous_target, ..
            } => Some(UiScriptEvent::ActionTriggered {
                entity_bits: previous_target.to_bits().get(),
                action_name: "drag_leave".to_owned(),
            }),
            UiDragEvent::DragOver { .. } => None,
        };
        if let Some(item) = mapped {
            runtime.pending_script_events.push(item);
        }
    }
}

/// Emits [`UiScriptEvent::VirtualListBindItem`] callbacks whenever pooled `UiVirtualListSubtree`
/// row slots assign new dataset indices.
pub fn emit_virtual_list_bind_script_events(world: &World, runtime: &mut UiRuntimeState) {
    #[cfg(not(feature = "scripting"))]
    let _ = (world, runtime);
    #[cfg(feature = "scripting")]
    {
        let lists: Vec<(Entity, Vec<Entity>, Vec<Option<usize>>)> = world
            .query::<(Entity, &UiVirtualList, &UiVirtualListSubtree)>()
            .iter()
            .map(|(ent, _, sub)| (ent, sub.row_slots.clone(), sub.bound_item_indices.clone()))
            .collect();
        for (list_ent, slots, bound) in lists {
            let prev = runtime
                .assets_meta
                .virtual_list_slot_bindings
                .get(&list_ent)
                .cloned()
                .unwrap_or_default();
            if prev == bound {
                continue;
            }
            for (slot_idx, &item_idx_opt) in bound.iter().enumerate() {
                if prev.get(slot_idx).copied().flatten() == item_idx_opt {
                    continue;
                }
                if let (Some(data_index), Some(&slot_ent)) = (item_idx_opt, slots.get(slot_idx)) {
                    runtime
                        .pending_script_events
                        .push(UiScriptEvent::VirtualListBindItem {
                            list_entity_bits: list_ent.to_bits().get(),
                            item_entity_bits: slot_ent.to_bits().get(),
                            data_index,
                            data_key: format!("item_{data_index}"),
                        });
                }
            }
            runtime
                .assets_meta
                .virtual_list_slot_bindings
                .insert(list_ent, bound);
        }
    }
}

/// Injects horizontal and vertical mouse wheel deltas into hovered/enabled `UiScrollView`s.
pub fn apply_mouse_wheel_to_scrollviews(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    dx: f32,
    dy: f32,
    preferred_entity: Option<Entity>,
) {
    if (!dx.is_finite() || dx.abs() < 1e-4) && (!dy.is_finite() || dy.abs() < 1e-4) {
        return;
    }
    let find_enclosing_scrollview = |start: Entity| {
        let mut cur = Some(start);
        for _ in 0..16 {
            let ent = cur?;
            if world
                .inspect::<UiScrollView, _>(ent, |sv| sv.is_enabled)
                .unwrap_or(false)
            {
                return Some(ent);
            }
            cur = world.inspect::<Parent, _>(ent, |p| p.0).ok();
        }
        None
    };
    let target = preferred_entity
        .and_then(find_enclosing_scrollview)
        .or_else(|| {
            world
                .query::<(Entity, &UiScrollView)>()
                .iter()
                .find_map(|(e, sv)| sv.is_enabled.then_some(e))
        });
    let Some(sv_ent) = target else {
        return;
    };
    if runtime.reduce_motion {
        let mut changed = false;
        let _ = world.mutate::<UiScrollView, _>(sv_ent, |sv| {
            changed = sv.scroll_by([-dx * 48.0, -dy * 48.0]);
        });
        if changed {
            let _ = runtime.dirty_tracker.mark_dirty(
                world,
                sv_ent,
                UiDirtyFlags {
                    paint_dirty: true,
                    ..UiDirtyFlags::clean()
                },
                DirtyReason::TransformChanged,
            );
        }
    } else {
        if dx.abs() >= 1e-4 {
            let mut h_changed = false;
            let _ = world.mutate::<UiScrollView, _>(sv_ent, |sv| {
                h_changed = sv.scroll_by([-dx * 48.0, 0.0]);
            });
            if h_changed {
                let _ = runtime.dirty_tracker.mark_dirty(
                    world,
                    sv_ent,
                    UiDirtyFlags {
                        paint_dirty: true,
                        ..UiDirtyFlags::clean()
                    },
                    DirtyReason::TransformChanged,
                );
            }
        }
        let axis = runtime.scroll_inertia.axis_mut(sv_ent);
        axis.velocity -= dy * 640.0;
    }
}
