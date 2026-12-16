// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Read-cache snapshot extraction populating [`ae_scripting::UiReadCache`] cleanly from
//! authoritative [`UiRuntimeState`] and [`World`] widget components prior to script execution.

use super::runtime::UiRuntimeState;
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiElement, UiVirtualList};
use ae_scripting::{MAX_UI_FOCUS_PLAYERS, UiReadCache, UiScriptValue, UiVirtualListSnapshot};
use ae_ui::core::reflection::UiPropertyValue;
use ae_ui::core::virtual_list::UiVirtualListController;
use ae_ui::flow::LocalPlayerId;
use ae_ui::reactive::binding::{UiObservableCollection, UiViewModelValue};
use std::collections::BTreeMap;

fn ui_prop_to_script(value: &UiPropertyValue) -> Option<UiScriptValue> {
    match value {
        UiPropertyValue::Bool(v) => Some(UiScriptValue::Bool(*v)),
        UiPropertyValue::Int(v) => Some(UiScriptValue::Int(*v)),
        UiPropertyValue::Float(v) => Some(UiScriptValue::Float(*v)),
        UiPropertyValue::Vec2(v) => Some(UiScriptValue::Vec2(*v)),
        UiPropertyValue::Text(s) => Some(UiScriptValue::Text(s.clone())),
        UiPropertyValue::Color(c) => Some(UiScriptValue::Color(*c)),
        UiPropertyValue::Enum { name, .. } => Some(UiScriptValue::Text(name.clone())),
        _ => None,
    }
}

fn push_vm_map_entries(
    cache: &mut UiReadCache,
    vm_name: &str,
    prefix: &str,
    map: &BTreeMap<String, UiViewModelValue>,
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
                push_collection_entries(cache, vm_name, &full, col)
            }
            UiViewModelValue::Object(nested) => {
                push_vm_map_entries(cache, vm_name, &full, nested);
            }
        }
    }
}

fn push_collection_entries(
    cache: &mut UiReadCache,
    vm_name: &str,
    full_path: &str,
    col: &UiObservableCollection,
) {
    let keys: Vec<String> = col
        .items()
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            if let Some(UiPropertyValue::Text(k)) = item.get("key") {
                k.clone()
            } else {
                format!("item_{idx}")
            }
        })
        .collect();
    cache.push_collection_keys_unsorted(vm_name, full_path, keys);
    cache.push_vm_prop_unsorted(
        vm_name,
        &format!("{full_path}.count"),
        UiScriptValue::Int(i64::try_from(col.len()).unwrap_or(i64::MAX)),
    );
    for (idx, item) in col.items().iter().enumerate() {
        for (fk, fv) in &item.fields {
            if let Some(sv) = ui_prop_to_script(fv) {
                cache.push_vm_prop_unsorted(vm_name, &format!("{full_path}[{idx}].{fk}"), sv);
            }
        }
    }
}

fn compute_virtual_visible_range(vl: &UiVirtualList) -> (usize, usize) {
    if vl.item_count == 0 {
        return (0, 0);
    }
    let stride = if vl.item_extent.is_finite() && vl.item_spacing.is_finite() {
        (vl.item_extent + vl.item_spacing).max(1.0)
    } else {
        1.0
    };
    let cols = usize::try_from(vl.cross_axis_count.max(1)).unwrap_or(1);
    let scroll = if vl.scroll_offset.is_finite() {
        vl.scroll_offset.max(0.0)
    } else {
        0.0
    };
    let first_row = (scroll / stride).floor() as usize;
    let visible_start = first_row.saturating_mul(cols).min(vl.item_count);
    let visible_end = if vl.viewport_extent.is_finite() && vl.viewport_extent > 0.0 {
        let vis_rows = ((vl.viewport_extent / stride).ceil() as usize).saturating_add(1);
        first_row
            .saturating_add(vis_rows)
            .saturating_mul(cols)
            .min(vl.item_count)
    } else {
        vl.item_count
    };
    (visible_start, visible_end)
}

fn populate_widget_snapshots(world: &World, runtime: &UiRuntimeState, cache: &mut UiReadCache) {
    for (entity, list) in world.query::<(Entity, &UiVirtualList)>().iter() {
        let (visible_start, visible_end) = compute_virtual_visible_range(list);
        cache.push_virtual_list_unsorted(
            entity.to_bits().get(),
            UiVirtualListSnapshot {
                total_count: list.item_count,
                visible_start,
                visible_end,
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

    let mut registered_types = runtime.widget_registry.registered_types();
    registered_types.sort_by_key(|&name| (name != "UiPanel", name));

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
        cache.set_screen_flow_meta(
            true,
            flow.is_input_blocked(),
            flow.asset().screens.iter().map(|s| s.screen_id.clone()),
        );
    } else {
        cache.set_screen_stack(std::iter::empty());
        cache.set_screen_flow_meta(false, false, std::iter::empty());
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

    populate_widget_snapshots(world, runtime, cache);
    cache.finish_populate();
}
