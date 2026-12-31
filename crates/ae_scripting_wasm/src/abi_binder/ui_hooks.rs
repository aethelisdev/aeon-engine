// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared UI export resolution and `UiScriptEvent` hook dispatch macros eliminating duplicate
//! `Wasmi` and `Wasmtime` wiring.

#[doc(hidden)]
#[macro_export]
macro_rules! define_wasm_ui_exports {
    ($typed_func:ident, $instance_ty:ident, $store_ty:ty, wasmi) => {
        #[derive(Clone)]
        pub(super) struct CachedUiExports {
            on_click: Option<$typed_func<(u64, u64), ()>>,
            on_pointer_down: Option<$typed_func<(u64, u64, u32), ()>>,
            on_pointer_up: Option<$typed_func<(u64, u64, u32), ()>>,
            on_value_changed: Option<$typed_func<(u64, u64, i32, i32, i32, i32, f32), ()>>,
            on_submit: Option<$typed_func<(u64, u64, i32, i32), ()>>,
            on_focus: Option<$typed_func<(u64, u64, i32, u32), ()>>,
            on_screen_transition: Option<$typed_func<(u64, i32, i32, i32), ()>>,
            on_drag: Option<$typed_func<(u64, u64, u64, u32, i32, i32), ()>>,
            on_action: Option<$typed_func<(u64, u64, i32, i32), ()>>,
            on_list_bind: Option<$typed_func<(u64, u64, u64, u32, i32, i32), ()>>,
        }

        impl CachedUiExports {
            fn resolve(instance: &$instance_ty, store: &$store_ty) -> Self {
                use $crate::abi_contract::{
                    EXPORT_ON_UI_ACTION, EXPORT_ON_UI_CLICK, EXPORT_ON_UI_DRAG, EXPORT_ON_UI_FOCUS,
                    EXPORT_ON_UI_LIST_BIND, EXPORT_ON_UI_POINTER_DOWN, EXPORT_ON_UI_POINTER_UP,
                    EXPORT_ON_UI_SCREEN_TRANSITION, EXPORT_ON_UI_SUBMIT,
                    EXPORT_ON_UI_VALUE_CHANGED,
                };
                Self {
                    on_click: instance.get_typed_func(store, EXPORT_ON_UI_CLICK).ok(),
                    on_pointer_down: instance
                        .get_typed_func(store, EXPORT_ON_UI_POINTER_DOWN)
                        .ok(),
                    on_pointer_up: instance.get_typed_func(store, EXPORT_ON_UI_POINTER_UP).ok(),
                    on_value_changed: instance
                        .get_typed_func(store, EXPORT_ON_UI_VALUE_CHANGED)
                        .ok(),
                    on_submit: instance.get_typed_func(store, EXPORT_ON_UI_SUBMIT).ok(),
                    on_focus: instance.get_typed_func(store, EXPORT_ON_UI_FOCUS).ok(),
                    on_screen_transition: instance
                        .get_typed_func(store, EXPORT_ON_UI_SCREEN_TRANSITION)
                        .ok(),
                    on_drag: instance.get_typed_func(store, EXPORT_ON_UI_DRAG).ok(),
                    on_action: instance.get_typed_func(store, EXPORT_ON_UI_ACTION).ok(),
                    on_list_bind: instance.get_typed_func(store, EXPORT_ON_UI_LIST_BIND).ok(),
                }
            }
        }
    };
    ($typed_func:ident, $instance_ty:ident, $store_ty:ty, wasmtime) => {
        #[derive(Clone)]
        pub(super) struct CachedUiExports {
            on_click: Option<$typed_func<(u64, u64), ()>>,
            on_pointer_down: Option<$typed_func<(u64, u64, u32), ()>>,
            on_pointer_up: Option<$typed_func<(u64, u64, u32), ()>>,
            on_value_changed: Option<$typed_func<(u64, u64, i32, i32, i32, i32, f32), ()>>,
            on_submit: Option<$typed_func<(u64, u64, i32, i32), ()>>,
            on_focus: Option<$typed_func<(u64, u64, i32, u32), ()>>,
            on_screen_transition: Option<$typed_func<(u64, i32, i32, i32), ()>>,
            on_drag: Option<$typed_func<(u64, u64, u64, u32, i32, i32), ()>>,
            on_action: Option<$typed_func<(u64, u64, i32, i32), ()>>,
            on_list_bind: Option<$typed_func<(u64, u64, u64, u32, i32, i32), ()>>,
        }

        impl CachedUiExports {
            fn resolve(instance: &$instance_ty, store: &mut $store_ty) -> Self {
                use $crate::abi_contract::{
                    EXPORT_ON_UI_ACTION, EXPORT_ON_UI_CLICK, EXPORT_ON_UI_DRAG, EXPORT_ON_UI_FOCUS,
                    EXPORT_ON_UI_LIST_BIND, EXPORT_ON_UI_POINTER_DOWN, EXPORT_ON_UI_POINTER_UP,
                    EXPORT_ON_UI_SCREEN_TRANSITION, EXPORT_ON_UI_SUBMIT,
                    EXPORT_ON_UI_VALUE_CHANGED,
                };
                Self {
                    on_click: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_CLICK)
                        .ok(),
                    on_pointer_down: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_POINTER_DOWN)
                        .ok(),
                    on_pointer_up: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_POINTER_UP)
                        .ok(),
                    on_value_changed: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_VALUE_CHANGED)
                        .ok(),
                    on_submit: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_SUBMIT)
                        .ok(),
                    on_focus: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_FOCUS)
                        .ok(),
                    on_screen_transition: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_SCREEN_TRANSITION)
                        .ok(),
                    on_drag: instance.get_typed_func(&mut *store, EXPORT_ON_UI_DRAG).ok(),
                    on_action: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_ACTION)
                        .ok(),
                    on_list_bind: instance
                        .get_typed_func(&mut *store, EXPORT_ON_UI_LIST_BIND)
                        .ok(),
                }
            }
        }
    };
}

