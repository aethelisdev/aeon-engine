// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` wrappers for runtime UI ViewModel, ScreenFlow, layers, focus, widgets,
//! animations, themes, locales, virtual lists, and UI action triggers matching `ae_scripting_rhai`.

use crate::ffi;
use crate::world::Entity;
use alloc::string::String;

fn decode_utf8_len(len_raw: i32, buf: &[u8]) -> Option<String> {
    let len = usize::try_from(len_raw).ok()?;
    if len > buf.len() {
        return None;
    }
    core::str::from_utf8(&buf[..len]).ok().map(String::from)
}

/// Sets a boolean ViewModel property (`vm`, `prop`).
pub fn ui_vm_set_bool(vm: &str, prop: &str, val: bool) {
    ffi::ui_vm_set_bool_raw(vm, prop, val);
}
/// Reads a boolean ViewModel property (`None` when absent).
#[must_use]
pub fn ui_vm_get_bool(vm: &str, prop: &str) -> Option<bool> {
    match ffi::ui_vm_get_bool_raw(vm, prop) {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}
/// Sets an `i64` ViewModel property (`vm`, `prop`).
pub fn ui_vm_set_int(vm: &str, prop: &str, val: i64) {
    ffi::ui_vm_set_int_raw(vm, prop, val);
}
/// Reads an `i64` ViewModel property.
#[must_use]
pub fn ui_vm_get_int(vm: &str, prop: &str) -> Option<i64> {
    let mut out = 0_i64;
    (ffi::ui_vm_get_int_raw(vm, prop, &mut out) == 1).then_some(out)
}
/// Sets an `f32` ViewModel property (`vm`, `prop`).
pub fn ui_vm_set_float(vm: &str, prop: &str, val: f32) {
    ffi::ui_vm_set_float_raw(vm, prop, val);
}
/// Reads an `f32` ViewModel property.
#[must_use]
pub fn ui_vm_get_float(vm: &str, prop: &str) -> Option<f32> {
    let mut out = 0.0_f32;
    (ffi::ui_vm_get_float_raw(vm, prop, &mut out) == 1).then_some(out)
}
/// Sets a string ViewModel property (`vm`, `prop`).
pub fn ui_vm_set_string(vm: &str, prop: &str, val: &str) {
    ffi::ui_vm_set_string_raw(vm, prop, val);
}
/// Reads a string ViewModel property into `out`, returning the decoded UTF-8 slice (`None` on missing, overflow, or OOB).
#[must_use]
pub fn ui_vm_get_string_into<'a>(vm: &str, prop: &str, out: &'a mut [u8]) -> Option<&'a str> {
    let n = usize::try_from(ffi::ui_vm_get_string_raw(vm, prop, out)).ok()?;
    (n <= out.len())
        .then(|| core::str::from_utf8(&out[..n]).ok())
        .flatten()
}
/// Reads a string ViewModel property as owned `String`.
#[must_use]
pub fn ui_vm_get_string(vm: &str, prop: &str) -> Option<String> {
    let mut buf = [0_u8; 512];
    decode_utf8_len(ffi::ui_vm_get_string_raw(vm, prop, &mut buf), &buf)
}
/// Sets an RGBA ViewModel color `[r, g, b, a]`.
pub fn ui_vm_set_color(vm: &str, prop: &str, rgba: [f32; 4]) {
    ffi::ui_vm_set_color_raw(vm, prop, rgba);
}
/// Reads an RGBA ViewModel color `[r, g, b, a]`.
#[must_use]
pub fn ui_vm_get_color(vm: &str, prop: &str) -> Option<[f32; 4]> {
    let mut out = [0.0_f32; 4];
    (ffi::ui_vm_get_color_raw(vm, prop, &mut out) == 1).then_some(out)
}
/// Returns observable collection item count (`0` when absent).
#[must_use]
pub fn ui_vm_collection_len(vm: &str, collection: &str) -> usize {
    usize::try_from(ffi::ui_vm_collection_len_raw(vm, collection)).unwrap_or(0)
}
/// Clears an observable collection.
pub fn ui_vm_collection_clear(vm: &str, collection: &str) {
    ffi::ui_vm_collection_clear_raw(vm, collection);
}
/// Appends a keyed item with `label` and numeric `value` onto an observable collection.
pub fn ui_vm_collection_push(vm: &str, collection: &str, key: &str, label: &str, value: f32) {
    ffi::ui_vm_collection_push_raw(vm, collection, key, label, value);
}
/// Removes `key` from an observable collection.
pub fn ui_vm_collection_remove(vm: &str, collection: &str, key: &str) {
    ffi::ui_vm_collection_remove_raw(vm, collection, key);
}

