// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Native `wasm32` `"aeon"` C-ABI imports for runtime UI controls (`ae_ui_*`).

#[link(wasm_import_module = "aeon")]
unsafe extern "C" {
    pub(crate) safe fn ae_ui_flow_pop();
    pub(crate) safe fn ae_ui_layer_push(entity_bits: u64, layer_kind: u32, dismiss_outside: i32);
    pub(crate) safe fn ae_ui_layer_pop(entity_bits: u64);
    pub(crate) safe fn ae_ui_focus_set(player_index: u32, entity_bits: u64);
    pub(crate) safe fn ae_ui_widget_set_visible(entity_bits: u64, visible: i32);
    pub(crate) safe fn ae_ui_list_set_count(entity_bits: u64, count: u32);
    pub(crate) safe fn ae_ui_list_scroll_to(entity_bits: u64, index: u32);
    pub(crate) safe fn ae_ui_flow_depth() -> i32;
    pub(crate) safe fn ae_ui_focus_get(player: u32) -> u64;

    unsafe fn ae_ui_vm_set_bool(vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32, val: i32);
    unsafe fn ae_ui_vm_set_int(vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32, val: i64);
    unsafe fn ae_ui_vm_set_float(vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32, val: f32);
    unsafe fn ae_ui_vm_set_string(
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        val_ptr: i32,
        val_len: i32,
    );
    unsafe fn ae_ui_vm_set_color(
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    );
    unsafe fn ae_ui_vm_collection_clear(vm_ptr: i32, vm_len: i32, col_ptr: i32, col_len: i32);
    unsafe fn ae_ui_vm_collection_push(
        vm_ptr: i32,
        vm_len: i32,
        col_ptr: i32,
        col_len: i32,
        key_ptr: i32,
        key_len: i32,
        lbl_ptr: i32,
        lbl_len: i32,
        value: f32,
    );
    unsafe fn ae_ui_vm_collection_remove(
        vm_ptr: i32,
        vm_len: i32,
        col_ptr: i32,
        col_len: i32,
        key_ptr: i32,
        key_len: i32,
    );
    unsafe fn ae_ui_flow_push(ptr: i32, len: i32);
    unsafe fn ae_ui_flow_replace(ptr: i32, len: i32);
    unsafe fn ae_ui_widget_set_bool(
        entity_bits: u64,
        wt_ptr: i32,
        wt_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        val: i32,
    );
    unsafe fn ae_ui_widget_set_float(
        entity_bits: u64,
        wt_ptr: i32,
        wt_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        val: f32,
    );
    unsafe fn ae_ui_widget_set_string(
        entity_bits: u64,
        wt_ptr: i32,
        wt_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        val_ptr: i32,
        val_len: i32,
    );
    unsafe fn ae_ui_widget_set_color(
        entity_bits: u64,
        wt_ptr: i32,
        wt_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    );
    unsafe fn ae_ui_anim_play(entity_bits: u64, clip_ptr: i32, clip_len: i32);
    unsafe fn ae_ui_anim_stop(entity_bits: u64, clip_ptr: i32, clip_len: i32);
    unsafe fn ae_ui_theme_set(ptr: i32, len: i32);
    unsafe fn ae_ui_locale_set(ptr: i32, len: i32);
    unsafe fn ae_ui_action_trigger(entity_bits: u64, ptr: i32, len: i32);

    unsafe fn ae_ui_vm_get_bool(vm_ptr: i32, vm_len: i32, prop_ptr: i32, prop_len: i32) -> i32;
    unsafe fn ae_ui_vm_get_int(
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    ) -> i32;
    unsafe fn ae_ui_vm_get_float(
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    ) -> i32;
    unsafe fn ae_ui_vm_get_string(
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
    unsafe fn ae_ui_vm_get_color(
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    ) -> i32;
    unsafe fn ae_ui_vm_collection_len(vm_ptr: i32, vm_len: i32, col_ptr: i32, col_len: i32) -> i32;
    unsafe fn ae_ui_flow_top(out_ptr: i32, out_cap: i32) -> i32;
    unsafe fn ae_ui_flow_is_open(ptr: i32, len: i32) -> i32;
    unsafe fn ae_ui_widget_get_bool(entity_bits: u64, prop_ptr: i32, prop_len: i32) -> i32;
    unsafe fn ae_ui_widget_get_float(
        entity_bits: u64,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    ) -> i32;
    unsafe fn ae_ui_widget_get_string(
        entity_bits: u64,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
        out_cap: i32,
    ) -> i32;
    unsafe fn ae_ui_theme_get(out_ptr: i32, out_cap: i32) -> i32;
    unsafe fn ae_ui_locale_get(out_ptr: i32, out_cap: i32) -> i32;
}

#[inline]
fn sp(s: &str) -> (i32, i32) {
    (
        s.as_ptr() as usize as i32,
        i32::try_from(s.len()).unwrap_or(0),
    )
}

pub(crate) fn ui_vm_set_bool_raw(vm: &str, prop: &str, val: bool) {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_set_bool(vp, vl, pp, pl, i32::from(val)) };
}
pub(crate) fn ui_vm_set_int_raw(vm: &str, prop: &str, val: i64) {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_set_int(vp, vl, pp, pl, val) };
}
pub(crate) fn ui_vm_set_float_raw(vm: &str, prop: &str, val: f32) {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_set_float(vp, vl, pp, pl, val) };
}
pub(crate) fn ui_vm_set_string_raw(vm: &str, prop: &str, val: &str) {
    let ((vp, vl), (pp, pl), (tp, tl)) = (sp(vm), sp(prop), sp(val));
    unsafe { ae_ui_vm_set_string(vp, vl, pp, pl, tp, tl) };
}
pub(crate) fn ui_vm_set_color_raw(vm: &str, prop: &str, rgba: [f32; 4]) {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_set_color(vp, vl, pp, pl, rgba[0], rgba[1], rgba[2], rgba[3]) };
}
pub(crate) fn ui_vm_collection_clear_raw(vm: &str, col: &str) {
    let ((vp, vl), (cp, cl)) = (sp(vm), sp(col));
    unsafe { ae_ui_vm_collection_clear(vp, vl, cp, cl) };
}
pub(crate) fn ui_vm_collection_push_raw(vm: &str, col: &str, key: &str, label: &str, val: f32) {
    let ((vp, vl), (cp, cl), (kp, kl), (lp, ll)) = (sp(vm), sp(col), sp(key), sp(label));
    unsafe { ae_ui_vm_collection_push(vp, vl, cp, cl, kp, kl, lp, ll, val) };
}
pub(crate) fn ui_vm_collection_remove_raw(vm: &str, col: &str, key: &str) {
    let ((vp, vl), (cp, cl), (kp, kl)) = (sp(vm), sp(col), sp(key));
    unsafe { ae_ui_vm_collection_remove(vp, vl, cp, cl, kp, kl) };
}
pub(crate) fn ui_flow_push_raw(route: &str) {
    let (p, l) = sp(route);
    unsafe { ae_ui_flow_push(p, l) };
}
pub(crate) fn ui_flow_replace_raw(route: &str) {
    let (p, l) = sp(route);
    unsafe { ae_ui_flow_replace(p, l) };
}
pub(crate) fn ui_widget_set_bool_raw(e: u64, wt: &str, prop: &str, val: bool) {
    let ((wp, wl), (pp, pl)) = (sp(wt), sp(prop));
    unsafe { ae_ui_widget_set_bool(e, wp, wl, pp, pl, i32::from(val)) };
}
pub(crate) fn ui_widget_set_float_raw(e: u64, wt: &str, prop: &str, val: f32) {
    let ((wp, wl), (pp, pl)) = (sp(wt), sp(prop));
    unsafe { ae_ui_widget_set_float(e, wp, wl, pp, pl, val) };
}
pub(crate) fn ui_widget_set_string_raw(e: u64, wt: &str, prop: &str, val: &str) {
    let ((wp, wl), (pp, pl), (tp, tl)) = (sp(wt), sp(prop), sp(val));
    unsafe { ae_ui_widget_set_string(e, wp, wl, pp, pl, tp, tl) };
}
pub(crate) fn ui_widget_set_color_raw(e: u64, wt: &str, prop: &str, rgba: [f32; 4]) {
    let ((wp, wl), (pp, pl)) = (sp(wt), sp(prop));
    unsafe { ae_ui_widget_set_color(e, wp, wl, pp, pl, rgba[0], rgba[1], rgba[2], rgba[3]) };
}
pub(crate) fn ui_anim_play_raw(e: u64, clip: &str) {
    let (p, l) = sp(clip);
    unsafe { ae_ui_anim_play(e, p, l) };
}
pub(crate) fn ui_anim_stop_raw(e: u64, clip: &str) {
    let (p, l) = sp(clip);
    unsafe { ae_ui_anim_stop(e, p, l) };
}
pub(crate) fn ui_theme_set_raw(theme: &str) {
    let (p, l) = sp(theme);
    unsafe { ae_ui_theme_set(p, l) };
}
pub(crate) fn ui_locale_set_raw(locale: &str) {
    let (p, l) = sp(locale);
    unsafe { ae_ui_locale_set(p, l) };
}
pub(crate) fn ui_action_trigger_raw(e: u64, action: &str) {
    let (p, l) = sp(action);
    unsafe { ae_ui_action_trigger(e, p, l) };
}
pub(crate) fn ui_vm_get_bool_raw(vm: &str, prop: &str) -> i32 {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_get_bool(vp, vl, pp, pl) }
}
pub(crate) fn ui_vm_get_int_raw(vm: &str, prop: &str, out: &mut i64) -> i32 {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_get_int(vp, vl, pp, pl, (&raw mut *out) as usize as i32) }
}
pub(crate) fn ui_vm_get_float_raw(vm: &str, prop: &str, out: &mut f32) -> i32 {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_get_float(vp, vl, pp, pl, (&raw mut *out) as usize as i32) }
}
pub(crate) fn ui_vm_get_string_raw(vm: &str, prop: &str, out: &mut [u8]) -> i32 {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe {
        ae_ui_vm_get_string(
            vp,
            vl,
            pp,
            pl,
            out.as_mut_ptr() as usize as i32,
            i32::try_from(out.len()).unwrap_or(0),
        )
    }
}
pub(crate) fn ui_vm_get_color_raw(vm: &str, prop: &str, out: &mut [f32; 4]) -> i32 {
    let ((vp, vl), (pp, pl)) = (sp(vm), sp(prop));
    unsafe { ae_ui_vm_get_color(vp, vl, pp, pl, out.as_mut_ptr() as usize as i32) }
}
pub(crate) fn ui_vm_collection_len_raw(vm: &str, col: &str) -> i32 {
    let ((vp, vl), (cp, cl)) = (sp(vm), sp(col));
    unsafe { ae_ui_vm_collection_len(vp, vl, cp, cl) }
}
pub(crate) fn ui_flow_top_raw(out: &mut [u8]) -> i32 {
    unsafe {
        ae_ui_flow_top(
            out.as_mut_ptr() as usize as i32,
            i32::try_from(out.len()).unwrap_or(0),
        )
    }
}
pub(crate) fn ui_flow_is_open_raw(route: &str) -> i32 {
    let (p, l) = sp(route);
    unsafe { ae_ui_flow_is_open(p, l) }
}
pub(crate) fn ui_widget_get_bool_raw(e: u64, prop: &str) -> i32 {
    let (pp, pl) = sp(prop);
    unsafe { ae_ui_widget_get_bool(e, pp, pl) }
}
pub(crate) fn ui_widget_get_float_raw(e: u64, prop: &str, out: &mut f32) -> i32 {
    let (pp, pl) = sp(prop);
    unsafe { ae_ui_widget_get_float(e, pp, pl, (&raw mut *out) as usize as i32) }
}
pub(crate) fn ui_widget_get_string_raw(e: u64, prop: &str, out: &mut [u8]) -> i32 {
    let (pp, pl) = sp(prop);
    unsafe {
        ae_ui_widget_get_string(
            e,
            pp,
            pl,
            out.as_mut_ptr() as usize as i32,
            i32::try_from(out.len()).unwrap_or(0),
        )
    }
}
pub(crate) fn ui_theme_get_raw(out: &mut [u8]) -> i32 {
    unsafe {
        ae_ui_theme_get(
            out.as_mut_ptr() as usize as i32,
            i32::try_from(out.len()).unwrap_or(0),
        )
    }
}
pub(crate) fn ui_locale_get_raw(out: &mut [u8]) -> i32 {
    unsafe {
        ae_ui_locale_get(
            out.as_mut_ptr() as usize as i32,
            i32::try_from(out.len()).unwrap_or(0),
        )
    }
}
