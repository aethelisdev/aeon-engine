// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless synchronization and deterministic FIFO flushing between [`UiRuntimeState`] and
//! `ae_scripting` (`UiReadCache` population + `UiScriptCommand` execution).

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{EntityGuid, UiDirtyFlags, UiElement, UiVirtualList};
use ae_scripting::{
    MAX_UI_FOCUS_PLAYERS, UiScriptCommand, UiScriptEvent, UiScriptLayerKind, UiScriptValue,
};
use ae_ui::core::dirty::DirtyReason;
use ae_ui::core::reflection::{UiPropWriteOutcome, UiPropertyValue};
use ae_ui::core::virtual_list::UiVirtualListController;
use ae_ui::flow::{
    LocalPlayerId, UiActionEvent, UiActionExecutionContext, UiActionTrigger, UiLayerKind,
};
use ae_ui::reactive::animation::UiAnimPlayer;
use ae_ui::reactive::binding::{UiObservableCollection, UiObservableItem, UiPropertyPath};

/// Propagates outside-click layer/popup dismissals back into authoritative [`UiRuntimeState`]
/// and `world`, then pushes the updated layer stack snapshot to `pass`.
pub fn sync_layer_stack_bidirectional(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    pass: &mut ae_ui::UnifiedRuntimeUiPass,
) {
    let (dismissed, popup_target) = pass.drain_dismissed_state();
    for layer_id in dismissed {
        if let Some(entry) = runtime.layers.pop_by_id(layer_id) {
            let _ = runtime.focus.on_layer_closed(
                entry.owner_player.unwrap_or(LocalPlayerId(0)),
                entry.root_entity,
                world,
                &runtime.layout,
                &runtime.layers,
            );
        }
    }
    if let Some(clicked) = popup_target {
        let _ = ae_ui::widgets::dismiss_popups_on_outside_click(
            world,
            &mut runtime.layers,
            LocalPlayerId(0),
            clicked,
            Some(&mut runtime.dirty_tracker),
        );
    }
    pass.sync_layer_stack(&runtime.layers);
}

/// Synchronizes hardware device prompts and isolated focus across all local player slots (`0..4`).
pub fn sync_all_players_focus(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    device_kind: ae_input::InputDeviceKind,
    pass: &ae_ui::UnifiedRuntimeUiPass,
) {
    let primary = pass.focused_entity_for_player(LocalPlayerId(0));
    runtime.sync_device_and_focus(world, device_kind, primary);
    for idx in 1..MAX_UI_FOCUS_PLAYERS {
        let player = LocalPlayerId(idx as u8);
        let target = pass.focused_entity_for_player(player);
        runtime.sync_focus_for_player(world, player, target);
    }
}

/// Maps a [`UiScriptValue`] to [`UiPropertyValue`].
fn script_val_to_prop(value: UiScriptValue) -> UiPropertyValue {
    match value {
        UiScriptValue::Bool(v) => UiPropertyValue::Bool(v),
        UiScriptValue::Int(v) => UiPropertyValue::Int(v),
        UiScriptValue::Float(v) => UiPropertyValue::Float(v),
        UiScriptValue::Text(s) => UiPropertyValue::Text(s),
        UiScriptValue::Color(c) => UiPropertyValue::Color(c),
        UiScriptValue::Vec2(v) => UiPropertyValue::Vec2(v),
        UiScriptValue::Vec3(v) => UiPropertyValue::Vec2([v[0], v[1]]),
    }
}

const fn map_layer_kind(layer: UiScriptLayerKind) -> UiLayerKind {
    match layer {
        UiScriptLayerKind::Game => UiLayerKind::Game,
        UiScriptLayerKind::Menu => UiLayerKind::Menu,
        UiScriptLayerKind::Overlay => UiLayerKind::Overlay,
        UiScriptLayerKind::Popup | UiScriptLayerKind::Tooltip => UiLayerKind::Popup,
        UiScriptLayerKind::Modal => UiLayerKind::Modal,
        UiScriptLayerKind::Toast => UiLayerKind::Toast,
    }
}

