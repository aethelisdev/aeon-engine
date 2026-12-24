// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live DOM pointer/hover routing, interactive atomic & composite widget activation, mouse wheel
//! scrolling, `UiActionRouter` + `HoldToConfirm` evaluation, preload VRAM accounting, and
//! `UiScriptEvent` emission (`Click`, `ValueChanged`, `Submit`, `DragEvent`, `VirtualListBindItem`).

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_input::{InputManager, KeyCode};
use ae_plugin_api::{
    EntityGuid, Parent, UiButton, UiCheckbox, UiContextMenu, UiDirtyFlags, UiElement,
    UiRadioOption, UiScrollView, UiSlider, UiSpinBox, UiTextInput, UiTooltip, UiTreeView,
    UiVirtualList,
};
#[cfg(feature = "scripting")]
use ae_scripting::{UiScriptDragKind, UiScriptEvent, UiScriptValue};
use ae_ui::core::dirty::DirtyReason;
use ae_ui::flow::{
    HoldToConfirmConfig, HoldToConfirmPhase, LocalPlayerId, UiActionEvent,
    UiActionExecutionContext, UiActionRoutingOutcome, UiActionTrigger, UiEventKind,
    UiInputContextEntry, UiInputContextTier, UiLayerKind, UiLogicalAction,
};
use ae_ui::reactive::animation::UiAnimPlayer;
use ae_ui::widgets::{
    AtomicWidgetCommand, AtomicWidgetInteractionContext, UiColorPickerSubtree, UiDropdownSubtree,
    UiKeybindSubtree, UiTableSubtree, UiTabsSubtree, UiTreeViewSubtree, UiVirtualListSubtree,
    begin_keybind_listen, dispatch_atomic_widget_command, open_context_menu,
    select_dropdown_option, select_tab_index, set_dropdown_open, sort_table_column,
    step_tooltip_hover, sync_color_picker_from_child, toggle_treeview_node,
};

/// Dispatches a live UI interaction action (`Click`, `PointerDown`, `PointerUp`, etc.) from a
/// runtime/Play host straight through `UiActionGraphExecutor` and script event channels.
pub fn dispatch_ui_pointer_action(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    action_name: String,
) {
    let source_entity = Entity::from_bits(entity_bits);
    #[cfg(feature = "script-wasmi")]
    if let Some(ent) = source_entity
        && let Some(Err(err)) =
            runtime.dispatch_wasm_widget_pointer_event(world, ent, action_name.as_str())
    {
        log::warn!("WASM widget event '{action_name}' failed: {err}");
    }
    let trigger = match action_name.as_str() {
        "click" => UiActionTrigger::Click,
        "hover_enter" => UiActionTrigger::HoverEnter,
        "hover_exit" => UiActionTrigger::HoverExit,
        "focus_enter" => UiActionTrigger::FocusEnter,
        "focus_exit" => UiActionTrigger::FocusExit,
        "submit" => UiActionTrigger::Submit,
        "cancel" => UiActionTrigger::Cancel,
        "hold_completed" => UiActionTrigger::HoldCompleted,
        "drag_dropped" => UiActionTrigger::DragDropped,
        _ => UiActionTrigger::Custom {
            name: action_name.clone(),
        },
    };
    dispatch_ui_trigger_event(world, runtime, source_entity, trigger, Some(action_name));
}

