// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted read cache (`UiReadCache`) populated inside [`crate::ExtensionReadRegistry`]
//! and intra-callback shadow overlay resolvers (`0` steady-state `BTreeMap` node allocations).

use super::shadow::UiWriteShadow;
use super::types::UiScriptValue;
use crate::host_bridge::sorted_table::sorted_get;

/// Max local players indexed cleanly inside fixed-size UI focus snapshot array.
pub const MAX_UI_FOCUS_PLAYERS: usize = 4;

/// Cached virtual-list viewport assignment summary exposed cleanly to scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiVirtualListSnapshot {
    /// Total logical item count in the virtualized list.
    pub total_count: usize,
    /// First currently visible row index.
    pub visible_start: usize,
    /// Exclusive end visible row index.
    pub visible_end: usize,
}

/// Lock-free `Sync` read-only cache of runtime UI state published into [`crate::ExtensionReadRegistry`].
///
/// Stores sorted key-value slices retaining backing heap capacity across frames (`clear()` never
/// deallocates).
#[derive(Debug, Clone, Default)]
pub struct UiReadCache {
    vm_props: Vec<((String, String), UiScriptValue)>,
    collections: Vec<((String, String), Vec<String>)>,
    widget_props: Vec<((u64, String), UiScriptValue)>,
    virtual_lists: Vec<(u64, UiVirtualListSnapshot)>,
    screen_stack: Vec<String>,
    known_screens: Vec<String>,
    has_screen_flow: bool,
    screen_blocked: bool,
    active_theme: String,
    active_locale: String,
    focused_entities: [u64; MAX_UI_FOCUS_PLAYERS],
}

impl UiReadCache {
    /// Creates an empty [`UiReadCache`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all cached entries while keeping allocated backing vector capacities.
    pub fn clear(&mut self) {
        self.vm_props.clear();
        self.collections.clear();
        self.widget_props.clear();
        self.virtual_lists.clear();
        self.screen_stack.clear();
        self.known_screens.clear();
        self.has_screen_flow = false;
        self.screen_blocked = false;
        self.active_theme.clear();
        self.active_locale.clear();
        self.focused_entities = [0; MAX_UI_FOCUS_PLAYERS];
    }

    /// Records a ViewModel property entry prior to calling [`Self::finish_populate`].
    pub fn push_vm_prop_unsorted(&mut self, vm_name: &str, prop_path: &str, value: UiScriptValue) {
        self.vm_props
            .push(((vm_name.to_string(), prop_path.to_string()), value));
    }

    /// Records exact ordered observable collection item keys prior to calling [`Self::finish_populate`].
    pub fn push_collection_keys_unsorted(
        &mut self,
        vm_name: &str,
        collection: &str,
        keys: Vec<String>,
    ) {
        self.collections
            .push(((vm_name.to_string(), collection.to_string()), keys));
    }

    /// Records an observable collection item count using synthetic keys prior to calling
    /// [`Self::finish_populate`].
    pub fn push_collection_len_unsorted(&mut self, vm_name: &str, collection: &str, len: usize) {
        let keys = (0..len).map(|i| format!("item_{i}")).collect();
        self.push_collection_keys_unsorted(vm_name, collection, keys);
    }

    /// Records a readable widget or `UiElement` property prior to calling [`Self::finish_populate`].
    pub fn push_widget_prop_unsorted(
        &mut self,
        entity_bits: u64,
        prop_name: &str,
        value: UiScriptValue,
    ) {
        self.widget_props
            .push(((entity_bits, prop_name.to_string()), value));
    }

    /// Records a virtual list range prior to calling [`Self::finish_populate`].
    pub fn push_virtual_list_unsorted(&mut self, entity_bits: u64, snap: UiVirtualListSnapshot) {
        self.virtual_lists.push((entity_bits, snap));
    }

    /// Replaces active screen route stack in bottom-to-top order and marks ScreenFlow active.
    pub fn set_screen_stack(&mut self, routes: impl IntoIterator<Item = String>) {
        self.screen_stack.clear();
        self.screen_stack.extend(routes);
        self.has_screen_flow = true;
    }

    /// Publishes ScreenFlow controller availability, mid-transition block state, and valid routes.
    pub fn set_screen_flow_meta(
        &mut self,
        has_flow: bool,
        blocked: bool,
        known_routes: impl IntoIterator<Item = String>,
    ) {
        self.has_screen_flow = has_flow;
        self.screen_blocked = blocked;
        self.known_screens.clear();
        self.known_screens.extend(known_routes);
    }

    /// Sets active theme name identifier.
    pub fn set_active_theme(&mut self, theme_name: &str) {
        self.active_theme.clear();
        self.active_theme.push_str(theme_name);
    }

