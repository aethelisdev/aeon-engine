// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous WASM UI read-query evaluation over `UiReadCache` and `UiWriteShadow`.

use super::buffers::HostStateBuffer;
use super::queries::HostQueryResult;
use super::ui::{HostUiQuery, MAX_UI_PATH_BYTES};
use crate::abi_contract::{read_guest_utf8, write_guest_bytes, write_guest_pod};
use ae_scripting::{
    ScriptReadView, UiReadCache, UiScriptValue, UiWriteShadow, resolve_ui_collection_len,
    resolve_ui_focus, resolve_ui_is_screen_open, resolve_ui_locale, resolve_ui_screen_depth,
    resolve_ui_theme, resolve_ui_top_screen, resolve_ui_vm_prop_ref, resolve_ui_widget_prop_ref,
};

fn has_valid_out_bounds(mem: &[u8], out_ptr: i32, byte_len: usize) -> bool {
    !mem.is_empty()
        && usize::try_from(out_ptr)
            .ok()
            .and_then(|start| start.checked_add(byte_len))
            .is_some_and(|end| end <= mem.len())
}

fn write_guest_str_opt(
    mem: &mut [u8],
    val: Option<&str>,
    out_ptr: i32,
    out_cap: i32,
) -> HostQueryResult {
    let Some(cap) = usize::try_from(out_cap)
        .ok()
        .filter(|&c| has_valid_out_bounds(mem, out_ptr, c))
    else {
        return HostQueryResult::I32(-2);
    };
    let Some(text) = val else {
        return HostQueryResult::I32(-1);
    };
    let bytes = text.as_bytes();
    if bytes.len() > cap {
        return HostQueryResult::I32(-2);
    }
    match write_guest_bytes(mem, out_ptr, bytes) {
        Ok(()) => HostQueryResult::I32(i32::try_from(bytes.len()).unwrap_or(i32::MAX)),
        Err(_) => HostQueryResult::I32(-2),
    }
}

