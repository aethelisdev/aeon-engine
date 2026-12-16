// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless synchronization and deterministic FIFO flushing between [`UiRuntimeState`] and
//! `ae_scripting` (`UiReadCache` population + `UiScriptCommand` execution).

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{EntityGuid, UiDirtyFlags, UiElement, UiLayoutDirection, UiVirtualList};
use ae_scripting::{
    MAX_UI_FOCUS_PLAYERS, UiReadCache, UiScriptCommand, UiScriptEvent, UiScriptLayerKind,
    UiScriptValue, UiVirtualListSnapshot,
};
use ae_ui::core::dirty::DirtyReason;
use ae_ui::core::reflection::UiPropertyValue;
use ae_ui::core::virtual_list::UiVirtualListController;
use ae_ui::flow::{
    LocalPlayerId, UiActionEvent, UiActionExecutionContext, UiActionTrigger, UiLayerKind,
    UiScreenLifecycleEvent,
};
use ae_ui::reactive::animation::UiAnimPlayer;
use ae_ui::reactive::binding::{
    UiObservableCollection, UiObservableItem, UiPropertyPath, UiViewModelValue,
};

fn ui_prop_to_script(value: &UiPropertyValue) -> Option<UiScriptValue> {
    match value {
        UiPropertyValue::Bool(v) => Some(UiScriptValue::Bool(*v)),
        UiPropertyValue::Int(v) => Some(UiScriptValue::Int(*v)),
        UiPropertyValue::Float(v) => Some(UiScriptValue::Float(*v)),
        UiPropertyValue::Text(s) => Some(UiScriptValue::Text(s.clone())),
        UiPropertyValue::Color(c) => Some(UiScriptValue::Color(*c)),
        UiPropertyValue::Enum { name, .. } => Some(UiScriptValue::Text(name.clone())),
        _ => None,
    }
}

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
        UiScriptLayerKind::Popup | UiScriptLayerKind::Tooltip => UiLayerKind::Popup,
        UiScriptLayerKind::Modal => UiLayerKind::Modal,
        UiScriptLayerKind::Toast => UiLayerKind::Toast,
    }
}

fn push_vm_map_entries(
    cache: &mut UiReadCache,
    vm_name: &str,
    prefix: &str,
    map: &std::collections::BTreeMap<String, UiViewModelValue>,
) {
    for (key, entry) in map {
        let full = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match entry {
            UiViewModelValue::Scalar(prop) => {
                if let Some(sv) = ui_prop_to_script(prop) {
                    cache.push_vm_prop_unsorted(vm_name, &full, sv);
                }
            }
            UiViewModelValue::Collection(col) => {
                cache.push_collection_len_unsorted(vm_name, &full, col.len());
            }
            UiViewModelValue::Object(nested) => {
                push_vm_map_entries(cache, vm_name, &full, nested);
            }
        }
    }
}

