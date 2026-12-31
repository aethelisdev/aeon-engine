// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared scene export resolution and `SceneScriptEvent` / `EntityAwakeEvent` hook dispatch
//! macros eliminating duplicated `Wasmi` and `Wasmtime` scene hook wiring.

#[doc(hidden)]
#[macro_export]
macro_rules! define_wasm_scene_exports {
    ($typed_func:ident, $instance_ty:ident, $store_ty:ty, wasmi) => {
        #[derive(Clone)]
        pub(super) struct CachedSceneExports {
            pub(super) on_awake: Option<$typed_func<u64, ()>>,
            on_scene_unloading: Option<$typed_func<(u64, i64, i32, i32), ()>>,
            on_scene_unloaded: Option<$typed_func<(u64, i64, i32, i32), ()>>,
            on_scene_loaded: Option<$typed_func<(u64, i64, i32, i32, u32), ()>>,
            on_active_scene_changed: Option<$typed_func<(u64, i64, i64), ()>>,
            on_scene_load_failed: Option<$typed_func<(u64, i64, i32, i32, u32), ()>>,
        }

        impl CachedSceneExports {
            fn resolve(instance: &$instance_ty, store: &$store_ty) -> Self {
                use $crate::abi_contract::{
                    EXPORT_ON_ACTIVE_SCENE_CHANGED, EXPORT_ON_AWAKE, EXPORT_ON_SCENE_LOAD_FAILED,
                    EXPORT_ON_SCENE_LOADED, EXPORT_ON_SCENE_UNLOADED, EXPORT_ON_SCENE_UNLOADING,
                };
                Self {
                    on_awake: instance.get_typed_func(store, EXPORT_ON_AWAKE).ok(),
                    on_scene_unloading: instance
                        .get_typed_func(store, EXPORT_ON_SCENE_UNLOADING)
                        .ok(),
                    on_scene_unloaded: instance
                        .get_typed_func(store, EXPORT_ON_SCENE_UNLOADED)
                        .ok(),
                    on_scene_loaded: instance.get_typed_func(store, EXPORT_ON_SCENE_LOADED).ok(),
                    on_active_scene_changed: instance
                        .get_typed_func(store, EXPORT_ON_ACTIVE_SCENE_CHANGED)
                        .ok(),
                    on_scene_load_failed: instance
                        .get_typed_func(store, EXPORT_ON_SCENE_LOAD_FAILED)
                        .ok(),
                }
            }
        }
    };
    ($typed_func:ident, $instance_ty:ident, $store_ty:ty, wasmtime) => {
        #[derive(Clone)]
        pub(super) struct CachedSceneExports {
            pub(super) on_awake: Option<$typed_func<u64, ()>>,
            on_scene_unloading: Option<$typed_func<(u64, i64, i32, i32), ()>>,
            on_scene_unloaded: Option<$typed_func<(u64, i64, i32, i32), ()>>,
            on_scene_loaded: Option<$typed_func<(u64, i64, i32, i32, u32), ()>>,
            on_active_scene_changed: Option<$typed_func<(u64, i64, i64), ()>>,
            on_scene_load_failed: Option<$typed_func<(u64, i64, i32, i32, u32), ()>>,
        }

        impl CachedSceneExports {
            fn resolve(instance: &$instance_ty, store: &mut $store_ty) -> Self {
                use $crate::abi_contract::{
                    EXPORT_ON_ACTIVE_SCENE_CHANGED, EXPORT_ON_AWAKE, EXPORT_ON_SCENE_LOAD_FAILED,
                    EXPORT_ON_SCENE_LOADED, EXPORT_ON_SCENE_UNLOADED, EXPORT_ON_SCENE_UNLOADING,
                };
                Self {
                    on_awake: instance.get_typed_func(&mut *store, EXPORT_ON_AWAKE).ok(),
                    on_scene_unloading: instance
                        .get_typed_func(&mut *store, EXPORT_ON_SCENE_UNLOADING)
                        .ok(),
                    on_scene_unloaded: instance
                        .get_typed_func(&mut *store, EXPORT_ON_SCENE_UNLOADED)
                        .ok(),
                    on_scene_loaded: instance
                        .get_typed_func(&mut *store, EXPORT_ON_SCENE_LOADED)
                        .ok(),
                    on_active_scene_changed: instance
                        .get_typed_func(&mut *store, EXPORT_ON_ACTIVE_SCENE_CHANGED)
                        .ok(),
                    on_scene_load_failed: instance
                        .get_typed_func(&mut *store, EXPORT_ON_SCENE_LOAD_FAILED)
                        .ok(),
                }
            }
        }
    };
}

/// Encodes [`ae_scripting::SceneErrorCode`] into a stable numeric ABI code (`0..=7`).
#[must_use]
pub const fn encode_scene_error_code(code: ae_scripting::SceneErrorCode) -> u32 {
    match code {
        ae_scripting::SceneErrorCode::NotFound => 0,
        ae_scripting::SceneErrorCode::InvalidPath => 1,
        ae_scripting::SceneErrorCode::DecodeFailed => 2,
        ae_scripting::SceneErrorCode::DimensionMismatch => 3,
        ae_scripting::SceneErrorCode::CannotUnloadLastScene => 4,
        ae_scripting::SceneErrorCode::SceneNotLoaded => 5,
        ae_scripting::SceneErrorCode::Cancelled => 6,
        ae_scripting::SceneErrorCode::QuotaExceeded => 7,
    }
}