/// Drains FIFO [`UiScriptCommand`] mutations onto `runtime` and `world`, then propagates any
/// dirty ViewModel bindings onto bound ECS widgets in the same frame.
pub fn apply_ui_commands(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    commands: Vec<UiScriptCommand>,
) {
    if commands.is_empty() {
        return;
    }

    for cmd in commands {
        apply_single_ui_command(world, runtime, cmd);
    }

    let _ = runtime.bindings.evaluate(
        world,
        &runtime.widget_registry,
        Some(&mut runtime.dirty_tracker),
    );
}

fn apply_single_ui_command(world: &mut World, runtime: &mut UiRuntimeState, cmd: UiScriptCommand) {
    match cmd {
        UiScriptCommand::SetViewModelProp {
            vm_name,
            prop_path,
            value,
        } => apply_vm_set(runtime, &vm_name, &prop_path, value),
        UiScriptCommand::ClearCollection {
            vm_name,
            collection,
        } => {
            let vm = runtime.bindings.get_or_create_view_model_mut(&vm_name);
            let _ = vm.mutate_collection(&collection, UiObservableCollection::clear);
        }
        UiScriptCommand::PushCollectionItem {
            vm_name,
            collection,
            item_key,
            label,
            value,
        } => apply_collection_push(runtime, &vm_name, &collection, item_key, label, value),
        UiScriptCommand::RemoveCollectionItem {
            vm_name,
            collection,
            item_key,
        } => apply_collection_remove(runtime, &vm_name, &collection, &item_key),
        UiScriptCommand::SetCollectionCount {
            vm_name,
            collection,
            count,
        } => apply_collection_count(runtime, &vm_name, &collection, count),
        UiScriptCommand::PushScreen { route } => apply_screen_op(world, runtime, |flow| {
            let _ = flow.push(&route, None);
        }),
        UiScriptCommand::PopScreen => apply_screen_op(world, runtime, |flow| {
            let _ = flow.pop(None);
        }),
        UiScriptCommand::ReplaceTopScreen { route } => apply_screen_op(world, runtime, |flow| {
            let _ = flow.replace(&route, None);
        }),
        UiScriptCommand::PushLayer {
            entity_bits,
            layer,
            dismiss_outside,
        } => apply_push_layer(world, runtime, entity_bits, layer, dismiss_outside),
        UiScriptCommand::PopLayer { entity_bits } => apply_pop_layer(world, runtime, entity_bits),
        UiScriptCommand::SetFocus {
            player_index,
            entity_bits,
        } => apply_set_focus(world, runtime, player_index, entity_bits),
        UiScriptCommand::SetWidgetProp {
            entity_bits,
            widget_type,
            prop_name,
            value,
        } => apply_set_widget_prop(world, runtime, entity_bits, &widget_type, &prop_name, value),
        UiScriptCommand::SetVisible {
            entity_bits,
            visible,
        } => apply_set_visible(world, runtime, entity_bits, visible),
        UiScriptCommand::PlayAnim {
            entity_bits,
            clip_name,
        } => apply_play_anim(world, runtime, entity_bits, clip_name),
        UiScriptCommand::StopAnim {
            entity_bits,
            clip_name,
        } => {
            runtime.active_anims.remove(&(entity_bits, clip_name));
        }
        UiScriptCommand::SetTheme { theme_name } => apply_set_theme(world, runtime, &theme_name),
        UiScriptCommand::SetLocale { locale_code } => {
            apply_set_locale(world, runtime, &locale_code)
        }
        UiScriptCommand::SetVirtualListCount { entity_bits, count } => {
            apply_virtual_list_count(world, runtime, entity_bits, count);
        }
        UiScriptCommand::ScrollVirtualListTo { entity_bits, index } => {
            apply_virtual_list_scroll(world, runtime, entity_bits, index);
        }
        UiScriptCommand::TriggerAction {
            entity_bits,
            action_name,
        } => apply_trigger_action(world, runtime, entity_bits, action_name),
    }
}

fn apply_vm_set(
    runtime: &mut UiRuntimeState,
    vm_name: &str,
    prop_path: &str,
    value: UiScriptValue,
) {
    let vm = runtime.bindings.get_or_create_view_model_mut(vm_name);
    let prop = script_val_to_prop(value);
    if prop_path.contains('.') || prop_path.contains('[') {
        if let Ok(parsed) = UiPropertyPath::parse(prop_path) {
            let _ = vm.write_path(&parsed, prop);
        }
    } else {
        let _ = vm.set(prop_path, prop);
    }
}