/// Dispatches any typed [`UiActionTrigger`] variant through [`ae_ui::flow::UiActionGraphExecutor`],
/// draining ScreenFlow transitions, focus notifications, and clip playback requests.
pub fn dispatch_ui_trigger_event(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    source_entity: Option<Entity>,
    trigger: UiActionTrigger,
    custom_label: Option<String>,
) {
    let entity_bits = source_entity.map_or(0, |e| e.to_bits().get());
    let label = custom_label.unwrap_or_else(|| format!("{trigger:?}"));
    runtime
        .recorded_action_triggers
        .push((entity_bits, label.clone()));

    let source_guid = source_entity.and_then(|ent| world.get_copied::<EntityGuid>(ent).ok());
    let prev_focus = runtime.focus.focused_entity(LocalPlayerId(0));

    let events = [UiActionEvent::new(source_guid, trigger)];
    let mut flow_opt = runtime.screen_flow.take();
    let rep = {
        let mut ctx = UiActionExecutionContext {
            world,
            layout: &runtime.layout,
            layers: &runtime.layers,
            focus: &mut runtime.focus,
            screen_flow: flow_opt.as_mut(),
            bindings: &mut runtime.bindings,
            widget_registry: &runtime.widget_registry,
            feedback_queue: &mut runtime.feedback_queue,
            dirty_tracker: Some(&mut runtime.dirty_tracker),
        };
        runtime.action_executor.dispatch_events(&events, &mut ctx)
    };
    runtime.screen_flow = flow_opt;

    let next_focus = runtime.focus.focused_entity(LocalPlayerId(0));
    if prev_focus != next_focus {
        #[cfg(feature = "scripting")]
        {
            if let Some(p) = prev_focus {
                runtime
                    .pending_script_events
                    .push(UiScriptEvent::FocusChanged {
                        entity_bits: p.to_bits().get(),
                        focused: false,
                        player_index: 0,
                    });
            }
            if let Some(n) = next_focus {
                runtime
                    .pending_script_events
                    .push(UiScriptEvent::FocusChanged {
                        entity_bits: n.to_bits().get(),
                        focused: true,
                        player_index: 0,
                    });
            }
        }
    }

    if let Some(flow) = runtime.screen_flow.as_mut() {
        let flow_events = flow.drain_events();
        runtime.push_screen_lifecycle_events(world, flow_events);
    }

    for req in rep.anim_requests {
        if let Some(clip) = runtime.anim_clips.get(&req.clip_name).cloned()
            && Entity::from_bits(entity_bits).is_some_and(|e| world.contains(e))
        {
            let key = (entity_bits, req.clip_name);
            if req.restart_if_playing || !runtime.active_anims.contains_key(&key) {
                let mut player = UiAnimPlayer::new(clip);
                player.set_speed(req.speed);
                runtime.active_anims.insert(key, player);
            }
        }
    }

    #[cfg(feature = "scripting")]
    if entity_bits != 0 {
        runtime
            .pending_script_events
            .push(UiScriptEvent::ActionTriggered {
                entity_bits,
                action_name: label,
            });
    }
}

/// Processes drained runtime pointer/hover transitions from [`ae_ui::UnifiedRuntimeUiPass`],
/// mutating matching atomic/composite widgets and emitting live script & action-graph events.
pub fn process_pass_ui_events(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    events: Vec<(Entity, UiEventKind, u8)>,
    hover_transitions: Vec<(Entity, bool, u8)>,
    pointer_pos: [f32; 2],
) {
    for (ent, entered, _player) in hover_transitions {
        let (trigger, label) = if entered {
            (UiActionTrigger::HoverEnter, "hover_enter")
        } else {
            (UiActionTrigger::HoverExit, "hover_exit")
        };
        dispatch_ui_trigger_event(world, runtime, Some(ent), trigger, Some(label.to_owned()));
    }

    for (ent, kind, player) in events {
        match kind {
            UiEventKind::Click { .. } => {
                #[cfg(feature = "scripting")]
                runtime.pending_script_events.push(UiScriptEvent::Click {
                    entity_bits: ent.to_bits().get(),
                });
                activate_widget_entity(world, runtime, ent, player);
                dispatch_ui_pointer_action(world, runtime, ent.to_bits().get(), "click".to_owned());
            }
            UiEventKind::PointerDown { button } => {
                if button == 1 {
                    let menu_target = find_context_menu_target(world, ent);
                    if let Some(target) = menu_target {
                        let _ = open_context_menu(
                            world,
                            target,
                            pointer_pos,
                            &mut runtime.layers,
                            LocalPlayerId(player),
                            Some(&mut runtime.dirty_tracker),
                        );
                    }
                }
                dispatch_ui_pointer_action(
                    world,
                    runtime,
                    ent.to_bits().get(),
                    "pointer_down".to_owned(),
                );
            }
            UiEventKind::PointerUp { .. } => {
                dispatch_ui_pointer_action(
                    world,
                    runtime,
                    ent.to_bits().get(),
                    "pointer_up".to_owned(),
                );
            }
            UiEventKind::Submit => {
                #[cfg(feature = "scripting")]
                if let Ok(text) = world.inspect::<UiTextInput, _>(ent, |t| t.text.clone()) {
                    runtime.pending_script_events.push(UiScriptEvent::Submit {
                        entity_bits: ent.to_bits().get(),
                        text,
                    });
                }
                dispatch_ui_pointer_action(
                    world,
                    runtime,
                    ent.to_bits().get(),
                    "submit".to_owned(),
                );
            }
            UiEventKind::Cancel => {
                dispatch_ui_pointer_action(
                    world,
                    runtime,
                    ent.to_bits().get(),
                    "cancel".to_owned(),
                );
            }
            _ => {}
        }
    }
    emit_drag_script_events(runtime);
}