/// Pushes a ScreenFlow route onto the screen stack.
pub fn ui_flow_push(route: &str) {
    ffi::ui_flow_push_raw(route);
}
/// Pops the topmost ScreenFlow route.
pub fn ui_flow_pop() {
    ffi::ae_ui_flow_pop();
}
/// Replaces the topmost ScreenFlow route.
pub fn ui_flow_replace(route: &str) {
    ffi::ui_flow_replace_raw(route);
}
/// Reads active top ScreenFlow route name into caller-supplied `out` (`None` when empty or overflow).
#[must_use]
pub fn ui_flow_top_into<'a>(out: &'a mut [u8]) -> Option<&'a str> {
    let n = usize::try_from(ffi::ui_flow_top_raw(out)).ok()?;
    (n <= out.len())
        .then(|| core::str::from_utf8(&out[..n]).ok())
        .flatten()
}
/// Reads active top ScreenFlow route name (`<= 512` UTF-8 bytes; use [`ui_flow_top_into`] for longer routes).
#[must_use]
pub fn ui_flow_top() -> Option<String> {
    let mut buf = [0_u8; 512];
    decode_utf8_len(ffi::ui_flow_top_raw(&mut buf), &buf)
}
/// Returns current ScreenFlow stack depth.
#[must_use]
pub fn ui_flow_depth() -> usize {
    usize::try_from(ffi::ae_ui_flow_depth()).unwrap_or(0)
}
/// Returns `true` when `route` is currently present on the ScreenFlow stack.
#[must_use]
pub fn ui_flow_is_open(route: &str) -> bool {
    ffi::ui_flow_is_open_raw(route) == 1
}

/// Pushes `entity` onto `UiLayerStack` (`layer_kind` `0..=6`: `Game..Tooltip`).
pub fn ui_layer_push(entity: impl Into<Entity>, layer_kind: u32, dismiss_outside: bool) {
    ffi::ae_ui_layer_push(
        entity.into().to_bits(),
        layer_kind,
        i32::from(dismiss_outside),
    );
}
/// Pops `entity` from `UiLayerStack`.
pub fn ui_layer_pop(entity: impl Into<Entity>) {
    ffi::ae_ui_layer_pop(entity.into().to_bits());
}
/// Focuses `entity` for player `0` (`Entity::NULL` clears focus).
pub fn ui_focus_set(entity: impl Into<Entity>) {
    ffi::ae_ui_focus_set(0, entity.into().to_bits());
}
/// Focuses `entity` for local `player`.
pub fn ui_focus_set_player(player: u32, entity: impl Into<Entity>) {
    ffi::ae_ui_focus_set(player, entity.into().to_bits());
}
/// Returns focused `Entity` for `player` (`Entity::NULL` when unfocused).
#[must_use]
pub fn ui_focus_get(player: u32) -> Entity {
    Entity::from_bits(ffi::ae_ui_focus_get(player))
}

