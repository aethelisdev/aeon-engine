// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side runtime UI command buffering (`UiScriptCommand`), intra-tick `UiWriteShadow`
//! tracking, and zero-clone guest query evaluation shared across `Wasmi` and `Wasmtime`.

use super::buffers::HostStateBuffer;
use super::queries::HostQueryResult;
use crate::abi_contract::{read_guest_utf8, write_guest_bytes, write_guest_pod};
use ae_scripting::{
    ScriptReadView, UiReadCache, UiScriptCommand, UiScriptLayerKind, UiScriptValue,
    resolve_ui_collection_len, resolve_ui_focus, resolve_ui_is_screen_open, resolve_ui_locale,
    resolve_ui_screen_depth, resolve_ui_theme, resolve_ui_top_screen, resolve_ui_vm_prop_ref,
    resolve_ui_widget_prop_ref, sanitize_ui_color,
};

const MAX_UI_PATH_BYTES: usize = 512;

/// Synchronous WASM UI read queries routed onto `UiReadCache` + `UiWriteShadow`.
#[derive(Debug, Clone, Copy)]
pub enum HostUiQuery {
    /// Reads bool ViewModel property (`1`/`0`/`-1` missing/`-2` OOB).
    VmGetBool {
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
    },
    /// Writes `i64` ViewModel property to `out_ptr` (`1`/`0`/`-2`).
    VmGetInt {
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    },
    /// Writes `f32` ViewModel property to `out_ptr` (`1`/`0`/`-2`).
    VmGetFloat {
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    },
    /// Writes UTF-8 string ViewModel property into `(out_ptr, out_cap)` (`>=0` len/`-1`/`-2`).
    VmGetString {
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
        out_cap: i32,
    },
    /// Writes `[f32; 4]` RGBA color ViewModel property to `out_ptr` (`1`/`0`/`-2`).
    VmGetColor {
        vm_ptr: i32,
        vm_len: i32,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    },
    /// Returns observable collection item count (`>= 0` or `-2` OOB).
    VmCollectionLen {
        vm_ptr: i32,
        vm_len: i32,
        col_ptr: i32,
        col_len: i32,
    },
    /// Writes top ScreenFlow route UTF-8 bytes into `(out_ptr, out_cap)` (`>=0`/`-1` empty/`-2`).
    FlowTop { out_ptr: i32, out_cap: i32 },
    /// Returns active ScreenFlow stack depth.
    FlowDepth,
    /// Checks whether route string is active on ScreenFlow stack (`1`/`0`/`-2`).
    FlowIsOpen { ptr: i32, len: i32 },
    /// Returns focused entity bits (`0` if unfocused) for local `player`.
    FocusGet { player: u32 },
    /// Reads bool reflected widget property (`1`/`0`/`-1`/`-2`).
    WidgetGetBool {
        entity_bits: u64,
        prop_ptr: i32,
        prop_len: i32,
    },
    /// Writes `f32` reflected widget property to `out_ptr` (`1`/`0`/`-2`).
    WidgetGetFloat {
        entity_bits: u64,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    },
    /// Writes UTF-8 reflected widget property string to `(out_ptr, out_cap)` (`>=0`/`-1`/`-2`).
    WidgetGetString {
        entity_bits: u64,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
        out_cap: i32,
    },
    /// Writes `[f32; 4]` RGBA color reflected widget property to `out_ptr` (`1`/`0`/`-2`).
    WidgetGetColor {
        entity_bits: u64,
        prop_ptr: i32,
        prop_len: i32,
        out_ptr: i32,
    },
    /// Writes active UI theme name UTF-8 bytes into `(out_ptr, out_cap)`.
    ThemeGet { out_ptr: i32, out_cap: i32 },
    /// Writes active UI locale UTF-8 bytes into `(out_ptr, out_cap)`.
    LocaleGet { out_ptr: i32, out_cap: i32 },
}