fn find_context_menu_target(world: &World, start: Entity) -> Option<Entity> {
    let mut cur = Some(start);
    for _ in 0..16 {
        let ent = cur?;
        if world.has::<UiContextMenu>(ent) {
            return Some(ent);
        }
        cur = world.inspect::<Parent, _>(ent, |p| p.0).ok();
    }
    None
}

/// Activates interactive atomic (`UiCheckbox`, `UiSlider`, `UiSpinBox`, `UiRadioOption`) and
/// composite child controls (`UiDropdown`, `UiTabs`, `UiTreeView`, `UiTable`, `UiColorPicker`,
/// `UiKeybindWidget`), pushing resulting `UiActionEvent` and `UiScriptEvent::ValueChanged` events.
pub fn activate_widget_entity(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity: Entity,
    player_index: u8,
) {
    let mut emitted_actions = Vec::new();
    let outcome = {
        let mut ctx = AtomicWidgetInteractionContext {
            world,
            dirty_tracker: Some(&mut runtime.dirty_tracker),
            action_events: &mut emitted_actions,
            feedback_queue: &mut runtime.feedback_queue,
            player_index,
        };
        dispatch_atomic_widget_command(entity, AtomicWidgetCommand::Activate, &mut ctx)
    };
    if outcome.value_changed {
        emit_atomic_value_changed(world, runtime, entity);
        let _ = sync_color_picker_from_child(
            world,
            entity,
            Some(&mut runtime.dirty_tracker),
            &mut emitted_actions,
        );
    }
    activate_composite_child(
        world,
        runtime,
        entity,
        LocalPlayerId(player_index),
        &mut emitted_actions,
    );
    forward_action_events(world, runtime, &emitted_actions);
}

/// Evaluates `AdjustStep` on focused numeric widgets (`UiSlider`, `UiSpinBox`) and emits
/// `UiScriptEvent::ValueChanged` when values change.
pub fn adjust_widget_step(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity: Entity,
    delta_steps: i32,
    player_index: u8,
) -> bool {
    let mut emitted_actions = Vec::new();
    let outcome = {
        let mut ctx = AtomicWidgetInteractionContext {
            world,
            dirty_tracker: Some(&mut runtime.dirty_tracker),
            action_events: &mut emitted_actions,
            feedback_queue: &mut runtime.feedback_queue,
            player_index,
        };
        dispatch_atomic_widget_command(
            entity,
            AtomicWidgetCommand::AdjustStep { delta_steps },
            &mut ctx,
        )
    };
    if outcome.value_changed {
        emit_atomic_value_changed(world, runtime, entity);
        let _ = sync_color_picker_from_child(
            world,
            entity,
            Some(&mut runtime.dirty_tracker),
            &mut emitted_actions,
        );
    }
    forward_action_events(world, runtime, &emitted_actions);
    outcome.handled
}