/// Populates sorted capacity-retaining [`UiReadCache`] entries from `world` and `runtime`
/// prior to executing frame scripts.
pub fn populate_ui_read_cache(world: &World, runtime: &UiRuntimeState, cache: &mut UiReadCache) {
    cache.clear();
    for (vm_name, vm) in runtime.bindings.view_models() {
        push_vm_map_entries(cache, vm_name, "", vm.fields());
    }

    if let Some(flow) = &runtime.screen_flow {
        cache.set_screen_stack(flow.stack().iter().map(|e| e.screen_id.clone()));
    } else {
        cache.set_screen_stack(std::iter::empty());
    }

    cache.set_active_theme(&runtime.style_engine.theme().theme_id);
    cache.set_active_locale(runtime.localization.active_locale());

    for player in 0..MAX_UI_FOCUS_PLAYERS {
        let bits = runtime
            .focus
            .focused_entity(LocalPlayerId(player as u8))
            .map_or(0, |e| e.to_bits().get());
        cache.set_focused_entity(player, bits);
    }

    for (entity, list) in world.query::<(Entity, &UiVirtualList)>().iter() {
        cache.push_virtual_list_unsorted(
            entity.to_bits().get(),
            UiVirtualListSnapshot {
                total_count: list.item_count,
                visible_start: 0,
                visible_end: list.item_count,
            },
        );
    }
    for (entity, ctrl) in world.query::<(Entity, &UiVirtualListController)>().iter() {
        if !world.has::<UiVirtualList>(entity) {
            cache.push_virtual_list_unsorted(
                entity.to_bits().get(),
                UiVirtualListSnapshot {
                    total_count: ctrl.item_count(),
                    visible_start: 0,
                    visible_end: ctrl.item_count(),
                },
            );
        }
    }

    let registered_types = runtime.widget_registry.registered_types();
    for (entity, elem) in world.query::<(Entity, &UiElement)>().iter() {
        let bits = entity.to_bits().get();
        cache.push_widget_prop_unsorted(bits, "visible", UiScriptValue::Bool(elem.visible));
        for &widget_type in &registered_types {
            if let Ok(descriptors) = runtime.widget_registry.list_props(widget_type) {
                for desc in descriptors {
                    if let Ok(val) =
                        runtime
                            .widget_registry
                            .get_prop(world, entity, widget_type, desc.name)
                        && let Some(sv) = ui_prop_to_script(&val)
                    {
                        cache.push_widget_prop_unsorted(bits, desc.name, sv);
                    }
                }
            }
        }
    }

    cache.finish_populate();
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
        } => {
            if let Some(clip) = runtime.anim_clips.get(&clip_name).cloned() {
                runtime
                    .active_anims
                    .insert((entity_bits, clip_name), UiAnimPlayer::new(clip));
            }
        }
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
            apply_virtual_list_count(world, entity_bits, count);
        }
        UiScriptCommand::ScrollVirtualListTo { entity_bits, index } => {
            apply_virtual_list_scroll(world, entity_bits, index);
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
    let Some(flow) = runtime.screen_flow.as_mut() else {
        return;
    };
    op(flow);
    let events = flow.drain_events();
    let listeners: Vec<u64> = world
        .query::<(Entity, &ae_plugin_api::ScriptStack)>()
        .iter()
        .map(|(e, _)| e.to_bits().get())
        .collect();
    for ev in events {
        match ev {
            UiScreenLifecycleEvent::Activated { screen_id } => {
                for &listener_entity_bits in &listeners {
                    runtime
                        .pending_script_events
                        .push(UiScriptEvent::ScreenTransition {
                            listener_entity_bits,
                            route: screen_id.clone(),
                            entered: true,
                        });
                }
            }
            UiScreenLifecycleEvent::Deactivated { screen_id } => {
                for &listener_entity_bits in &listeners {
                    runtime
                        .pending_script_events
                        .push(UiScriptEvent::ScreenTransition {
                            listener_entity_bits,
                            route: screen_id.clone(),
                            entered: false,
                        });
                }
            }
            UiScreenLifecycleEvent::PreloadRequested { .. }
            | UiScreenLifecycleEvent::UnloadRequested { .. } => {}
        }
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
    if matches!(kind, UiLayerKind::Modal | UiLayerKind::Menu) {
        runtime.solve_primary_canvas(world);
        let _ = runtime
            .focus
            .enter_modal_trap(LocalPlayerId(0), root, world, &runtime.layout);
    }
}

fn apply_pop_layer(world: &World, runtime: &mut UiRuntimeState, entity_bits: u64) {
    let Some(root) = Entity::from_bits(entity_bits) else {
        return;
    };
    let removed = runtime.layers.remove_by_root(root);
    if removed > 0 {
        let _ = runtime.focus.on_layer_closed(
            LocalPlayerId(0),
            root,
            world,
            &runtime.layout,
            &runtime.layers,
        );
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
        if runtime.layout.is_empty() {
            runtime.solve_primary_canvas(world);
        }
        runtime
            .focus
            .set_focus(player, Some(ent), world, &runtime.layout, &runtime.layers)
    } else {
        prev
    };
    if prev != next {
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
    let _ = runtime.widget_registry.set_prop(
        world,
        ent,
        widget_type,
        prop_name,
        script_val_to_prop(value),
    );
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

fn apply_set_theme(world: &mut World, runtime: &mut UiRuntimeState, theme_name: &str) {
    if let Some(theme) = runtime.themes.get(theme_name).cloned()
        && runtime.style_engine.set_theme(theme).is_ok()
    {
        let _ = runtime.style_engine.apply_cascade_to_world(
            world,
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
            UiLayoutDirection::Ltr,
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
    }
}

fn apply_virtual_list_count(world: &mut World, entity_bits: u64, count: usize) {
    let Some(ent) = Entity::from_bits(entity_bits) else {
        return;
    };
    let _ = world.mutate::<UiVirtualList, _>(ent, |vl| {
        vl.item_count = count;
    });
    let _ = world.mutate::<UiVirtualListController, _>(ent, |ctrl| {
        ctrl.set_item_count(count);
    });
}

fn apply_virtual_list_scroll(world: &mut World, entity_bits: u64, item_index: usize) {
    let Some(ent) = Entity::from_bits(entity_bits) else {
        return;
    };
    let mut viewport_extent = 0.0_f32;
    let _ = world.mutate::<UiVirtualList, _>(ent, |vl| {
        viewport_extent = vl.viewport_extent;
        if vl.item_count == 0 {
            vl.scroll_offset = 0.0;
            return;
        }
        let clamped_idx = item_index.min(vl.item_count - 1);
        let stride = (vl.item_extent + vl.item_spacing).max(1.0);
        let cols = usize::try_from(vl.cross_axis_count.max(1)).unwrap_or(1);
        vl.scroll_offset = ((clamped_idx / cols) as f32) * stride;
    });
    let _ = world.mutate::<UiVirtualListController, _>(ent, |ctrl| {
        let extent = if viewport_extent > 0.0 {
            viewport_extent
        } else {
            100.0
        };
        ctrl.scroll_into_view(item_index, extent);
    });
}

fn apply_trigger_action(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    action_name: String,
) {
    runtime
        .recorded_action_triggers
        .push((entity_bits, action_name.clone()));

    let source_guid =
        Entity::from_bits(entity_bits).and_then(|ent| world.get_copied::<EntityGuid>(ent).ok());

    if let Some(mut flow) = runtime.screen_flow.take() {
        let mut ctx = UiActionExecutionContext {
            world,
            layout: &runtime.layout,
            layers: &runtime.layers,
            focus: &mut runtime.focus,
            screen_flow: &mut flow,
            bindings: &mut runtime.bindings,
            widget_registry: &runtime.widget_registry,
            feedback_queue: &mut runtime.feedback_queue,
            dirty_tracker: Some(&mut runtime.dirty_tracker),
        };
        let events = [UiActionEvent::new(source_guid, UiActionTrigger::Click)];
        let _ = runtime.action_executor.dispatch_events(&events, &mut ctx);
        runtime.screen_flow = Some(flow);
    }

    if entity_bits != 0 {
        runtime
            .pending_script_events
            .push(UiScriptEvent::ActionTriggered {
                entity_bits,
                action_name,
            });
    }
}