    /// Sets active locale code (e.g., `"en-US"`, `"tr-TR"`).
    pub fn set_active_locale(&mut self, locale: &str) {
        self.active_locale.clear();
        self.active_locale.push_str(locale);
    }

    /// Records active focused entity bits (`0` for unfocused) for local `player_index`.
    pub fn set_focused_entity(&mut self, player_index: usize, entity_bits: u64) {
        if let Some(slot) = self.focused_entities.get_mut(player_index) {
            *slot = entity_bits;
        }
    }

    /// Sorts and deduplicates batch-populated entries for deterministic binary-search access.
    pub fn finish_populate(&mut self) {
        self.vm_props.sort_by(|(a, _), (b, _)| a.cmp(b));
        self.vm_props.dedup_by(|(a, _), (b, _)| a == b);

        self.collections.sort_by(|(a, _), (b, _)| a.cmp(b));
        self.collections.dedup_by(|(a, _), (b, _)| a == b);

        self.widget_props.sort_by(|(a, _), (b, _)| a.cmp(b));
        self.widget_props.dedup_by(|(a, _), (b, _)| a == b);

        self.virtual_lists.sort_unstable_by_key(|(k, _)| *k);
        self.virtual_lists.dedup_by_key(|(k, _)| *k);

        self.known_screens.sort();
        self.known_screens.dedup();
    }

    /// Looks up a ViewModel property by `(vm_name, prop_path)`.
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

    /// Looks up an observable collection length by `(vm_name, collection)`.
    #[must_use]
    pub fn collection_len(&self, vm_name: &str, collection: &str) -> Option<usize> {
        self.collection_keys(vm_name, collection)
            .map(<[String]>::len)
    }

    /// Returns cached item keys of an observable collection in `(vm_name, collection)`.
    #[must_use]
    pub fn collection_keys(&self, vm_name: &str, collection: &str) -> Option<&[String]> {
        let idx = self
            .collections
            .binary_search_by(|((vm, col), _)| {
                vm.as_str().cmp(vm_name).then(col.as_str().cmp(collection))
            })
            .ok()?;
        Some(self.collections[idx].1.as_slice())
    }

    /// Looks up a readable widget property by `(entity_bits, prop_name)`.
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

    /// Returns cached virtual list bounds for `entity_bits`, if present.
    #[must_use]
    pub fn virtual_list(&self, entity_bits: u64) -> Option<UiVirtualListSnapshot> {
        sorted_get(&self.virtual_lists, &entity_bits)
    }

    /// Returns active screen stack slice (bottom-to-top).
    #[must_use]
    pub fn screen_stack(&self) -> &[String] {
        &self.screen_stack
    }

    /// Returns `true` when an active `UiScreenFlowController` exists on host.
    #[must_use]
    pub const fn has_screen_flow(&self) -> bool {
        self.has_screen_flow
    }

    /// Returns `true` when mid-transition policy rejects new screen commands this tick.
    #[must_use]
    pub const fn is_screen_blocked(&self) -> bool {
        self.screen_blocked
    }

    /// Returns `true` if `route` is valid according to published routes (or no allowlist was set).
    #[must_use]
    pub fn is_known_screen(&self, route: &str) -> bool {
        self.known_screens.is_empty()
            || self
                .known_screens
                .binary_search_by(|s| s.as_str().cmp(route))
                .is_ok()
    }

    /// Returns active top screen route identifier, if stack is non-empty.
    #[must_use]
    pub fn top_screen(&self) -> Option<&str> {
        self.screen_stack.last().map(String::as_str)
    }

    /// Returns active theme name (`""` if none set).
    #[must_use]
    pub fn active_theme(&self) -> &str {
        &self.active_theme
    }

    /// Returns active locale string (`""` if none set).
    #[must_use]
    pub fn active_locale(&self) -> &str {
        &self.active_locale
    }

    /// Returns cached focused entity bits (`0` if unfocused or out-of-range player index).
    #[must_use]
    pub fn focused_entity(&self, player_index: usize) -> u64 {
        self.focused_entities
            .get(player_index)
            .copied()
            .unwrap_or(0)
    }
}

/// Zero-allocation reference lookup of ViewModel property `(vm_name, prop_path)`.
#[must_use]
pub fn resolve_ui_vm_prop_ref<'a>(
    vm_name: &str,
    prop_path: &str,
    cache: Option<&'a UiReadCache>,
    shadow: Option<&'a UiWriteShadow>,
) -> Option<&'a UiScriptValue> {
    if let Some(val) = shadow.and_then(|s| s.vm_prop(vm_name, prop_path)) {
        return Some(val);
    }
    cache.and_then(|c| c.vm_prop(vm_name, prop_path))
}