/// Toggles `UiElement::visible` cleanly.
pub fn ui_widget_set_visible(entity: impl Into<Entity>, visible: bool) {
    ffi::ae_ui_widget_set_visible(entity.into().to_bits(), i32::from(visible));
}
/// Writes boolean widget property via `UiWidgetRegistry::set_prop`.
pub fn ui_widget_set_bool(entity: impl Into<Entity>, widget_type: &str, prop: &str, val: bool) {
    ffi::ui_widget_set_bool_raw(entity.into().to_bits(), widget_type, prop, val);
}
/// Reads cached/shadowed boolean widget property.
#[must_use]
pub fn ui_widget_get_bool(entity: impl Into<Entity>, prop: &str) -> Option<bool> {
    match ffi::ui_widget_get_bool_raw(entity.into().to_bits(), prop) {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}
/// Writes float widget property via `UiWidgetRegistry::set_prop`.
pub fn ui_widget_set_float(entity: impl Into<Entity>, widget_type: &str, prop: &str, val: f32) {
    ffi::ui_widget_set_float_raw(entity.into().to_bits(), widget_type, prop, val);
}
/// Reads cached/shadowed float widget property.
#[must_use]
pub fn ui_widget_get_float(entity: impl Into<Entity>, prop: &str) -> Option<f32> {
    let mut out = 0.0_f32;
    (ffi::ui_widget_get_float_raw(entity.into().to_bits(), prop, &mut out) == 1).then_some(out)
}
/// Writes string widget property via `UiWidgetRegistry::set_prop`.
pub fn ui_widget_set_string(entity: impl Into<Entity>, widget_type: &str, prop: &str, val: &str) {
    ffi::ui_widget_set_string_raw(entity.into().to_bits(), widget_type, prop, val);
}
/// Reads cached/shadowed string widget property into `out` (`None` on missing, overflow, or OOB).
#[must_use]
pub fn ui_widget_get_string_into<'a>(
    entity: impl Into<Entity>,
    prop: &str,
    out: &'a mut [u8],
) -> Option<&'a str> {
    let n = usize::try_from(ffi::ui_widget_get_string_raw(
        entity.into().to_bits(),
        prop,
        out,
    ))
    .ok()?;
    (n <= out.len())
        .then(|| core::str::from_utf8(&out[..n]).ok())
        .flatten()
}
/// Reads cached/shadowed string widget property (`<= 512` UTF-8 bytes; see [`ui_widget_get_string_into`]).
#[must_use]
pub fn ui_widget_get_string(entity: impl Into<Entity>, prop: &str) -> Option<String> {
    let mut buf = [0_u8; 512];
    decode_utf8_len(
        ffi::ui_widget_get_string_raw(entity.into().to_bits(), prop, &mut buf),
        &buf,
    )
}
/// Writes clamped RGBA widget color property.
pub fn ui_widget_set_color(
    entity: impl Into<Entity>,
    widget_type: &str,
    prop: &str,
    rgba: [f32; 4],
) {
    ffi::ui_widget_set_color_raw(entity.into().to_bits(), widget_type, prop, rgba);
}

/// Starts named UI animation clip targeting `entity`.
pub fn ui_anim_play(entity: impl Into<Entity>, clip_name: &str) {
    ffi::ui_anim_play_raw(entity.into().to_bits(), clip_name);
}
/// Stops named UI animation clip targeting `entity`.
pub fn ui_anim_stop(entity: impl Into<Entity>, clip_name: &str) {
    ffi::ui_anim_stop_raw(entity.into().to_bits(), clip_name);
}
/// Switches active UI theme preset.
pub fn ui_theme_set(theme_name: &str) {
    ffi::ui_theme_set_raw(theme_name);
}
/// Returns active UI theme preset identifier (`<= 512` UTF-8 bytes).
#[must_use]
pub fn ui_theme_get() -> String {
    let mut buf = [0_u8; 512];
    decode_utf8_len(ffi::ui_theme_get_raw(&mut buf), &buf).unwrap_or_default()
}
/// Switches active UI locale code.
pub fn ui_locale_set(locale: &str) {
    ffi::ui_locale_set_raw(locale);
}
/// Returns active UI locale code (`<= 512` UTF-8 bytes).
#[must_use]
pub fn ui_locale_get() -> String {
    let mut buf = [0_u8; 512];
    decode_utf8_len(ffi::ui_locale_get_raw(&mut buf), &buf).unwrap_or_default()
}
/// Updates `UiVirtualList` total logical item count.
pub fn ui_list_set_count(entity: impl Into<Entity>, count: u32) {
    ffi::ae_ui_list_set_count(entity.into().to_bits(), count);
}
/// Scrolls `UiVirtualList` to logical row `index`.
pub fn ui_list_scroll_to(entity: impl Into<Entity>, index: u32) {
    ffi::ae_ui_list_scroll_to(entity.into().to_bits(), index);
}
/// Triggers a named declarative UI action graph event.
pub fn ui_action_trigger(entity: impl Into<Entity>, action_name: &str) {
    ffi::ui_action_trigger_raw(entity.into().to_bits(), action_name);
}
