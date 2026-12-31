// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai scene lifecycle hook dispatchers routing [`SceneScriptEvent`] and [`EntityAwakeEvent`]
//! payloads onto script callbacks (`on_scene_unloading`, `on_scene_unloaded`, `on_awake`,
//! `on_scene_loaded`, `on_active_scene_changed`, `on_scene_load_failed`).
//!
//! Note: `on_destroy` is dispatched directly via `ScriptLifecyclePhase::Destroy`.

use crate::instance::RhaiInstance;
use ae_plugin_api::SceneLoadMode;
use ae_scripting::{SceneErrorCode, SceneScriptEvent, ScriptHostContext};

fn scene_error_code_str(code: SceneErrorCode) -> &'static str {
    match code {
        SceneErrorCode::NotFound => "not_found",
        SceneErrorCode::InvalidPath => "invalid_path",
        SceneErrorCode::DecodeFailed => "decode_failed",
        SceneErrorCode::DimensionMismatch => "dimension_mismatch",
        SceneErrorCode::CannotUnloadLastScene => "cannot_unload_last_scene",
        SceneErrorCode::SceneNotLoaded => "scene_not_loaded",
        SceneErrorCode::Cancelled => "cancelled",
        SceneErrorCode::QuotaExceeded => "quota_exceeded",
    }
}

fn scene_mode_str(mode: SceneLoadMode) -> &'static str {
    match mode {
        SceneLoadMode::Single => "single",
        SceneLoadMode::Additive => "additive",
    }
}

impl RhaiInstance {
    pub(super) fn dispatch_entity_awake(
        &mut self,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().awake;
        if let Some(name) = hook.pick("ae_on_awake", "on_awake", 1) {
            let _ = self.call_hook(name, "Awake", (self.entity_handle(),), ctx)?;
        } else if let Some(name) = hook.pick("ae_on_awake", "on_awake", 0) {
            let _ = self.call_hook(name, "Awake", (), ctx)?;
        }
        Ok(())
    }

    pub(super) fn dispatch_scene_event(
        &mut self,
        event: &SceneScriptEvent,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        match event {
            SceneScriptEvent::Unloading { handle, name } => {
                let hook = self.hooks().scene_unloading;
                let h = handle.to_i64_lossless().unwrap_or(0);
                let n = name.clone();
                if let Some(fn_name) = hook.pick("ae_on_scene_unloading", "on_scene_unloading", 3) {
                    let _ = self.call_hook(
                        fn_name,
                        "SceneUnloading",
                        (self.entity_handle(), h, n),
                        ctx,
                    )?;
                } else if let Some(fn_name) =
                    hook.pick("ae_on_scene_unloading", "on_scene_unloading", 2)
                {
                    let _ = self.call_hook(fn_name, "SceneUnloading", (h, n), ctx)?;
                }
            }
            SceneScriptEvent::Unloaded { handle, name } => {
                let hook = self.hooks().scene_unloaded;
                let h = handle.to_i64_lossless().unwrap_or(0);
                let n = name.clone();
                if let Some(fn_name) = hook.pick("ae_on_scene_unloaded", "on_scene_unloaded", 3) {
                    let _ = self.call_hook(
                        fn_name,
                        "SceneUnloaded",
                        (self.entity_handle(), h, n),
                        ctx,
                    )?;
                } else if let Some(fn_name) =
                    hook.pick("ae_on_scene_unloaded", "on_scene_unloaded", 2)
                {
                    let _ = self.call_hook(fn_name, "SceneUnloaded", (h, n), ctx)?;
                }
            }
            SceneScriptEvent::Loaded { handle, name, mode } => {
                let hook = self.hooks().scene_loaded;
                let h = handle.to_i64_lossless().unwrap_or(0);
                let n = name.clone();
                let m = scene_mode_str(*mode).to_owned();
                if let Some(fn_name) = hook.pick("ae_on_scene_loaded", "on_scene_loaded", 4) {
                    let _ = self.call_hook(
                        fn_name,
                        "SceneLoaded",
                        (self.entity_handle(), h, n, m),
                        ctx,
                    )?;
                } else if let Some(fn_name) = hook.pick("ae_on_scene_loaded", "on_scene_loaded", 3)
                {
                    let _ = self.call_hook(fn_name, "SceneLoaded", (h, n, m), ctx)?;
                }
            }
            SceneScriptEvent::ActiveSceneChanged { prev, next } => {
                let hook = self.hooks().active_scene_changed;
                let p = prev.to_i64_lossless().unwrap_or(0);
                let n = next.to_i64_lossless().unwrap_or(0);
                if let Some(fn_name) =
                    hook.pick("ae_on_active_scene_changed", "on_active_scene_changed", 3)
                {
                    let _ = self.call_hook(
                        fn_name,
                        "ActiveSceneChanged",
                        (self.entity_handle(), p, n),
                        ctx,
                    )?;
                } else if let Some(fn_name) =
                    hook.pick("ae_on_active_scene_changed", "on_active_scene_changed", 2)
                {
                    let _ = self.call_hook(fn_name, "ActiveSceneChanged", (p, n), ctx)?;
                }
            }
            SceneScriptEvent::LoadFailed {
                op_id,
                target,
                error_code,
            } => {
                let hook = self.hooks().scene_load_failed;
                let oid = op_id.to_i64_lossless().unwrap_or(0);
                let t = target.clone();
                let err = scene_error_code_str(*error_code).to_owned();
                if let Some(fn_name) =
                    hook.pick("ae_on_scene_load_failed", "on_scene_load_failed", 4)
                {
                    let _ = self.call_hook(
                        fn_name,
                        "SceneLoadFailed",
                        (self.entity_handle(), oid, t, err),
                        ctx,
                    )?;
                } else if let Some(fn_name) =
                    hook.pick("ae_on_scene_load_failed", "on_scene_load_failed", 3)
                {
                    let _ = self.call_hook(fn_name, "SceneLoadFailed", (oid, t, err), ctx)?;
                }
            }
        }
        Ok(())
    }
}