/// Buffers paired guest UTF-8 inputs for [`HostStateBuffer::queue_ui_vm_set_string`] /
/// [`HostStateBuffer::queue_ui_widget_set_string`] to satisfy concise parameter bounds (`Rule 11.2`).
#[derive(Debug, Clone, Copy)]
pub struct GuestSpan {
    /// Guest linear-memory byte pointer.
    pub ptr: i32,
    /// Guest byte length.
    pub len: i32,
}

impl GuestSpan {
    /// Constructs a new guest byte span.
    #[must_use]
    pub const fn new(ptr: i32, len: i32) -> Self {
        Self { ptr, len }
    }
}

impl HostStateBuffer {
    pub(super) fn push_ui(&mut self, cmd: UiScriptCommand) {
        self.ui_shadow.record_command(&cmd);
        self.push_ext_cmd(cmd);
    }

    fn read_str(&self, mem: &[u8], span: GuestSpan, max_len: usize) -> Option<String> {
        read_guest_utf8(mem, span.ptr, span.len, max_len.min(MAX_UI_PATH_BYTES))
            .ok()
            .map(str::to_owned)
    }

    /// Buffers ViewModel boolean write with intra-tick shadow overlay.
    pub fn queue_ui_vm_set_bool(&mut self, mem: &[u8], vm: GuestSpan, prop: GuestSpan, val: bool) {
        if let (Some(vm_name), Some(prop_path)) = (
            self.read_str(mem, vm, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::SetViewModelProp {
                vm_name,
                prop_path,
                value: UiScriptValue::Bool(val),
            });
        }
    }

    /// Buffers ViewModel `i64` write with intra-tick shadow overlay.
    pub fn queue_ui_vm_set_int(&mut self, mem: &[u8], vm: GuestSpan, prop: GuestSpan, val: i64) {
        if let (Some(vm_name), Some(prop_path)) = (
            self.read_str(mem, vm, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::SetViewModelProp {
                vm_name,
                prop_path,
                value: UiScriptValue::Int(val),
            });
        }
    }

    /// Buffers ViewModel finite `f32` write with intra-tick shadow overlay.
    pub fn queue_ui_vm_set_float(&mut self, mem: &[u8], vm: GuestSpan, prop: GuestSpan, val: f32) {
        if !val.is_finite() {
            return;
        }
        if let (Some(vm_name), Some(prop_path)) = (
            self.read_str(mem, vm, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::SetViewModelProp {
                vm_name,
                prop_path,
                value: UiScriptValue::Float(val),
            });
        }
    }

