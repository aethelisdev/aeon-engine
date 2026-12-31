// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous `"aeon"` C-ABI runtime UI write bindings (`ae_ui_*`) shared across `Wasmi` and
//! `Wasmtime` linkers (`0` duplicated definitions).

#[doc(hidden)]
#[macro_export]
macro_rules! bind_aeon_sync_ui {
    ($l:expr, $caller_ty:ident, $err_ty:ty, $state_ty:ty, $caller_mem:path) => {{
        let l = $l;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_set_bool",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             val: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_vm_set_bool(
                    bytes,
                    $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    val != 0,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_set_int",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             val: i64|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_vm_set_int(
                    bytes,
                    $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    val,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_set_float",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             val: f32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_vm_set_float(
                    bytes,
                    $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    val,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_set_string",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             val_ptr: i32,
             val_len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_vm_set_string(
                    bytes,
                    $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    $crate::host_dispatch::GuestSpan::new(val_ptr, val_len),
                    state.limits.max_string_bytes,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_set_color",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             r: f32,
             g: f32,
             b: f32,
             a: f32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_vm_set_color(
                    bytes,
                    $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    [r, g, b, a],
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_collection_clear",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             col_ptr: i32,
             col_len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_collection_clear(
                    bytes,
                    $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                    $crate::host_dispatch::GuestSpan::new(col_ptr, col_len),
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_collection_push",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             col_ptr: i32,
             col_len: i32,
             key_ptr: i32,
             key_len: i32,
             lbl_ptr: i32,
             lbl_len: i32,
             value: f32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_collection_push(
                    bytes,
                    [
                        $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                        $crate::host_dispatch::GuestSpan::new(col_ptr, col_len),
                        $crate::host_dispatch::GuestSpan::new(key_ptr, key_len),
                        $crate::host_dispatch::GuestSpan::new(lbl_ptr, lbl_len),
                    ],
                    value,
                    state.limits.max_string_bytes,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_vm_collection_remove",
            |mut caller: $caller_ty<'_, $state_ty>,
             vm_ptr: i32,
             vm_len: i32,
             col_ptr: i32,
             col_len: i32,
             key_ptr: i32,
             key_len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_collection_remove(
                    bytes,
                    $crate::host_dispatch::GuestSpan::new(vm_ptr, vm_len),
                    $crate::host_dispatch::GuestSpan::new(col_ptr, col_len),
                    $crate::host_dispatch::GuestSpan::new(key_ptr, key_len),
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_flow_push",
            |mut caller: $caller_ty<'_, $state_ty>, ptr: i32, len: i32| -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state
                    .host
                    .queue_ui_flow_push(bytes, $crate::host_dispatch::GuestSpan::new(ptr, len));
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_flow_pop",
            |mut caller: $caller_ty<'_, $state_ty>| {
                caller.data_mut().host.queue_ui_flow_pop();
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_flow_replace",
            |mut caller: $caller_ty<'_, $state_ty>, ptr: i32, len: i32| -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state
                    .host
                    .queue_ui_flow_replace(bytes, $crate::host_dispatch::GuestSpan::new(ptr, len));
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_layer_push",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             layer_kind: u32,
             dismiss_outside: i32| {
                caller.data_mut().host.queue_ui_layer_push(
                    entity_bits,
                    layer_kind,
                    dismiss_outside != 0,
                );
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_layer_pop",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64| {
                caller.data_mut().host.queue_ui_layer_pop(entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_focus_set",
            |mut caller: $caller_ty<'_, $state_ty>, player_index: u32, entity_bits: u64| {
                caller
                    .data_mut()
                    .host
                    .queue_ui_focus_set(player_index, entity_bits);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_widget_set_visible",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, visible: i32| {
                caller
                    .data_mut()
                    .host
                    .queue_ui_widget_set_visible(entity_bits, visible != 0);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_widget_set_bool",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             wt_ptr: i32,
             wt_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             val: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_widget_set_bool(
                    bytes,
                    entity_bits,
                    $crate::host_dispatch::GuestSpan::new(wt_ptr, wt_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    val != 0,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_widget_set_float",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             wt_ptr: i32,
             wt_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             val: f32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_widget_set_float(
                    bytes,
                    entity_bits,
                    $crate::host_dispatch::GuestSpan::new(wt_ptr, wt_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    val,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_widget_set_string",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             wt_ptr: i32,
             wt_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             val_ptr: i32,
             val_len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_widget_set_string(
                    bytes,
                    entity_bits,
                    [
                        $crate::host_dispatch::GuestSpan::new(wt_ptr, wt_len),
                        $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                        $crate::host_dispatch::GuestSpan::new(val_ptr, val_len),
                    ],
                    state.limits.max_string_bytes,
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_widget_set_color",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             wt_ptr: i32,
             wt_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             r: f32,
             g: f32,
             b: f32,
             a: f32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_widget_set_color(
                    bytes,
                    entity_bits,
                    $crate::host_dispatch::GuestSpan::new(wt_ptr, wt_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    [r, g, b, a],
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_widget_set_vec2",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             wt_ptr: i32,
             wt_len: i32,
             prop_ptr: i32,
             prop_len: i32,
             x: f32,
             y: f32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_widget_set_vec2(
                    bytes,
                    entity_bits,
                    $crate::host_dispatch::GuestSpan::new(wt_ptr, wt_len),
                    $crate::host_dispatch::GuestSpan::new(prop_ptr, prop_len),
                    [x, y],
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_anim_play",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             clip_ptr: i32,
             clip_len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_anim_play(
                    bytes,
                    entity_bits,
                    $crate::host_dispatch::GuestSpan::new(clip_ptr, clip_len),
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_anim_stop",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             clip_ptr: i32,
             clip_len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_anim_stop(
                    bytes,
                    entity_bits,
                    $crate::host_dispatch::GuestSpan::new(clip_ptr, clip_len),
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_theme_set",
            |mut caller: $caller_ty<'_, $state_ty>, ptr: i32, len: i32| -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state
                    .host
                    .queue_ui_theme_set(bytes, $crate::host_dispatch::GuestSpan::new(ptr, len));
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_locale_set",
            |mut caller: $caller_ty<'_, $state_ty>, ptr: i32, len: i32| -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state
                    .host
                    .queue_ui_locale_set(bytes, $crate::host_dispatch::GuestSpan::new(ptr, len));
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_list_set_count",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, count: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_ui_list_set_count(entity_bits, count);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_list_scroll_to",
            |mut caller: $caller_ty<'_, $state_ty>, entity_bits: u64, index: u32| {
                caller
                    .data_mut()
                    .host
                    .queue_ui_list_scroll_to(entity_bits, index);
            },
        )
        .map_err(|e| e.to_string())?;

        l.func_wrap(
            $crate::abi_contract::AEON_IMPORT_MODULE,
            "ae_ui_action_trigger",
            |mut caller: $caller_ty<'_, $state_ty>,
             entity_bits: u64,
             ptr: i32,
             len: i32|
             -> Result<(), $err_ty> {
                let mem = $caller_mem(&mut caller)?;
                let (bytes, state) = mem.data_and_store_mut(&mut caller);
                state.host.queue_ui_action_trigger(
                    bytes,
                    entity_bits,
                    $crate::host_dispatch::GuestSpan::new(ptr, len),
                );
                Ok(())
            },
        )
        .map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    }};
}