/// Evaluates synchronous WASM UI read queries cleanly over [`UiReadCache`] and `host_buf.ui_shadow`.
pub(super) fn resolve_wasm_ui_query(
    q: HostUiQuery,
    mem: &mut [u8],
    read: &ScriptReadView<'_>,
    host_buf: &HostStateBuffer,
) -> HostQueryResult {
    let cache = read.extensions.and_then(|e| e.get::<UiReadCache>());
    let shadow = Some(&host_buf.ui_shadow);
    match q {
        HostUiQuery::VmGetBool {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
        } => {
            let (Ok(vm), Ok(prop)) = (
                read_guest_utf8(mem, vm_ptr, vm_len, MAX_UI_PATH_BYTES),
                read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES),
            ) else {
                return HostQueryResult::I32(-2);
            };
            match resolve_ui_vm_prop_ref(vm, prop, cache, shadow).and_then(UiScriptValue::as_bool) {
                Some(b) => HostQueryResult::I32(i32::from(b)),
                None => HostQueryResult::I32(-1),
            }
        }
        HostUiQuery::VmGetInt {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
        } => {
            if !has_valid_out_bounds(mem, out_ptr, 8) {
                return HostQueryResult::I32(-2);
            }
            let (Ok(vm), Ok(prop)) = (
                read_guest_utf8(mem, vm_ptr, vm_len, MAX_UI_PATH_BYTES),
                read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES),
            ) else {
                return HostQueryResult::I32(-2);
            };
            match resolve_ui_vm_prop_ref(vm, prop, cache, shadow).and_then(UiScriptValue::as_int) {
                Some(v) => match write_guest_pod(mem, out_ptr, &v) {
                    Ok(()) => HostQueryResult::I32(1),
                    Err(_) => HostQueryResult::I32(-2),
                },
                None => HostQueryResult::I32(0),
            }
        }
        HostUiQuery::VmGetFloat {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
        } => {
            if !has_valid_out_bounds(mem, out_ptr, 4) {
                return HostQueryResult::I32(-2);
            }
            let (Ok(vm), Ok(prop)) = (
                read_guest_utf8(mem, vm_ptr, vm_len, MAX_UI_PATH_BYTES),
                read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES),
            ) else {
                return HostQueryResult::I32(-2);
            };
            match resolve_ui_vm_prop_ref(vm, prop, cache, shadow).and_then(UiScriptValue::as_float)
            {
                Some(v) => match write_guest_pod(mem, out_ptr, &v) {
                    Ok(()) => HostQueryResult::I32(1),
                    Err(_) => HostQueryResult::I32(-2),
                },
                None => HostQueryResult::I32(0),
            }
        }
        HostUiQuery::VmGetString {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
            out_cap,
        } => {
            if usize::try_from(out_cap)
                .ok()
                .is_none_or(|c| !has_valid_out_bounds(mem, out_ptr, c))
            {
                return HostQueryResult::I32(-2);
            }
            let (Ok(vm), Ok(prop)) = (
                read_guest_utf8(mem, vm_ptr, vm_len, MAX_UI_PATH_BYTES),
                read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES),
            ) else {
                return HostQueryResult::I32(-2);
            };
            let s = resolve_ui_vm_prop_ref(vm, prop, cache, shadow).and_then(UiScriptValue::as_str);
            write_guest_str_opt(mem, s, out_ptr, out_cap)
        }
        HostUiQuery::VmGetColor {
            vm_ptr,
            vm_len,
            prop_ptr,
            prop_len,
            out_ptr,
        } => {
            if !has_valid_out_bounds(mem, out_ptr, 16) {
                return HostQueryResult::I32(-2);
            }
            let (Ok(vm), Ok(prop)) = (
                read_guest_utf8(mem, vm_ptr, vm_len, MAX_UI_PATH_BYTES),
                read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES),
            ) else {
                return HostQueryResult::I32(-2);
            };
            match resolve_ui_vm_prop_ref(vm, prop, cache, shadow).and_then(UiScriptValue::as_color)
            {
                Some(c) => match write_guest_pod(mem, out_ptr, &c) {
                    Ok(()) => HostQueryResult::I32(1),
                    Err(_) => HostQueryResult::I32(-2),
                },
                None => HostQueryResult::I32(0),
            }
        }
        HostUiQuery::VmCollectionLen {
            vm_ptr,
            vm_len,
            col_ptr,
            col_len,
        } => {
            let (Ok(vm), Ok(col)) = (
                read_guest_utf8(mem, vm_ptr, vm_len, MAX_UI_PATH_BYTES),
                read_guest_utf8(mem, col_ptr, col_len, MAX_UI_PATH_BYTES),
            ) else {
                return HostQueryResult::I32(-2);
            };
            HostQueryResult::I32(
                i32::try_from(resolve_ui_collection_len(vm, col, cache, shadow))
                    .unwrap_or(i32::MAX),
            )
        }
        HostUiQuery::FlowTop { out_ptr, out_cap } => {
            let top = resolve_ui_top_screen(cache, shadow);
            write_guest_str_opt(mem, top.as_deref(), out_ptr, out_cap)
        }
        HostUiQuery::FlowDepth => HostQueryResult::I32(
            i32::try_from(resolve_ui_screen_depth(cache, shadow)).unwrap_or(i32::MAX),
        ),
        HostUiQuery::FlowIsOpen { ptr, len } => {
            let Ok(route) = read_guest_utf8(mem, ptr, len, MAX_UI_PATH_BYTES) else {
                return HostQueryResult::I32(-2);
            };
            HostQueryResult::I32(i32::from(resolve_ui_is_screen_open(route, cache, shadow)))
        }
        HostUiQuery::FocusGet { player } => {
            HostQueryResult::U64(resolve_ui_focus(player as usize, cache, shadow))
        }
        HostUiQuery::WidgetGetBool {
            entity_bits,
            prop_ptr,
            prop_len,
        } => {
            let Ok(prop) = read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES) else {
                return HostQueryResult::I32(-2);
            };
            match resolve_ui_widget_prop_ref(entity_bits, prop, cache, shadow)
                .and_then(UiScriptValue::as_bool)
            {
                Some(b) => HostQueryResult::I32(i32::from(b)),
                None => HostQueryResult::I32(-1),
            }
        }
        HostUiQuery::WidgetGetFloat {
            entity_bits,
            prop_ptr,
            prop_len,
            out_ptr,
        } => write_widget_pod(
            mem,
            WidgetPodQuery {
                entity_bits,
                prop_ptr,
                prop_len,
                out_ptr,
            },
            cache,
            shadow,
            UiScriptValue::as_float,
        ),
        HostUiQuery::WidgetGetColor {
            entity_bits,
            prop_ptr,
            prop_len,
            out_ptr,
        } => write_widget_pod(
            mem,
            WidgetPodQuery {
                entity_bits,
                prop_ptr,
                prop_len,
                out_ptr,
            },
            cache,
            shadow,
            UiScriptValue::as_color,
        ),
        HostUiQuery::WidgetGetString {
            entity_bits,
            prop_ptr,
            prop_len,
            out_ptr,
            out_cap,
        } => {
            if usize::try_from(out_cap)
                .ok()
                .is_none_or(|c| !has_valid_out_bounds(mem, out_ptr, c))
            {
                return HostQueryResult::I32(-2);
            }
            let Ok(prop) = read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES) else {
                return HostQueryResult::I32(-2);
            };
            let s = resolve_ui_widget_prop_ref(entity_bits, prop, cache, shadow)
                .and_then(UiScriptValue::as_str);
            write_guest_str_opt(mem, s, out_ptr, out_cap)
        }
        HostUiQuery::ThemeGet { out_ptr, out_cap } => {
            let theme = resolve_ui_theme(cache, shadow);
            write_guest_str_opt(mem, Some(theme.as_str()), out_ptr, out_cap)
        }
        HostUiQuery::LocaleGet { out_ptr, out_cap } => {
            let locale = resolve_ui_locale(cache, shadow);
            write_guest_str_opt(mem, Some(locale.as_str()), out_ptr, out_cap)
        }
    }
}

struct WidgetPodQuery {
    entity_bits: u64,
    prop_ptr: i32,
    prop_len: i32,
    out_ptr: i32,
}

fn write_widget_pod<T: bytemuck::Pod>(
    mem: &mut [u8],
    q: WidgetPodQuery,
    cache: Option<&UiReadCache>,
    shadow: Option<&UiWriteShadow>,
    extract: fn(&UiScriptValue) -> Option<T>,
) -> HostQueryResult {
    if !has_valid_out_bounds(mem, q.out_ptr, std::mem::size_of::<T>()) {
        return HostQueryResult::I32(-2);
    }
    let Ok(prop) = read_guest_utf8(mem, q.prop_ptr, q.prop_len, MAX_UI_PATH_BYTES) else {
        return HostQueryResult::I32(-2);
    };
    match resolve_ui_widget_prop_ref(q.entity_bits, prop, cache, shadow).and_then(extract) {
        Some(v) => match write_guest_pod(mem, q.out_ptr, &v) {
            Ok(()) => HostQueryResult::I32(1),
            Err(_) => HostQueryResult::I32(-2),
        },
        None => HostQueryResult::I32(0),
    }
}