    /// Buffers ViewModel UTF-8 text write with intra-tick shadow overlay.
    pub fn queue_ui_vm_set_string(
        &mut self,
        mem: &[u8],
        vm: GuestSpan,
        prop: GuestSpan,
        val: GuestSpan,
        max_string_bytes: usize,
    ) {
        if let (Some(vm_name), Some(prop_path), Ok(text)) = (
            self.read_str(mem, vm, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
            read_guest_utf8(mem, val.ptr, val.len, max_string_bytes),
        ) {
            self.push_ui(UiScriptCommand::SetViewModelProp {
                vm_name,
                prop_path,
                value: UiScriptValue::Text(text.to_owned()),
            });
        }
    }

    /// Buffers clamped ViewModel RGBA color write with intra-tick shadow overlay.
    pub fn queue_ui_vm_set_color(
        &mut self,
        mem: &[u8],
        vm: GuestSpan,
        prop: GuestSpan,
        rgba: [f32; 4],
    ) {
        let Some(clean) = sanitize_ui_color(rgba) else {
            return;
        };
        if let (Some(vm_name), Some(prop_path)) = (
            self.read_str(mem, vm, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::SetViewModelProp {
                vm_name,
                prop_path,
                value: UiScriptValue::Color(clean),
            });
        }
    }

    /// Buffers observable collection clear command.
    pub fn queue_ui_collection_clear(&mut self, mem: &[u8], vm: GuestSpan, col: GuestSpan) {
        if let (Some(vm_name), Some(collection)) = (
            self.read_str(mem, vm, MAX_UI_PATH_BYTES),
            self.read_str(mem, col, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::ClearCollection {
                vm_name,
                collection,
            });
        }
    }

    /// Buffers observable collection item append command.
    pub fn queue_ui_collection_push(
        &mut self,
        mem: &[u8],
        spans: [GuestSpan; 4],
        value: f32,
        max_string_bytes: usize,
    ) {
        if !value.is_finite() {
            return;
        }
        if let (Some(vm_name), Some(collection), Some(item_key), Ok(label)) = (
            self.read_str(mem, spans[0], MAX_UI_PATH_BYTES),
            self.read_str(mem, spans[1], MAX_UI_PATH_BYTES),
            self.read_str(mem, spans[2], MAX_UI_PATH_BYTES),
            read_guest_utf8(mem, spans[3].ptr, spans[3].len, max_string_bytes),
        ) {
            self.push_ui(UiScriptCommand::PushCollectionItem {
                vm_name,
                collection,
                item_key,
                label: label.to_owned(),
                value,
            });
        }
    }

    /// Buffers observable collection item removal command.
    pub fn queue_ui_collection_remove(
        &mut self,
        mem: &[u8],
        vm: GuestSpan,
        col: GuestSpan,
        key: GuestSpan,
    ) {
        if let (Some(vm_name), Some(collection), Some(item_key)) = (
            self.read_str(mem, vm, MAX_UI_PATH_BYTES),
            self.read_str(mem, col, MAX_UI_PATH_BYTES),
            self.read_str(mem, key, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::RemoveCollectionItem {
                vm_name,
                collection,
                item_key,
            });
        }
    }

    /// Buffers `ScreenFlow` route push when UTF-8 route is non-empty.
    pub fn queue_ui_flow_push(&mut self, mem: &[u8], route: GuestSpan) {
        if let Some(r) = self.read_str(mem, route, MAX_UI_PATH_BYTES)
            && !r.trim().is_empty()
        {
            self.push_ui(UiScriptCommand::PushScreen { route: r });
        }
    }

    /// Buffers `ScreenFlow` top pop.
    pub fn queue_ui_flow_pop(&mut self) {
        self.push_ui(UiScriptCommand::PopScreen);
    }

    /// Buffers `ScreenFlow` top replacement when UTF-8 route is non-empty.
    pub fn queue_ui_flow_replace(&mut self, mem: &[u8], route: GuestSpan) {
        if let Some(r) = self.read_str(mem, route, MAX_UI_PATH_BYTES)
            && !r.trim().is_empty()
        {
            self.push_ui(UiScriptCommand::ReplaceTopScreen { route: r });
        }
    }

    /// Buffers layer push when `layer_raw` decodes cleanly (`0..=5`) and `entity_bits != 0`.
    pub fn queue_ui_layer_push(&mut self, entity_bits: u64, layer_raw: u32, dismiss_outside: bool) {
        if entity_bits == 0 {
            return;
        }
        if let Some(layer) = UiScriptLayerKind::from_abi(layer_raw) {
            self.push_ui(UiScriptCommand::PushLayer {
                entity_bits,
                layer,
                dismiss_outside,
            });
        }
    }

    /// Buffers layer removal for `entity_bits != 0`.
    pub fn queue_ui_layer_pop(&mut self, entity_bits: u64) {
        if entity_bits != 0 {
            self.push_ui(UiScriptCommand::PopLayer { entity_bits });
        }
    }

    /// Buffers focus update for `player_index` (`u8` range).
    pub fn queue_ui_focus_set(&mut self, player: u32, entity_bits: u64) {
        if let Ok(player_index) = u8::try_from(player) {
            self.push_ui(UiScriptCommand::SetFocus {
                player_index,
                entity_bits,
            });
        }
    }

    /// Buffers element visibility toggle (`UiElement::visible`).
    pub fn queue_ui_widget_set_visible(&mut self, entity_bits: u64, visible: bool) {
        if entity_bits != 0 {
            self.push_ui(UiScriptCommand::SetVisible {
                entity_bits,
                visible,
            });
        }
    }

    /// Buffers widget boolean property write via `UiWidgetRegistry::set_prop`.
    pub fn queue_ui_widget_set_bool(
        &mut self,
        mem: &[u8],
        entity_bits: u64,
        wt: GuestSpan,
        prop: GuestSpan,
        val: bool,
    ) {
        if entity_bits == 0 {
            return;
        }
        if let (Some(widget_type), Some(prop_name)) = (
            self.read_str(mem, wt, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::SetWidgetProp {
                entity_bits,
                widget_type,
                prop_name,
                value: UiScriptValue::Bool(val),
            });
        }
    }

    /// Buffers widget float property write via `UiWidgetRegistry::set_prop`.
    pub fn queue_ui_widget_set_float(
        &mut self,
        mem: &[u8],
        entity_bits: u64,
        wt: GuestSpan,
        prop: GuestSpan,
        val: f32,
    ) {
        if entity_bits == 0 || !val.is_finite() {
            return;
        }
        if let (Some(widget_type), Some(prop_name)) = (
            self.read_str(mem, wt, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::SetWidgetProp {
                entity_bits,
                widget_type,
                prop_name,
                value: UiScriptValue::Float(val),
            });
        }
    }

    /// Buffers widget UTF-8 text property write via `UiWidgetRegistry::set_prop`.
    pub fn queue_ui_widget_set_string(
        &mut self,
        mem: &[u8],
        entity_bits: u64,
        spans: [GuestSpan; 3],
        max_string_bytes: usize,
    ) {
        if entity_bits == 0 {
            return;
        }
        if let (Some(widget_type), Some(prop_name), Ok(text)) = (
            self.read_str(mem, spans[0], MAX_UI_PATH_BYTES),
            self.read_str(mem, spans[1], MAX_UI_PATH_BYTES),
            read_guest_utf8(mem, spans[2].ptr, spans[2].len, max_string_bytes),
        ) {
            self.push_ui(UiScriptCommand::SetWidgetProp {
                entity_bits,
                widget_type,
                prop_name,
                value: UiScriptValue::Text(text.to_owned()),
            });
        }
    }

    /// Buffers clamped widget RGBA color property write via `UiWidgetRegistry::set_prop`.
    pub fn queue_ui_widget_set_color(
        &mut self,
        mem: &[u8],
        entity_bits: u64,
        wt: GuestSpan,
        prop: GuestSpan,
        rgba: [f32; 4],
    ) {
        if entity_bits == 0 {
            return;
        }
        let Some(clean) = sanitize_ui_color(rgba) else {
            return;
        };
        if let (Some(widget_type), Some(prop_name)) = (
            self.read_str(mem, wt, MAX_UI_PATH_BYTES),
            self.read_str(mem, prop, MAX_UI_PATH_BYTES),
        ) {
            self.push_ui(UiScriptCommand::SetWidgetProp {
                entity_bits,
                widget_type,
                prop_name,
                value: UiScriptValue::Color(clean),
            });
        }
    }

    /// Buffers named UI animation playback on `entity_bits`.
    pub fn queue_ui_anim_play(&mut self, mem: &[u8], entity_bits: u64, clip: GuestSpan) {
        if entity_bits == 0 {
            return;
        }
        if let Some(clip_name) = self.read_str(mem, clip, MAX_UI_PATH_BYTES)
            && !clip_name.trim().is_empty()
        {
            self.push_ui(UiScriptCommand::PlayAnim {
                entity_bits,
                clip_name,
            });
        }
    }

    /// Buffers named UI animation stop on `entity_bits`.
    pub fn queue_ui_anim_stop(&mut self, mem: &[u8], entity_bits: u64, clip: GuestSpan) {
        if entity_bits == 0 {
            return;
        }
        if let Some(clip_name) = self.read_str(mem, clip, MAX_UI_PATH_BYTES)
            && !clip_name.trim().is_empty()
        {
            self.push_ui(UiScriptCommand::StopAnim {
                entity_bits,
                clip_name,
            });
        }
    }

    /// Buffers active UI theme hot switch.
    pub fn queue_ui_theme_set(&mut self, mem: &[u8], theme: GuestSpan) {
        if let Some(theme_name) = self.read_str(mem, theme, MAX_UI_PATH_BYTES)
            && !theme_name.trim().is_empty()
        {
            self.push_ui(UiScriptCommand::SetTheme { theme_name });
        }
    }

    /// Buffers active localization locale hot switch.
    pub fn queue_ui_locale_set(&mut self, mem: &[u8], locale: GuestSpan) {
        if let Some(locale_code) = self.read_str(mem, locale, MAX_UI_PATH_BYTES)
            && !locale_code.trim().is_empty()
        {
            self.push_ui(UiScriptCommand::SetLocale { locale_code });
        }
    }

    /// Buffers virtual list total item count mutation.
    pub fn queue_ui_list_set_count(&mut self, entity_bits: u64, count: u32) {
        if entity_bits != 0 {
            self.push_ui(UiScriptCommand::SetVirtualListCount {
                entity_bits,
                count: count as usize,
            });
        }
    }

    /// Buffers virtual list scroll-to-index request.
    pub fn queue_ui_list_scroll_to(&mut self, entity_bits: u64, index: u32) {
        if entity_bits != 0 {
            self.push_ui(UiScriptCommand::ScrollVirtualListTo {
                entity_bits,
                index: index as usize,
            });
        }
    }

    /// Buffers named declarative UI action trigger.
    pub fn queue_ui_action_trigger(&mut self, mem: &[u8], entity_bits: u64, action: GuestSpan) {
        if let Some(action_name) = self.read_str(mem, action, MAX_UI_PATH_BYTES)
            && !action_name.trim().is_empty()
        {
            self.push_ui(UiScriptCommand::TriggerAction {
                entity_bits,
                action_name,
            });
        }
    }
}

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
        } => {
            if !has_valid_out_bounds(mem, out_ptr, 4) {
                return HostQueryResult::I32(-2);
            }
            let Ok(prop) = read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES) else {
                return HostQueryResult::I32(-2);
            };
            match resolve_ui_widget_prop_ref(entity_bits, prop, cache, shadow)
                .and_then(UiScriptValue::as_float)
            {
                Some(v) => match write_guest_pod(mem, out_ptr, &v) {
                    Ok(()) => HostQueryResult::I32(1),
                    Err(_) => HostQueryResult::I32(-2),
                },
                None => HostQueryResult::I32(0),
            }
        }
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
        HostUiQuery::WidgetGetColor {
            entity_bits,
            prop_ptr,
            prop_len,
            out_ptr,
        } => {
            if !has_valid_out_bounds(mem, out_ptr, 16) {
                return HostQueryResult::I32(-2);
            }
            let Ok(prop) = read_guest_utf8(mem, prop_ptr, prop_len, MAX_UI_PATH_BYTES) else {
                return HostQueryResult::I32(-2);
            };
            match resolve_ui_widget_prop_ref(entity_bits, prop, cache, shadow)
                .and_then(UiScriptValue::as_color)
            {
                Some(c) => match write_guest_pod(mem, out_ptr, &c) {
                    Ok(()) => HostQueryResult::I32(1),
                    Err(_) => HostQueryResult::I32(-2),
                },
                None => HostQueryResult::I32(0),
            }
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
