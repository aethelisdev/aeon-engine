// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native non-`wasm32` host stubs for runtime UI FFI calls during unit testing.

pub(crate) fn ae_ui_flow_pop() {}
pub(crate) fn ae_ui_layer_push(_entity_bits: u64, _layer_kind: u32, _dismiss_outside: i32) {}
pub(crate) fn ae_ui_layer_pop(_entity_bits: u64) {}
pub(crate) fn ae_ui_focus_set(_player_index: u32, _entity_bits: u64) {}
pub(crate) fn ae_ui_widget_set_visible(_entity_bits: u64, _visible: i32) {}
pub(crate) fn ae_ui_list_set_count(_entity_bits: u64, _count: u32) {}
pub(crate) fn ae_ui_list_scroll_to(_entity_bits: u64, _index: u32) {}
pub(crate) fn ae_ui_flow_depth() -> i32 {
    0
}
pub(crate) fn ae_ui_focus_get(_player: u32) -> u64 {
    0
}
pub(crate) fn ui_vm_set_bool_raw(_vm: &str, _prop: &str, _val: bool) {}
pub(crate) fn ui_vm_set_int_raw(_vm: &str, _prop: &str, _val: i64) {}
pub(crate) fn ui_vm_set_float_raw(_vm: &str, _prop: &str, _val: f32) {}
pub(crate) fn ui_vm_set_string_raw(_vm: &str, _prop: &str, _val: &str) {}
pub(crate) fn ui_vm_set_color_raw(_vm: &str, _prop: &str, _rgba: [f32; 4]) {}
pub(crate) fn ui_vm_collection_clear_raw(_vm: &str, _col: &str) {}
pub(crate) fn ui_vm_collection_push_raw(_vm: &str, _col: &str, _k: &str, _l: &str, _v: f32) {}
pub(crate) fn ui_vm_collection_remove_raw(_vm: &str, _col: &str, _key: &str) {}
pub(crate) fn ui_flow_push_raw(_route: &str) {}
pub(crate) fn ui_flow_replace_raw(_route: &str) {}
pub(crate) fn ui_widget_set_bool_raw(_e: u64, _wt: &str, _prop: &str, _val: bool) {}
pub(crate) fn ui_widget_set_float_raw(_e: u64, _wt: &str, _prop: &str, _val: f32) {}
pub(crate) fn ui_widget_set_string_raw(_e: u64, _wt: &str, _prop: &str, _val: &str) {}
pub(crate) fn ui_widget_set_color_raw(_e: u64, _wt: &str, _prop: &str, _rgba: [f32; 4]) {}
pub(crate) fn ui_anim_play_raw(_e: u64, _clip: &str) {}
pub(crate) fn ui_anim_stop_raw(_e: u64, _clip: &str) {}
pub(crate) fn ui_theme_set_raw(_theme: &str) {}
pub(crate) fn ui_locale_set_raw(_locale: &str) {}
pub(crate) fn ui_action_trigger_raw(_e: u64, _action: &str) {}
pub(crate) fn ui_vm_get_bool_raw(_vm: &str, _prop: &str) -> i32 {
    -1
}
pub(crate) fn ui_vm_get_int_raw(_vm: &str, _prop: &str, _out: &mut i64) -> i32 {
    0
}
pub(crate) fn ui_vm_get_float_raw(_vm: &str, _prop: &str, _out: &mut f32) -> i32 {
    0
}
pub(crate) fn ui_vm_get_string_raw(_vm: &str, _prop: &str, _out: &mut [u8]) -> i32 {
    -1
}
pub(crate) fn ui_vm_get_color_raw(_vm: &str, _prop: &str, _out: &mut [f32; 4]) -> i32 {
    0
}
pub(crate) fn ui_vm_collection_len_raw(_vm: &str, _col: &str) -> i32 {
    0
}
pub(crate) fn ui_flow_top_raw(_out: &mut [u8]) -> i32 {
    -1
}
pub(crate) fn ui_flow_is_open_raw(_route: &str) -> i32 {
    0
}
pub(crate) fn ui_widget_get_bool_raw(_e: u64, _prop: &str) -> i32 {
    -1
}
pub(crate) fn ui_widget_get_float_raw(_e: u64, _prop: &str, _out: &mut f32) -> i32 {
    0
}
pub(crate) fn ui_widget_get_string_raw(_e: u64, _prop: &str, _out: &mut [u8]) -> i32 {
    -1
}
pub(crate) fn ui_theme_get_raw(_out: &mut [u8]) -> i32 {
    0
}
pub(crate) fn ui_locale_get_raw(_out: &mut [u8]) -> i32 {
    0
}
