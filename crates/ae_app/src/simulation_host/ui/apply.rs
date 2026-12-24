// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless synchronization and deterministic FIFO flushing between [`UiRuntimeState`] and
//! `ae_scripting` (`UiReadCache` population + `UiScriptCommand` execution).

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiDirtyFlags, UiElement, UiVirtualList};
use ae_scripting::{
    MAX_UI_FOCUS_PLAYERS, UiScriptCommand, UiScriptEvent, UiScriptLayerKind, UiScriptValue,
};
use ae_ui::core::dirty::DirtyReason;
use ae_ui::core::reflection::{UiPropWriteOutcome, UiPropertyValue};
use ae_ui::core::virtual_list::UiVirtualListController;
use ae_ui::flow::{LocalPlayerId, UiLayerKind};
use ae_ui::reactive::animation::UiAnimPlayer;
use ae_ui::reactive::binding::{UiObservableCollection, UiObservableItem, UiPropertyPath};

/// Propagates outside-click layer/popup dismissals back into authoritative [`UiRuntimeState`]
/// and `world`, mirrors live `hovered`/`pressed`/`focused` [`UiInteractionState`] onto UI entities,
/// forwards pending dirty invalidations, and syncs the updated layer stack snapshot to `pass`.
pub fn sync_layer_stack_bidirectional(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    pass: &mut ae_ui::UnifiedRuntimeUiPass,
) {
    let (dismissed, popup_targets) = pass.drain_dismissed_state();
    // Run popup outside-click dismissal FIRST while active popup layer IDs remain in `runtime.layers`
    // so `UiDropdown`/`UiContextMenu`/`UiRadialMenu` subtrees close cleanly before `pop_by_id`.
    let mut restored_players = [false; MAX_UI_FOCUS_PLAYERS];
    for (player_idx, clicked) in popup_targets {
        let closed = ae_ui::widgets::dismiss_popups_on_outside_click(
            world,
            &mut runtime.layers,
            LocalPlayerId(player_idx),
            clicked,
            Some(&mut runtime.dirty_tracker),
        );
        if closed > 0 && usize::from(player_idx) < MAX_UI_FOCUS_PLAYERS {
            restored_players[usize::from(player_idx)] = true;
        }
    }
    for layer_id in dismissed {
        if let Some(entry) = runtime.layers.pop_by_id(layer_id) {
            let fallback_player = entry.owner_player.unwrap_or(LocalPlayerId(0));
            let _ = runtime.focus.on_layer_closed(
                fallback_player,
                entry.root_entity,
                world,
                &runtime.layout,
                &runtime.layers,
            );
            if usize::from(fallback_player.0) < MAX_UI_FOCUS_PLAYERS {
                restored_players[usize::from(fallback_player.0)] = true;
            }
        }
    }
    for (idx, needs_sync) in restored_players.into_iter().enumerate() {
        if needs_sync {
            let player = LocalPlayerId(idx as u8);
            pass.set_focused_entity_for_player(player, runtime.focus.focused_entity(player));
        }
    }

    let hovered = pass.hovered_entity();
    let pressed = pass.pressed_entity();
    let mut focused_per_player = [None; MAX_UI_FOCUS_PLAYERS];
    let mut focused_fold = 0u64;
    for (idx, slot) in focused_per_player.iter_mut().enumerate() {
        let ent = pass.focused_entity_for_player(LocalPlayerId(idx as u8));
        *slot = ent;
        focused_fold ^= ent.map_or(0, |e| e.to_bits().get().rotate_left((idx * 13) as u32));
    }
    let _bits = [
        hovered.map_or(0, |e| e.to_bits().get()),
        pressed.map_or(0, |e| e.to_bits().get()),
        focused_fold,
    ];
    runtime.assets_meta.last_interaction_cascade_bits = _bits;

    let mut updates: Vec<(Entity, bool, bool, bool, bool, bool)> = Vec::new();
    for (ent, _) in world.query::<(Entity, &UiElement)>().iter() {
        let is_h = hovered == Some(ent);
        let is_p = pressed == Some(ent);
        let is_f = focused_per_player.contains(&Some(ent));
        let (is_checked, is_disabled) = resolve_entity_checked_and_disabled(world, ent);
        if let Ok(existing) = world.get_copied::<ae_ui::reactive::UiInteractionState>(ent) {
            if existing.hovered != is_h
                || existing.pressed != is_p
                || existing.focused != is_f
                || existing.checked != is_checked
                || existing.disabled != is_disabled
            {
                updates.push((ent, is_h, is_p, is_f, is_checked, is_disabled));
            }
        } else if is_h || is_p || is_f || is_checked || is_disabled {
            updates.push((ent, is_h, is_p, is_f, is_checked, is_disabled));
        }
    }
    if !updates.is_empty() {
        for (ent, is_h, is_p, is_f, is_checked, is_disabled) in updates {
            if world.has::<ae_ui::reactive::UiInteractionState>(ent) {
                let _ = world.mutate::<ae_ui::reactive::UiInteractionState, _>(ent, |st| {
                    st.hovered = is_h;
                    st.pressed = is_p;
                    st.focused = is_f;
                    st.checked = is_checked;
                    st.disabled = is_disabled;
                });
            } else {
                let st = ae_ui::reactive::UiInteractionState {
                    hovered: is_h,
                    pressed: is_p,
                    focused: is_f,
                    checked: is_checked,
                    disabled: is_disabled,
                    ..Default::default()
                };
                let _ = world.insert_one(ent, st);
            }
            let _ = runtime.dirty_tracker.mark_dirty(
                world,
                ent,
                UiDirtyFlags {
                    style_dirty: true,
                    paint_dirty: true,
                    ..UiDirtyFlags::clean()
                },
                DirtyReason::StyleChanged,
            );
        }
        let c_t0 = std::time::Instant::now();
        let dir = ae_ui::core::layout_solver::resolve_primary_canvas_direction(world);
        let _ = runtime.style_engine.apply_cascade_to_world(
            world,
            &runtime.widget_registry,
            Some(&mut runtime.dirty_tracker),
            dir,
        );
        runtime.assets_meta.last_style_cascade_us = c_t0.elapsed().as_secs_f64() * 1_000_000.0;
    }

    pass.sync_layer_stack(&runtime.layers);
    pass.sync_dirty_tracker_from(&mut runtime.dirty_tracker);
}