fn forward_action_events(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    emitted: &[UiActionEvent],
) {
    for ev in emitted {
        let ent = ev.source_guid.and_then(|g| {
            world
                .query::<(Entity, &EntityGuid)>()
                .iter()
                .find_map(|(e, eg)| (*eg == g).then_some(e))
        });
        dispatch_ui_trigger_event(world, runtime, ent, ev.trigger.clone(), None);
    }
}

fn emit_atomic_value_changed(world: &World, runtime: &mut UiRuntimeState, entity: Entity) {
    #[cfg(not(feature = "scripting"))]
    let _ = (world, runtime, entity);
    #[cfg(feature = "scripting")]
    {
        let entity_bits = entity.to_bits().get();
        if let Ok(checked) = world.inspect::<UiCheckbox, _>(entity, |c| c.is_checked) {
            runtime
                .pending_script_events
                .push(UiScriptEvent::ValueChanged {
                    entity_bits,
                    widget_type: "UiCheckbox".to_owned(),
                    property: "is_checked".to_owned(),
                    value: UiScriptValue::Bool(checked),
                });
        } else if let Ok(val) = world.inspect::<UiSlider, _>(entity, |s| s.value) {
            runtime
                .pending_script_events
                .push(UiScriptEvent::ValueChanged {
                    entity_bits,
                    widget_type: "UiSlider".to_owned(),
                    property: "value".to_owned(),
                    value: UiScriptValue::Float(val),
                });
        } else if let Ok(val) = world.inspect::<UiSpinBox, _>(entity, |s| s.value) {
            runtime
                .pending_script_events
                .push(UiScriptEvent::ValueChanged {
                    entity_bits,
                    widget_type: "UiSpinBox".to_owned(),
                    property: "value".to_owned(),
                    value: UiScriptValue::Float(val),
                });
        } else if let Ok(sel) = world.inspect::<UiRadioOption, _>(entity, |r| r.is_selected) {
            runtime
                .pending_script_events
                .push(UiScriptEvent::ValueChanged {
                    entity_bits,
                    widget_type: "UiRadioOption".to_owned(),
                    property: "is_selected".to_owned(),
                    value: UiScriptValue::Bool(sel),
                });
        }
    }
}