fn apply_collection_push(
    runtime: &mut UiRuntimeState,
    vm_name: &str,
    collection: &str,
    item_key: String,
    label: String,
    value: f32,
) {
    let item = UiObservableItem::new()
        .with_field("key", UiPropertyValue::Text(item_key))
        .with_field("label", UiPropertyValue::Text(label))
        .with_field(
            "value",
            UiPropertyValue::Float(if value.is_finite() { value } else { 0.0 }),
        );
    let vm = runtime.bindings.get_or_create_view_model_mut(vm_name);
    if vm
        .mutate_collection(collection, |c| c.push(item.clone()))
        .is_none()
    {
        vm.set_collection(collection, UiObservableCollection::from_items(vec![item]));
    }
}

fn apply_collection_remove(
    runtime: &mut UiRuntimeState,
    vm_name: &str,
    collection: &str,
    item_key: &str,
) {
    let vm = runtime.bindings.get_or_create_view_model_mut(vm_name);
    let _ = vm.mutate_collection(collection, |col| {
        if let Some(pos) = col.items().iter().position(
            |item| matches!(item.get("key"), Some(UiPropertyValue::Text(k)) if k == item_key),
        ) {
            let _ = col.remove(pos);
        }
    });
}

fn apply_collection_count(
    runtime: &mut UiRuntimeState,
    vm_name: &str,
    collection: &str,
    count: usize,
) {
    let vm = runtime.bindings.get_or_create_view_model_mut(vm_name);
    let resize = |col: &mut UiObservableCollection| {
        while col.len() > count {
            let _ = col.remove(col.len() - 1);
        }
        while col.len() < count {
            let idx = col.len();
            col.push(
                UiObservableItem::new()
                    .with_field("key", UiPropertyValue::Text(format!("item_{idx}"))),
            );
        }
    };
    if vm.mutate_collection(collection, resize).is_none() {
        let mut col = UiObservableCollection::new();
        resize(&mut col);
        vm.set_collection(collection, col);
    }
}

fn apply_screen_op(
    world: &World,
    runtime: &mut UiRuntimeState,
    op: impl FnOnce(&mut ae_ui::flow::UiScreenFlowController),
) {
    let events = {
        let Some(flow) = runtime.screen_flow.as_mut() else {
            return;
        };
        op(flow);
        flow.drain_events()
    };
    runtime.push_screen_lifecycle_events(world, events);
}

fn emit_focus_changed_events(
    runtime: &mut UiRuntimeState,
    player_index: u8,
    prev: Option<Entity>,
    next: Option<Entity>,
) {
    if prev == next {
        return;
    }
    if let Some(p) = prev {
        runtime
            .pending_script_events
            .push(UiScriptEvent::FocusChanged {
                entity_bits: p.to_bits().get(),
                focused: false,
                player_index,
            });
    }
    if let Some(n) = next {
        runtime
            .pending_script_events
            .push(UiScriptEvent::FocusChanged {
                entity_bits: n.to_bits().get(),
                focused: true,
                player_index,
            });
    }
}

fn apply_push_layer(
    world: &World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    layer: UiScriptLayerKind,
    dismiss_outside: bool,
) {
    let Some(root) = Entity::from_bits(entity_bits) else {
        return;
    };
    if !world.contains(root) {
        return;
    }
    let kind = map_layer_kind(layer);
    let _ = runtime
        .layers
        .push_layer(kind, root, Some(LocalPlayerId(0)), 0, dismiss_outside);
    runtime.layout_dirty = true;
    if matches!(kind, UiLayerKind::Modal | UiLayerKind::Menu) {
        let prev = runtime.focus.focused_entity(LocalPlayerId(0));
        runtime.ensure_layout_solved(world);
        let next = runtime
            .focus
            .enter_modal_trap(LocalPlayerId(0), root, world, &runtime.layout);
        emit_focus_changed_events(runtime, 0, prev, next);
    }
}

fn apply_pop_layer(world: &World, runtime: &mut UiRuntimeState, entity_bits: u64) {
    let Some(root) = Entity::from_bits(entity_bits) else {
        return;
    };
    let removed = runtime.layers.remove_by_root(root);
    if removed > 0 {
        runtime.layout_dirty = true;
        let prev = runtime.focus.focused_entity(LocalPlayerId(0));
        let next = runtime.focus.on_layer_closed(
            LocalPlayerId(0),
            root,
            world,
            &runtime.layout,
            &runtime.layers,
        );
        emit_focus_changed_events(runtime, 0, prev, next);
    }
}

