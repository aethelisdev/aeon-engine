// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-lane intra-tick [`UiWriteShadow`] keeping write-then-read UI calls deterministic across
//! single-threaded and parallel worker execution (`1-Thread == N-Thread`).

use super::cache::{MAX_UI_FOCUS_PLAYERS, UiReadCache};
use super::commands::UiScriptCommand;
use super::types::UiScriptValue;
use crate::host_bridge::sorted_table::sorted_upsert;

#[derive(Debug, Clone, PartialEq, Eq)]
enum ScreenOp {
    Push(String),
    Pop,
    ReplaceTop(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CollectionOp {
    Clear,
    Push(String),
    Remove(String),
    SetCount(usize),
}

/// Per-lane sorted write-through shadow overlay tracking deferred [`UiScriptCommand`] effects
/// within the current tick (`clear()` retains backing capacity).
#[derive(Debug, Clone, Default)]
pub struct UiWriteShadow {
    vm_props: Vec<((String, String), UiScriptValue)>,
    collection_ops: Vec<((String, String), Vec<CollectionOp>)>,
    widget_props: Vec<((u64, String), UiScriptValue)>,
    virtual_list_counts: Vec<(u64, usize)>,
    screen_ops: Vec<ScreenOp>,
    theme_override: Option<String>,
    locale_override: Option<String>,
    focus_overrides: [Option<u64>; MAX_UI_FOCUS_PLAYERS],
}

impl UiWriteShadow {
    /// Clears all pending intra-tick shadow overrides while keeping backing heap capacities.
    pub fn clear(&mut self) {
        self.vm_props.clear();
        self.collection_ops.clear();
        self.widget_props.clear();
        self.virtual_list_counts.clear();
        self.screen_ops.clear();
        self.theme_override = None;
        self.locale_override = None;
        self.focus_overrides = [None; MAX_UI_FOCUS_PLAYERS];
    }

    /// Returns `true` when any ScreenFlow mutation was queued within this tick.
    #[must_use]
    pub fn has_screen_ops(&self) -> bool {
        !self.screen_ops.is_empty()
    }

    /// Records the intra-tick state effect of one queued [`UiScriptCommand`].
    pub fn record_command(&mut self, cmd: &UiScriptCommand) {
        match cmd {
            UiScriptCommand::SetViewModelProp {
                vm_name,
                prop_path,
                value,
            } => upsert_pair_str(&mut self.vm_props, vm_name, prop_path, value.clone()),
            UiScriptCommand::ClearCollection {
                vm_name,
                collection,
            } => self.push_col_op(vm_name, collection, CollectionOp::Clear),
            UiScriptCommand::PushCollectionItem {
                vm_name,
                collection,
                item_key,
                ..
            } => self.push_col_op(vm_name, collection, CollectionOp::Push(item_key.clone())),
            UiScriptCommand::RemoveCollectionItem {
                vm_name,
                collection,
                item_key,
            } => self.push_col_op(vm_name, collection, CollectionOp::Remove(item_key.clone())),
            UiScriptCommand::SetCollectionCount {
                vm_name,
                collection,
                count,
            } => self.push_col_op(vm_name, collection, CollectionOp::SetCount(*count)),
            UiScriptCommand::PushScreen { route } => {
                self.screen_ops.push(ScreenOp::Push(route.clone()));
            }
            UiScriptCommand::PopScreen => self.screen_ops.push(ScreenOp::Pop),
            UiScriptCommand::ReplaceTopScreen { route } => {
                self.screen_ops.push(ScreenOp::ReplaceTop(route.clone()));
            }
            UiScriptCommand::SetFocus {
                player_index,
                entity_bits,
            } => {
                if let Some(slot) = self.focus_overrides.get_mut(*player_index as usize) {
                    *slot = Some(*entity_bits);
                }
            }
            UiScriptCommand::SetWidgetProp {
                entity_bits,
                prop_name,
                value,
                ..
            } => {
                // "visible" belongs to UiElement (SetVisible), not reflected UiWidget properties.
                if prop_name != "visible" {
                    upsert_entity_str(
                        &mut self.widget_props,
                        *entity_bits,
                        prop_name,
                        value.clone(),
                    );
                }
            }
            UiScriptCommand::SetVisible {
                entity_bits,
                visible,
            } => upsert_entity_str(
                &mut self.widget_props,
                *entity_bits,
                "visible",
                UiScriptValue::Bool(*visible),
            ),
            UiScriptCommand::SetTheme { theme_name } => {
                self.theme_override = Some(theme_name.clone());
            }
            UiScriptCommand::SetLocale { locale_code } => {
                self.locale_override = Some(locale_code.clone());
            }
            UiScriptCommand::SetVirtualListCount { entity_bits, count } => {
                sorted_upsert(&mut self.virtual_list_counts, *entity_bits, *count);
            }
            UiScriptCommand::PushLayer { .. }
            | UiScriptCommand::PopLayer { .. }
            | UiScriptCommand::PlayAnim { .. }
            | UiScriptCommand::StopAnim { .. }
            | UiScriptCommand::ScrollVirtualListTo { .. }
            | UiScriptCommand::TriggerAction { .. } => {}
        }
    }

    fn push_col_op(&mut self, vm_name: &str, collection: &str, op: CollectionOp) {
        match self.collection_ops.binary_search_by(|((vm, col), _)| {
            vm.as_str().cmp(vm_name).then(col.as_str().cmp(collection))
        }) {
            Ok(idx) => {
                if matches!(op, CollectionOp::Clear | CollectionOp::SetCount(_)) {
                    self.collection_ops[idx].1.clear();
                }
                self.collection_ops[idx].1.push(op);
            }
            Err(idx) => self.collection_ops.insert(
                idx,
                ((vm_name.to_string(), collection.to_string()), vec![op]),
            ),
        }
    }

    /// Reads shadowed ViewModel property override `(vm_name, prop_path)`.
    #[must_use]
    pub fn vm_prop(&self, vm_name: &str, prop_path: &str) -> Option<&UiScriptValue> {
        let idx = self
            .vm_props
            .binary_search_by(|((vm, prop), _)| {
                vm.as_str().cmp(vm_name).then(prop.as_str().cmp(prop_path))
            })
            .ok()?;
        Some(&self.vm_props[idx].1)
    }

    /// Computes shadowed collection length layered accurately by key over optional `cache`.
    #[must_use]
    pub fn collection_len(
        &self,
        vm_name: &str,
        collection: &str,
        cache: Option<&UiReadCache>,
    ) -> Option<usize> {
        let idx = self
            .collection_ops
            .binary_search_by(|((vm, col), _)| {
                vm.as_str().cmp(vm_name).then(col.as_str().cmp(collection))
            })
            .ok()?;
        let mut keys: Vec<String> = cache
            .and_then(|c| c.collection_keys(vm_name, collection))
            .map(<[String]>::to_vec)
            .unwrap_or_default();
        for op in &self.collection_ops[idx].1 {
            match op {
                CollectionOp::Clear => keys.clear(),
                CollectionOp::Push(k) => keys.push(k.clone()),
                CollectionOp::Remove(k) => {
                    if let Some(pos) = keys.iter().position(|existing| existing == k) {
                        keys.remove(pos);
                    }
                }
                CollectionOp::SetCount(target) => {
                    if *target < keys.len() {
                        keys.truncate(*target);
                    } else {
                        for i in keys.len()..*target {
                            keys.push(format!("item_{i}"));
                        }
                    }
                }
            }
        }
        Some(keys.len())
    }

    /// Reads shadowed widget property override `(entity_bits, prop_name)`.
    #[must_use]
    pub fn widget_prop(&self, entity_bits: u64, prop_name: &str) -> Option<&UiScriptValue> {
        let idx = self
            .widget_props
            .binary_search_by(|((e, prop), _)| {
                e.cmp(&entity_bits).then(prop.as_str().cmp(prop_name))
            })
            .ok()?;
        Some(&self.widget_props[idx].1)
    }

    /// Computes effective ScreenFlow stack combining `cache` validation/blocking rules and
    /// intra-tick screen mutations.
    #[must_use]
    pub fn effective_screen_stack(&self, cache: Option<&UiReadCache>) -> Vec<String> {
        if let Some(c) = cache
            && !c.has_screen_flow()
        {
            return Vec::new();
        }
        let mut stack: Vec<String> = cache.map(|c| c.screen_stack().to_vec()).unwrap_or_default();
        if cache.is_some_and(UiReadCache::is_screen_blocked) {
            return stack;
        }
        for op in &self.screen_ops {
            match op {
                ScreenOp::Push(route) => {
                    if !route.is_empty() && cache.is_none_or(|c| c.is_known_screen(route)) {
                        stack.push(route.clone());
                    }
                }
                ScreenOp::Pop => {
                    if stack.len() > 1 {
                        stack.pop();
                    }
                }
                ScreenOp::ReplaceTop(route) => {
                    if !stack.is_empty()
                        && !route.is_empty()
                        && cache.is_none_or(|c| c.is_known_screen(route))
                    {
                        stack.pop();
                        stack.push(route.clone());
                    }
                }
            }
        }
        stack
    }

    /// Returns active theme override if set within this tick.
    #[must_use]
    pub fn theme_override(&self) -> Option<&str> {
        self.theme_override.as_deref()
    }

    /// Returns active locale override if set within this tick.
    #[must_use]
    pub fn locale_override(&self) -> Option<&str> {
        self.locale_override.as_deref()
    }

    /// Returns shadowed focused entity override for `player_index`.
    #[must_use]
    pub fn focused_entity(&self, player_index: usize) -> Option<u64> {
        self.focus_overrides.get(player_index).copied().flatten()
    }

    /// Returns shadowed virtual list row count override for `entity_bits`.
    #[must_use]
    pub fn virtual_list_count(&self, entity_bits: u64) -> Option<usize> {
        crate::host_bridge::sorted_table::sorted_get(&self.virtual_list_counts, &entity_bits)
    }
}

fn upsert_pair_str(
    table: &mut Vec<((String, String), UiScriptValue)>,
    k1: &str,
    k2: &str,
    val: UiScriptValue,
) {
    match table.binary_search_by(|((a, b), _)| a.as_str().cmp(k1).then(b.as_str().cmp(k2))) {
        Ok(idx) => table[idx].1 = val,
        Err(idx) => table.insert(idx, ((k1.to_string(), k2.to_string()), val)),
    }
}

fn upsert_entity_str(
    table: &mut Vec<((u64, String), UiScriptValue)>,
    entity_bits: u64,
    prop_name: &str,
    val: UiScriptValue,
) {
    match table.binary_search_by(|((e, p), _)| e.cmp(&entity_bits).then(p.as_str().cmp(prop_name)))
    {
        Ok(idx) => table[idx].1 = val,
        Err(idx) => table.insert(idx, ((entity_bits, prop_name.to_string()), val)),
    }
}