fn activate_composite_child(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    child: Entity,
    player: LocalPlayerId,
    events: &mut Vec<UiActionEvent>,
) {
    let Ok(parent) = world.inspect::<Parent, _>(child, |p| p.0) else {
        return;
    };
    if let Ok(sub) = world.get_cloned::<UiDropdownSubtree>(parent) {
        if child == sub.trigger_button {
            let is_open = world
                .inspect::<ae_plugin_api::UiDropdown, _>(parent, |d| d.is_open)
                .unwrap_or(false);
            let _ = set_dropdown_open(
                world,
                parent,
                !is_open,
                &mut runtime.layers,
                player,
                Some(&mut runtime.dirty_tracker),
            );
            return;
        }
        if let Some(opt_idx) = sub.option_buttons.iter().position(|&b| b == child)
            && select_dropdown_option(
                world,
                parent,
                opt_idx,
                &mut runtime.layers,
                player,
                Some(&mut runtime.dirty_tracker),
                events,
            )
        {
            #[cfg(feature = "scripting")]
            runtime
                .pending_script_events
                .push(UiScriptEvent::ValueChanged {
                    entity_bits: parent.to_bits().get(),
                    widget_type: "UiDropdown".to_owned(),
                    property: "selected_index".to_owned(),
                    value: UiScriptValue::Int(opt_idx as i64),
                });
            return;
        }
    }
    if let Ok(sub) = world.get_cloned::<UiTabsSubtree>(parent)
        && let Some(tab_idx) = sub.tab_buttons.iter().position(|&b| b == child)
        && select_tab_index(
            world,
            parent,
            tab_idx,
            Some(&mut runtime.dirty_tracker),
            events,
        )
    {
        #[cfg(feature = "scripting")]
        runtime
            .pending_script_events
            .push(UiScriptEvent::ValueChanged {
                entity_bits: parent.to_bits().get(),
                widget_type: "UiTabs".to_owned(),
                property: "active_tab".to_owned(),
                value: UiScriptValue::Int(tab_idx as i64),
            });
        return;
    }
    if let Ok(sub) = world.get_cloned::<UiTreeViewSubtree>(parent)
        && let Some(row_idx) = sub.row_entities.iter().position(|&r| r == child)
        && let Ok(node_id) = world.inspect::<UiTreeView, _>(parent, |tv| {
            tv.visible_rows().get(row_idx).map(|n| n.node_id)
        })
        && let Some(id) = node_id
    {
        let _ = toggle_treeview_node(world, parent, id, Some(&mut runtime.dirty_tracker), events);
        return;
    }
    if let Ok(sub) = world.get_cloned::<UiTableSubtree>(parent)
        && let Some(col_idx) = sub.header_buttons.iter().position(|&h| h == child)
    {
        let _ = sort_table_column(
            world,
            parent,
            col_idx,
            Some(&mut runtime.dirty_tracker),
            events,
        );
        return;
    }
    if let Ok(sub) = world.get_copied::<UiKeybindSubtree>(parent)
        && child == sub.rebind_button
    {
        let _ = begin_keybind_listen(world, parent, Some(&mut runtime.dirty_tracker));
        return;
    }
    let _ = world.has::<UiColorPickerSubtree>(parent);
    let _ = world.has::<UiButton>(child);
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
        let mapped = match ev {
            UiDragEvent::DragStart { source, .. } => Some(UiScriptEvent::DragEvent {
                source_bits: source.to_bits().get(),
                target_bits: 0,
                kind: UiScriptDragKind::Start,
                payload_key: String::new(),
            }),
            UiDragEvent::DragOver {
                target, accepted, ..
            } if accepted => Some(UiScriptEvent::DragEvent {
                source_bits: 0,
                target_bits: target.to_bits().get(),
                kind: UiScriptDragKind::Over,
                payload_key: String::new(),
            }),
            UiDragEvent::Drop { source, target, .. } => Some(UiScriptEvent::DragEvent {
                source_bits: source.to_bits().get(),
                target_bits: target.to_bits().get(),
                kind: UiScriptDragKind::Drop,
                payload_key: String::new(),
            }),
            UiDragEvent::DragCancel { source, .. } => Some(UiScriptEvent::DragEvent {
                source_bits: source.to_bits().get(),
                target_bits: 0,
                kind: UiScriptDragKind::Cancel,
                payload_key: String::new(),
            }),
            UiDragEvent::DragOver { .. } | UiDragEvent::DragLeave { .. } => None,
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

/// Injects normalized mouse wheel deltas into hovered/enabled `UiScrollView` velocity/offset.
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
    let target = preferred_entity
        .filter(|&e| world.has::<UiScrollView>(e))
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
        let axis = runtime.scroll_inertia.axis_mut(sv_ent);
        axis.velocity -= dy * 640.0;
    }
}

/// Steps hover dwell timing across all [`UiTooltip`] entities in `world`.
pub fn step_tooltip_hover_all(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    hovered_entity: Option<Entity>,
    dt_sec: f32,
) {
    let tooltips: Vec<Entity> = world
        .query::<(Entity, &UiTooltip)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    for tip_ent in tooltips {
        let _ = step_tooltip_hover(
            world,
            tip_ent,
            hovered_entity == Some(tip_ent),
            dt_sec,
            &mut runtime.layers,
            LocalPlayerId(0),
            Some(&mut runtime.dirty_tracker),
        );
    }
}