fn apply_set_focus(
    world: &World,
    runtime: &mut UiRuntimeState,
    player_index: u8,
    entity_bits: u64,
) {
    if usize::from(player_index) >= MAX_UI_FOCUS_PLAYERS {
        return;
    }
    let player = LocalPlayerId(player_index);
    let prev = runtime.focus.focused_entity(player);
    let next = if entity_bits == 0 {
        runtime.focus.clear_focus(player);
        None
    } else if let Some(ent) = Entity::from_bits(entity_bits)
        && world.contains(ent)
    {
        runtime.ensure_layout_solved(world);
        runtime
            .focus
            .set_focus(player, Some(ent), world, &runtime.layout, &runtime.layers)
    } else {
        prev
    };
    emit_focus_changed_events(runtime, player_index, prev, next);
}

fn apply_set_widget_prop(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    widget_type: &str,
    prop_name: &str,
    value: UiScriptValue,
) {
    let Some(ent) = Entity::from_bits(entity_bits) else {
        return;
    };
    if !world.contains(ent) {
        return;
    }
    if let Ok(UiPropWriteOutcome::Changed {
        dirty_flags,
        dirty_reason,
    }) = runtime.widget_registry.set_prop(
        world,
        ent,
        widget_type,
        prop_name,
        script_val_to_prop(value),
    ) {
        if dirty_flags.layout_dirty {
            runtime.layout_dirty = true;
        }
        let _ = runtime
            .dirty_tracker
            .mark_dirty(world, ent, dirty_flags, dirty_reason);
    }
}

fn apply_set_visible(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    visible: bool,
) {
    let Some(ent) = Entity::from_bits(entity_bits) else {
        return;
    };
    let changed = world
        .mutate::<UiElement, _>(ent, |elem| {
            if elem.visible == visible {
                false
            } else {
                elem.visible = visible;
                true
            }
        })
        .unwrap_or(false);
    if changed {
        runtime.layout_dirty = true;
        let _ = runtime.dirty_tracker.mark_dirty(
            world,
            ent,
            UiDirtyFlags {
                layout_dirty: true,
                paint_dirty: true,
                ..Default::default()
            },
            DirtyReason::TransformChanged,
        );
    }
}

fn apply_play_anim(
    world: &World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    clip_name: String,
) {
    let Some(ent) = Entity::from_bits(entity_bits) else {
        return;
    };
    if !world.contains(ent) {
        return;
    }
    if let Some(clip) = runtime.anim_clips.get(&clip_name).cloned() {
        runtime
            .active_anims
            .insert((entity_bits, clip_name), UiAnimPlayer::new(clip));
    }
}

fn apply_set_theme(world: &mut World, runtime: &mut UiRuntimeState, theme_name: &str) {
    if let Some(theme) = runtime.themes.get(theme_name).cloned()
        && runtime.style_engine.set_theme(theme).is_ok()
    {
        let dir = ae_ui::core::layout_solver::resolve_primary_canvas_direction(world);
        let _ = runtime.style_engine.apply_cascade_to_world(
            world,
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
            dir,
        );
    }
}

fn apply_set_locale(world: &mut World, runtime: &mut UiRuntimeState, locale_code: &str) {
    if runtime.localization.set_active_locale(locale_code).is_ok() {
        let _ = runtime.localization.apply_to_world(
            world,
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
        );
        let _ = apply_locale_asset_overrides_to_world(world, runtime);
    }
}