/// Resolves ViewModel property `(vm_name, prop_path)` layering per-lane `shadow` over `cache`.
#[must_use]
pub fn resolve_ui_vm_prop(
    vm_name: &str,
    prop_path: &str,
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> Option<UiScriptValue> {
    resolve_ui_vm_prop_ref(vm_name, prop_path, cache, shadow).cloned()
}

/// Resolves observable collection length layering per-lane `shadow` over `cache`.
#[must_use]
pub fn resolve_ui_collection_len(
    vm_name: &str,
    collection: &str,
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> usize {
    if let Some(len) = shadow.and_then(|s| s.collection_len(vm_name, collection, cache)) {
        return len;
    }
    cache
        .and_then(|c| c.collection_len(vm_name, collection))
        .unwrap_or(0)
}

/// Zero-allocation reference lookup of widget property `(entity_bits, prop_name)`.
#[must_use]
pub fn resolve_ui_widget_prop_ref<'a>(
    entity_bits: u64,
    prop_name: &str,
    cache: Option<&'a UiReadCache>,
    shadow: Option<&'a UiWriteShadow>,
) -> Option<&'a UiScriptValue> {
    if let Some(val) = shadow.and_then(|s| s.widget_prop(entity_bits, prop_name)) {
        return Some(val);
    }
    cache.and_then(|c| c.widget_prop(entity_bits, prop_name))
}

/// Resolves readable widget property `(entity_bits, prop_name)` layering `shadow` over `cache`.
#[must_use]
pub fn resolve_ui_widget_prop(
    entity_bits: u64,
    prop_name: &str,
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> Option<UiScriptValue> {
    resolve_ui_widget_prop_ref(entity_bits, prop_name, cache, shadow).cloned()
}

/// Resolves effective ScreenFlow stack depth layering `shadow` ops over `cache`.
#[must_use]
pub fn resolve_ui_screen_depth(
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> usize {
    if let Some(s) = shadow
        && s.has_screen_ops()
    {
        return s.effective_screen_stack(cache).len();
    }
    cache.map_or(0, |c| c.screen_stack().len())
}

/// Resolves active top screen route layering `shadow` ops over `cache`.
#[must_use]
pub fn resolve_ui_top_screen(
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> Option<String> {
    if let Some(s) = shadow
        && s.has_screen_ops()
    {
        return s.effective_screen_stack(cache).pop();
    }
    cache.and_then(|c| c.top_screen().map(str::to_string))
}

/// Returns `true` if `route` is currently present in the effective ScreenFlow stack.
#[must_use]
pub fn resolve_ui_is_screen_open(
    route: &str,
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> bool {
    if let Some(s) = shadow
        && s.has_screen_ops()
    {
        return s.effective_screen_stack(cache).iter().any(|r| r == route);
    }
    cache.is_some_and(|c| c.screen_stack().iter().any(|r| r == route))
}

/// Resolves active theme identifier layering `shadow` over `cache`.
#[must_use]
pub fn resolve_ui_theme(cache: Option<&UiReadCache>, shadow: Option<&UiWriteShadow>) -> String {
    if let Some(theme) = shadow.and_then(UiWriteShadow::theme_override) {
        return theme.to_string();
    }
    cache.map_or_else(String::new, |c| c.active_theme().to_string())
}

/// Resolves active locale string layering `shadow` over `cache`.
#[must_use]
pub fn resolve_ui_locale(cache: Option<&UiReadCache>, shadow: Option<&UiWriteShadow>) -> String {
    if let Some(locale) = shadow.and_then(UiWriteShadow::locale_override) {
        return locale.to_string();
    }
    cache.map_or_else(String::new, |c| c.active_locale().to_string())
}

/// Resolves active focused entity bits (`0` when unfocused) layering `shadow` over `cache`.
#[must_use]
pub fn resolve_ui_focus(
    player_index: usize,
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> u64 {
    if let Some(bits) = shadow.and_then(|s| s.focused_entity(player_index)) {
        return bits;
    }
    cache.map_or(0, |c| c.focused_entity(player_index))
}

/// Resolves virtual list total row count layering `shadow` over `cache`.
#[must_use]
pub fn resolve_ui_virtual_list_count(
    entity_bits: u64,
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
) -> usize {
    if let Some(count) = shadow.and_then(|s| s.virtual_list_count(entity_bits)) {
        return count;
    }
    cache
        .and_then(|c| c.virtual_list(entity_bits))
        .map_or(0, |snap| snap.total_count)
}