fn resolve_entity_checked_and_disabled(world: &World, ent: Entity) -> (bool, bool) {
    let checked = world
        .inspect::<ae_plugin_api::UiCheckbox, _>(ent, |c| c.is_checked)
        .unwrap_or_else(|_| {
            world
                .inspect::<ae_plugin_api::UiRadioOption, _>(ent, |r| r.is_selected)
                .unwrap_or(false)
        });
    let widget_enabled = world
        .inspect::<ae_plugin_api::UiButton, _>(ent, |w| w.is_enabled)
        .or_else(|_| world.inspect::<ae_plugin_api::UiRadioOption, _>(ent, |w| w.is_enabled))
        .or_else(|_| world.inspect::<ae_plugin_api::UiSpinBox, _>(ent, |w| w.is_enabled))
        .or_else(|_| world.inspect::<ae_plugin_api::UiTextInput, _>(ent, |w| w.is_enabled))
        .or_else(|_| world.inspect::<ae_plugin_api::UiDropdown, _>(ent, |w| w.is_enabled))
        .or_else(|_| world.inspect::<ae_plugin_api::UiTabs, _>(ent, |w| w.is_enabled))
        .or_else(|_| world.inspect::<ae_plugin_api::UiScrollBar, _>(ent, |w| w.is_enabled))
        .or_else(|_| world.inspect::<ae_plugin_api::UiSplitter, _>(ent, |w| w.is_enabled))
        .or_else(|_| world.inspect::<ae_plugin_api::UiVirtualJoystick, _>(ent, |w| w.is_enabled))
        .unwrap_or(true);
    let group_interactable = world
        .inspect::<ae_plugin_api::UiCanvasGroup, _>(ent, |g| g.interactable)
        .unwrap_or(true);
    (checked, !widget_enabled || !group_interactable)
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

fn apply_trigger_action(
    world: &mut World,
    runtime: &mut UiRuntimeState,
    entity_bits: u64,
    action_name: String,
) {
    super::widget_dispatch::dispatch_ui_pointer_action(world, runtime, entity_bits, action_name);
}