/// Implements `dispatch_scene_awake_hook` and `dispatch_scene_extension_hook` over any WASM
/// backend instance struct cleanly with zero duplicated hook plumbing.
#[macro_export]
macro_rules! impl_wasm_scene_hooks {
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
        scene_exports: |$sc_self:ident| $sc_exp:expr,
        run_resumable: |$r_self:ident, $r_func:ident, $r_params:ident, $r_ctx:ident, $r_export:ident| $run_fn:expr
    ) => {
        impl $inst_ty {
            pub(super) fn dispatch_scene_awake_hook(
                &mut self,
                ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                let $sc_self = &*self;
                let Some(f) =
                    $crate::impl_wasm_scene_hooks!(@take $fn_mode, $sc_exp.on_awake)
                else {
                    return Ok(());
                };
                let $e_self = &*self;
                let ent = $e_bits;
                let $r_self = self;
                let $r_func = f;
                let $r_params = ent;
                let $r_ctx = ctx;
                let $r_export = $crate::abi_contract::EXPORT_ON_AWAKE;
                $run_fn
            }

            pub(super) fn dispatch_scene_extension_hook(
                &mut self,
                ev: &ae_scripting::SceneScriptEvent,
                ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                match ev {
                    ae_scripting::SceneScriptEvent::Unloading { handle, name } => {
                        let $sc_self = &*self;
                        let Some(f) = $crate::impl_wasm_scene_hooks!(
                            @take $fn_mode, $sc_exp.on_scene_unloading
                        ) else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(name);
                        let h = handle.to_i64_lossless().unwrap_or(0);
                        let $e_self = &*self;
                        let ent = $e_bits;
                        let $r_self = self;
                        let $r_func = f;
                        let $r_params = (ent, h, ptr, len);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_SCENE_UNLOADING;
                        $run_fn
                    }
                    ae_scripting::SceneScriptEvent::Unloaded { handle, name } => {
                        let $sc_self = &*self;
                        let Some(f) = $crate::impl_wasm_scene_hooks!(
                            @take $fn_mode, $sc_exp.on_scene_unloaded
                        ) else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(name);
                        let h = handle.to_i64_lossless().unwrap_or(0);
                        let $e_self = &*self;
                        let ent = $e_bits;
                        let $r_self = self;
                        let $r_func = f;
                        let $r_params = (ent, h, ptr, len);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_SCENE_UNLOADED;
                        $run_fn
                    }
                    ae_scripting::SceneScriptEvent::Loaded { handle, name, mode } => {
                        let $sc_self = &*self;
                        let Some(f) = $crate::impl_wasm_scene_hooks!(
                            @take $fn_mode, $sc_exp.on_scene_loaded
                        ) else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(name);
                        let h = handle.to_i64_lossless().unwrap_or(0);
                        let m = match mode {
                            ae_plugin_api::SceneLoadMode::Single => 0u32,
                            ae_plugin_api::SceneLoadMode::Additive => 1u32,
                        };
                        let $e_self = &*self;
                        let ent = $e_bits;
                        let $r_self = self;
                        let $r_func = f;
                        let $r_params = (ent, h, ptr, len, m);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_SCENE_LOADED;
                        $run_fn
                    }
                    ae_scripting::SceneScriptEvent::ActiveSceneChanged { prev, next } => {
                        let $sc_self = &*self;
                        let Some(f) = $crate::impl_wasm_scene_hooks!(
                            @take $fn_mode, $sc_exp.on_active_scene_changed
                        ) else {
                            return Ok(());
                        };
                        let p = prev.to_i64_lossless().unwrap_or(0);
                        let n = next.to_i64_lossless().unwrap_or(0);
                        let $e_self = &*self;
                        let ent = $e_bits;
                        let $r_self = self;
                        let $r_func = f;
                        let $r_params = (ent, p, n);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_ACTIVE_SCENE_CHANGED;
                        $run_fn
                    }
                    ae_scripting::SceneScriptEvent::LoadFailed {
                        op_id,
                        target,
                        error_code,
                    } => {
                        let $sc_self = &*self;
                        let Some(f) = $crate::impl_wasm_scene_hooks!(
                            @take $fn_mode, $sc_exp.on_scene_load_failed
                        ) else {
                            return Ok(());
                        };
                        let (ptr, len) = self.write_name_to_scratch_or_empty(target);
                        let oid = op_id.to_i64_lossless().unwrap_or(0);
                        let code = $crate::abi_binder::encode_scene_error_code(*error_code);
                        let $e_self = &*self;
                        let ent = $e_bits;
                        let $r_self = self;
                        let $r_func = f;
                        let $r_params = (ent, oid, ptr, len, code);
                        let $r_ctx = ctx;
                        let $r_export = $crate::abi_contract::EXPORT_ON_SCENE_LOAD_FAILED;
                        $run_fn
                    }
                }
            }
        }
    };
}