/// Swaps [`ae_plugin_api::UiImage::sprite_id`] values matching registered locale asset overrides
/// to the active locale's target asset GUID and marks updated entities paint-dirty.
///
/// Returns the number of updated entities.
pub fn apply_locale_asset_overrides_to_world(
    world: &mut World,
    runtime: &mut UiRuntimeState,
) -> usize {
    if runtime.localization.asset_overrides().is_empty() {
        return 0;
    }
    let mut img_ents: Vec<Entity> = world
        .query::<(Entity, &ae_plugin_api::UiImage)>()
        .iter()
        .map(|(e, _)| e)
        .collect();
    img_ents.sort_by_key(|e| e.to_bits().get());
    let mut updated = 0usize;
    for ent in img_ents {
        let mut changed = false;
        let _ = world.mutate::<ae_plugin_api::UiImage, _>(ent, |img| {
            let Some(cur_id) = img.sprite_id else {
                return;
            };
            for entry in &runtime.localization.asset_overrides().overrides {
                let base_id = entry.base_asset.as_u128() as u64;
                let ov_id = entry.override_asset.as_u128() as u64;
                if cur_id == base_id || cur_id == ov_id {
                    let target = runtime
                        .localization
                        .resolve_localized_asset_guid(entry.base_asset)
                        .as_u128() as u64;
                    if cur_id != target {
                        img.sprite_id = Some(target);
                        changed = true;
                    }
                    break;
                }
            }
        });
        if changed {
            updated += 1;
            let _ = runtime.dirty_tracker.mark_dirty(
                world,
                ent,
                UiDirtyFlags {
                    paint_dirty: true,
                    ..Default::default()
                },
                DirtyReason::StyleChanged,
            );
        }
    }
    updated
}

fn apply_virtual_list_count(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    count: usize,
) {
    let Some(ent) = Entity::from_bits(entity_bits) else {
        return;
    };
    let mut mutated = world
        .mutate::<UiVirtualList, _>(ent, |vl| {
            vl.item_count = count;
        })
        .is_ok();
    mutated |= world
        .mutate::<UiVirtualListController, _>(ent, |ctrl| {
            ctrl.set_item_count(count);
        })
        .is_ok();
    if mutated {
        runtime.layout_dirty = true;
        let _ = runtime.dirty_tracker.mark_dirty(
            world,
            ent,
            UiDirtyFlags {
                layout_dirty: true,
                paint_dirty: true,
                ..Default::default()
            },
            DirtyReason::TransformChanged,
        );
    }
}

fn apply_virtual_list_scroll(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    item_index: usize,
) {
    let Some(ent) = Entity::from_bits(entity_bits) else {
        return;
    };
    let mut viewport_extent = 0.0_f32;
    let mut mutated = world
        .mutate::<UiVirtualList, _>(ent, |vl| {
            if vl.viewport_extent.is_finite() && vl.viewport_extent > 0.0 {
                viewport_extent = vl.viewport_extent;
            }
            if vl.item_count == 0 || !vl.item_extent.is_finite() || !vl.item_spacing.is_finite() {
                vl.scroll_offset = 0.0;
                return;
            }
            let clamped_idx = item_index.min(vl.item_count - 1);
            let stride = (vl.item_extent + vl.item_spacing).max(1.0);
            let cols = usize::try_from(vl.cross_axis_count.max(1)).unwrap_or(1);
            let total_rows = vl.item_count.div_ceil(cols);
            let content_extent = (total_rows as f32) * stride;
            let max_scroll = if viewport_extent > 0.0 {
                (content_extent - viewport_extent).max(0.0)
            } else {
                content_extent
            };
            vl.scroll_offset = (((clamped_idx / cols) as f32) * stride).clamp(0.0, max_scroll);
        })
        .is_ok();
    mutated |= world
        .mutate::<UiVirtualListController, _>(ent, |ctrl| {
            let extent = if viewport_extent > 0.0 {
                viewport_extent
            } else {
                100.0
            };
            ctrl.scroll_into_view(item_index, extent);
        })
        .is_ok();
    if mutated {
        let _ = runtime.dirty_tracker.mark_dirty(
            world,
            ent,
            UiDirtyFlags {
                layout_dirty: false,
                paint_dirty: true,
                ..Default::default()
            },
            DirtyReason::TransformChanged,
        );
    }
}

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

/// Dispatches any typed [`UiActionTrigger`] variant through [`UiActionGraphExecutor`],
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
    emit_focus_changed_events(runtime, 0, prev_focus, next_focus);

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

    if entity_bits != 0 {
        runtime
            .pending_script_events
            .push(UiScriptEvent::ActionTriggered {
                entity_bits,
                action_name: label,
            });
    }
}

fn apply_trigger_action(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    action_name: String,
) {
    dispatch_ui_pointer_action(world, runtime, entity_bits, action_name);
}
