// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live DOM pointer/hover routing, interactive atomic & composite widget activation, mouse wheel
//! scrolling, `UiActionRouter` + `HoldToConfirm` evaluation, preload VRAM accounting, and
//! `UiScriptEvent` emission (`Click`, `ValueChanged`, `Submit`, `DragEvent`, `VirtualListBindItem`).

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Parent, UiButton, UiCheckbox, UiContextMenu, UiRadialMenu, UiRadioOption, UiSlider,
    UiSpinBox, UiTextInput, UiTooltip, UiTreeView,
};
#[cfg(feature = "scripting")]
use ae_scripting::{UiScriptEvent, UiScriptValue};
use ae_ui::flow::{
    LocalPlayerId, UiActionEvent, UiActionExecutionContext, UiActionTrigger, UiEventKind,
};
use ae_ui::reactive::animation::UiAnimPlayer;
use ae_ui::widgets::{
    AtomicWidgetCommand, AtomicWidgetInteractionContext, UiColorPickerSubtree, UiDropdownSubtree,
    UiKeybindSubtree, UiTableSubtree, UiTabsSubtree, UiTreeViewSubtree, begin_keybind_listen,
    dispatch_atomic_widget_command, open_context_menu, open_radial_menu, select_dropdown_option,
    select_tab_index, set_dropdown_open, sort_table_column, step_tooltip_hover,
    sync_color_picker_from_child, toggle_treeview_node,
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
                    if let Some(target) = find_context_menu_target(world, ent) {
                        let _ = open_context_menu(
                            world,
                            target,
                            pointer_pos,
                            &mut runtime.layers,
                            LocalPlayerId(player),
                            Some(&mut runtime.dirty_tracker),
                        );
                    } else if let Some(target) = find_radial_menu_target(world, ent) {
                        let _ = open_radial_menu(
                            world,
                            target,
                            &mut runtime.layers,
                            LocalPlayerId(player),
                            Some(&mut runtime.dirty_tracker),
                        );
                    }
                }
                super::pointer_controls::handle_live_pointer_drag_controls(
                    world,
                    runtime,
                    Some(ent),
                    pointer_pos,
                    true,
                );
                dispatch_ui_pointer_action(
                    world,
                    runtime,
                    ent.to_bits().get(),
                    "pointer_down".to_owned(),
                );
            }
            UiEventKind::PointerUp { .. } => {
                super::pointer_controls::handle_live_pointer_drag_controls(
                    world,
                    runtime,
                    None,
                    pointer_pos,
                    false,
                );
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
    super::pointer_controls::emit_drag_script_events(runtime);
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

fn find_radial_menu_target(world: &World, start: Entity) -> Option<Entity> {
    let mut cur = Some(start);
    for _ in 0..16 {
        let ent = cur?;
        if world.has::<UiRadialMenu>(ent) {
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

pub(crate) fn forward_action_events(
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

pub(crate) fn emit_atomic_value_changed(
    world: &World,
    runtime: &mut UiRuntimeState,
    entity: Entity,
) {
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
    let parents = super::pointer_controls::collect_ancestor_hosts(world, child);
    for parent in parents.into_iter().flatten() {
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
            let _ =
                toggle_treeview_node(world, parent, id, Some(&mut runtime.dirty_tracker), events);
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
        if world.has::<UiColorPickerSubtree>(parent) {
            return;
        }
    }
    if super::pointer_controls::activate_extra_composite_children(world, runtime, child, events) {
        return;
    }
    let _ = world.has::<UiButton>(child);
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