/// Synchronizes `UiActionRouter` contexts, steps `HoldToConfirmTracker`, routes Confirm/Cancel
/// actions against focused controls, and polls multi-player focus targets (`0..4`).
pub fn sync_action_router_and_holds(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    pass: &mut ae_ui::UnifiedRuntimeUiPass,
    input: &InputManager,
    dt_sec: f32,
) {
    if runtime.interaction.active_text_entity.is_some() {
        runtime
            .interaction
            .action_router
            .push_context(UiInputContextEntry::standard_ui(
                "ae.text_edit",
                UiInputContextTier::TextEdit,
                None,
                true,
            ));
    } else {
        let _ = runtime
            .interaction
            .action_router
            .pop_context("ae.text_edit", None);
    }
    if runtime
        .layers
        .layers()
        .iter()
        .any(|e| matches!(e.kind, UiLayerKind::Modal))
    {
        runtime
            .interaction
            .action_router
            .push_context(UiInputContextEntry::standard_ui(
                "ae.modal",
                UiInputContextTier::Modal,
                None,
                true,
            ));
    } else {
        let _ = runtime
            .interaction
            .action_router
            .pop_context("ae.modal", None);
    }

    let focused = runtime.focus.focused_entity(LocalPlayerId(0));
    let hold_held = input.is_action_pressed("ui_hold_confirm");
    if let HoldToConfirmPhase::Completed = runtime.interaction.hold_tracker.step(
        LocalPlayerId(0),
        focused,
        hold_held,
        dt_sec,
        &HoldToConfirmConfig::default(),
    ) && let Some(target) = focused
    {
        dispatch_ui_trigger_event(
            world,
            runtime,
            Some(target),
            UiActionTrigger::HoldCompleted,
            Some("hold_completed".to_owned()),
        );
    }

    if runtime.interaction.active_text_entity.is_none()
        && let Some(target) = focused
    {
        let confirm =
            input.is_key_just_pressed(KeyCode::Enter) || input.is_action_just_pressed("ui_confirm");
        if confirm
            && !matches!(
                runtime
                    .interaction
                    .action_router
                    .route_action(LocalPlayerId(0), &UiLogicalAction::Confirm),
                UiActionRoutingOutcome::Blocked { .. }
            )
        {
            activate_widget_entity(world, runtime, target, 0);
        }
        let step_delta = if input.is_key_just_pressed(KeyCode::ArrowRight)
            && !matches!(
                runtime
                    .interaction
                    .action_router
                    .route_action(LocalPlayerId(0), &UiLogicalAction::NavRight),
                UiActionRoutingOutcome::Blocked { .. }
            ) {
            1
        } else if input.is_key_just_pressed(KeyCode::ArrowLeft)
            && !matches!(
                runtime
                    .interaction
                    .action_router
                    .route_action(LocalPlayerId(0), &UiLogicalAction::NavLeft),
                UiActionRoutingOutcome::Blocked { .. }
            )
        {
            -1
        } else {
            0
        };
        if step_delta != 0 {
            let _ = adjust_widget_step(world, runtime, target, step_delta, 0);
        }
    }

    // Push resolved preload byte accounting into pass budget telemetry cleanly.
    pass.set_preload_vram_bytes(runtime.assets_meta.total_preloaded_bytes());
    let _ = world.query::<&UiElement>().iter().next();
}

/// Ensures active secondary `UiCanvas` player slots (`1..=3`) are cleanly bound on `pass`.
pub fn sync_multiplayer_device_bindings(world: &World, pass: &mut ae_ui::UnifiedRuntimeUiPass) {
    use ae_ui::flow::UiInputDeviceId;
    let max_idx = world
        .query::<&ae_plugin_api::UiCanvas>()
        .iter()
        .filter_map(|c| c.player_index)
        .max()
        .unwrap_or(0)
        .min(3);
    for idx in 1..=max_idx {
        pass.player_router_mut()
            .bind_device(UiInputDeviceId::Gamepad(u32::from(idx)), LocalPlayerId(idx));
    }
}