/// Implements `dispatch_ui_extension_hook` over any WASM backend instance struct cleanly.
#[macro_export]
macro_rules! impl_wasm_ui_hooks {
    (@take copy, $e:expr) => {
        $e
    };
    (@take clone, $e:expr) => {
        $e.clone()
    };
    (
        instance: $inst_ty:ty,
        func_ref: $fn_mode:ident,
        entity_bits: |$e_self:ident| $e_bits:expr,
        write_scratch: |$s_self:ident, $s_bytes:ident| $write_fn:expr,
        ui_exports: |$u_self:ident| $ui_exp:expr,
        run_resumable: |$r_self:ident, $r_func:ident, $r_params:ident, $r_ctx:ident, $r_export:ident| $run_fn:expr
    ) => {
        impl $inst_ty {
            fn write_two_strings_to_scratch(&mut self, a: &str, b: &str) -> (i32, i32, i32, i32) {
                let ab = a.as_bytes();
                let bb = b.as_bytes();
                if ab.is_empty() && bb.is_empty() {
                    return (0, 0, 0, 0);
                }
                let mut combined = Vec::with_capacity(ab.len() + bb.len());
                combined.extend_from_slice(ab);
                combined.extend_from_slice(bb);
                let $s_bytes = combined.as_slice();
                let $s_self = self;
                if let Some(base) = $write_fn {
                    let a_len = i32::try_from(ab.len()).unwrap_or(0);
                    let b_len = i32::try_from(bb.len()).unwrap_or(0);
                    let b_ptr = if b_len > 0 { base + a_len } else { 0 };
                    let a_ptr = if a_len > 0 { base } else { 0 };
                    (a_ptr, a_len, b_ptr, b_len)
                } else {
                    (0, 0, 0, 0)
                }
            }

            pub(super) fn dispatch_ui_extension_hook(
                &mut self,
                ev: &ae_scripting::UiScriptEvent,
                ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                let ebits = {
                    let $e_self = &*self;
                    $e_bits
                };
                match ev {
                    ae_scripting::UiScriptEvent::Click { entity_bits } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_click)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let $r_params = (ebits, *entity_bits);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_CLICK;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::PointerDown {
                        entity_bits,
                        button,
                    } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_pointer_down)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let $r_params = (ebits, *entity_bits, u32::from(*button));
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_POINTER_DOWN;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::PointerUp {
                        entity_bits,
                        button,
                    } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_pointer_up)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let $r_params = (ebits, *entity_bits, u32::from(*button));
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_POINTER_UP;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::ValueChanged {
                        entity_bits,
                        property,
                        value,
                        ..
                    } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_value_changed)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let (text_repr, float_val) = match value {
                            ae_scripting::UiScriptValue::Text(s) => (s.clone(), 0.0),
                            ae_scripting::UiScriptValue::Bool(b) => {
                                (if *b { "true" } else { "false" }.to_string(), 0.0)
                            }
                            ae_scripting::UiScriptValue::Color([r, g, b, a]) => {
                                (format!("{r},{g},{b},{a}"), *r)
                            }
                            ae_scripting::UiScriptValue::Vec2([x, y]) => {
                                (format!("{x},{y}"), *x)
                            }
                            ae_scripting::UiScriptValue::Vec3([x, y, z]) => {
                                (format!("{x},{y},{z}"), *x)
                            }
                            _ => (String::new(), value.as_float().unwrap_or(0.0)),
                        };
                        let (pp, pl, vp, vl) = self.write_two_strings_to_scratch(property, &text_repr);
                        let $r_params = (ebits, *entity_bits, pp, pl, vp, vl, float_val);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_VALUE_CHANGED;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::Submit { entity_bits, text } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_submit)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(text);
                        let $r_params = (ebits, *entity_bits, ptr, len);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_SUBMIT;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::FocusChanged {
                        entity_bits,
                        focused,
                        player_index,
                    } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_focus)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let $r_params = (ebits, *entity_bits, i32::from(*focused), u32::from(*player_index));
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_FOCUS;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::ScreenTransition { route, entered, .. } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_screen_transition)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(route);
                        let $r_params = (ebits, ptr, len, i32::from(*entered));
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_SCREEN_TRANSITION;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::DragEvent {
                        source_bits,
                        target_bits,
                        kind,
                        payload_key,
                    } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_drag)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(payload_key);
                        let $r_params = (ebits, *source_bits, *target_bits, *kind as u32, ptr, len);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_DRAG;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::ActionTriggered {
                        entity_bits,
                        action_name,
                    } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_action)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(action_name);
                        let $r_params = (ebits, *entity_bits, ptr, len);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_ACTION;
                        let $r_self = self;
                        $run_fn
                    }
                    ae_scripting::UiScriptEvent::VirtualListBindItem {
                        list_entity_bits,
                        item_entity_bits,
                        data_index,
                        data_key,
                    } => {
                        let func = {
                            let $u_self = &*self;
                            $crate::impl_wasm_ui_hooks!(@take $fn_mode, $ui_exp.on_list_bind)
                        };
                        let Some($r_func) = func else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(data_key);
                        let $r_params = (
                            ebits,
                            *list_entity_bits,
                            *item_entity_bits,
                            u32::try_from(*data_index).unwrap_or(u32::MAX),
                            ptr,
                            len,
                        );
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_UI_LIST_BIND;
                        let $r_self = self;
                        $run_fn
                    }
                }
            }
        }
    };
}
