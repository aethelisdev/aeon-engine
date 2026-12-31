// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared Step-6 animator export encoding and hook invocation macro eliminating duplicated
//! `animator_hooks.rs` logic across `WasmiBackend` and `WasmtimeBackend`.

use ae_scripting::AnimationWindowPhase;

/// Encodes [`AnimationWindowPhase`] into the canonical C-ABI window phase integer passed to guest exports.
#[must_use]
pub const fn encode_window_phase(phase: AnimationWindowPhase) -> u32 {
    match phase {
        AnimationWindowPhase::Point | AnimationWindowPhase::Start => 0,
        AnimationWindowPhase::Tick => 1,
        AnimationWindowPhase::End => 2,
    }
}

/// Implements shared Step-6 animator export dispatchers and [`ae_scripting::ScriptInstance::invoke_extension_hook`]
/// routing for any WASM backend instance struct.
#[macro_export]
macro_rules! impl_wasm_animator_hooks {
    (
        instance: $inst_ty:ty,
        func_ref: $fn_mode:ident,
        entity_bits: |$e_self:ident| $e_bits:expr,
        write_scratch: |$s_self:ident, $s_bytes:ident| $write_fn:expr,
        get_event: |$ge_self:ident| $get_event:expr,
        get_window: |$gw_self:ident| $get_window:expr,
        get_enter: |$gn_self:ident| $get_enter:expr,
        get_exit: |$gx_self:ident| $get_exit:expr,
        get_joint_broken_2d: |$gj_self:ident| $get_jb2d:expr,
        run_resumable: |$r_self:ident, $r_func:ident, $r_params:ident, $r_ctx:ident, $r_export:ident| $run_fn:expr
    ) => {
        impl $inst_ty {
            fn write_name_to_scratch_or_empty(&mut self, name: &str) -> (i32, i32) {
                if name.is_empty() {
                    return (0, 0);
                }
                let $s_bytes = name.as_bytes();
                let $s_self = &mut *self;
                if let Some(ptr) = $write_fn {
                    return (ptr, i32::try_from($s_bytes.len()).unwrap_or(0));
                }
                // Fall back to the longest valid UTF-8 prefix that fits guest scratch memory.
                let mut end = name.len().min($crate::abi_contract::HOST_SCRATCH_CAPACITY);
                while end > 0 {
                    while end > 0 && !name.is_char_boundary(end) {
                        end -= 1;
                    }
                    let $s_bytes = &name.as_bytes()[..end];
                    let $s_self = &mut *self;
                    if let Some(ptr) = $write_fn {
                        return (ptr, i32::try_from(end).unwrap_or(0));
                    }
                    end = end.saturating_div(2);
                }
                (0, 0)
            }

            pub(super) fn dispatch_extension_hook(
                &mut self,
                hook: &dyn std::any::Any,
                ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                if let Some(jb) = hook.downcast_ref::<ae_scripting::JointBrokenScriptEvent2D>() {
                    return self.dispatch_joint_broken_2d(jb, ctx);
                }
                if let Some(ui) = hook.downcast_ref::<ae_scripting::UiScriptEvent>() {
                    return self.dispatch_ui_extension_hook(ui, ctx);
                }
                if hook
                    .downcast_ref::<ae_scripting::EntityAwakeEvent>()
                    .is_some()
                {
                    return self.dispatch_scene_awake_hook(ctx);
                }
                if let Some(scene) = hook.downcast_ref::<ae_scripting::SceneScriptEvent>() {
                    return self.dispatch_scene_extension_hook(scene, ctx);
                }
                let Some(ev) = hook.downcast_ref::<ae_scripting::AnimatorScriptEvent>() else {
                    return Ok(());
                };
                match ev {
                    ae_scripting::AnimatorScriptEvent::PointEvent {
                        event_name,
                        event_id,
                        float_val,
                        int_val,
                        ..
                    } => self
                        .dispatch_animation_event(event_name, *event_id, *float_val, *int_val, ctx),
                    ae_scripting::AnimatorScriptEvent::EventWindow {
                        event_name,
                        event_id,
                        phase,
                        float_val,
                        int_val,
                        ..
                    } => self.dispatch_animation_event_window(
                        event_name, *event_id, *phase, *float_val, *int_val, ctx,
                    ),
                    ae_scripting::AnimatorScriptEvent::StateTransition {
                        layer_id,
                        state_name,
                        state_id,
                        phase,
                        ..
                    } => self.dispatch_animator_state_change(
                        *layer_id,
                        state_name,
                        *state_id,
                        *phase == ae_scripting::AnimatorStatePhase::Enter,
                        ctx,
                    ),
                }
            }

            pub(super) fn dispatch_animation_event(
                &mut self,
                event_name: &str,
                event_id: u32,
                float_val: f32,
                int_val: i32,
                $r_ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                let $ge_self = &*self;
                let Some($r_func) = $get_event else {
                    return Ok(());
                };
                let (ptr, len) = self.write_name_to_scratch_or_empty(event_name);
                let $e_self = &*self;
                let $r_params = ($e_bits, event_id, ptr, len, float_val, int_val);
                let $r_export = $crate::abi_contract::EXPORT_ON_ANIMATION_EVENT;
                let $r_self = self;
                $run_fn
            }

            pub(super) fn dispatch_animation_event_window(
                &mut self,
                event_name: &str,
                event_id: u32,
                phase: ae_scripting::AnimationWindowPhase,
                float_val: f32,
                int_val: i32,
                $r_ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                let $gw_self = &*self;
                let Some($r_func) = $get_window else {
                    return Ok(());
                };
                let phase_u32 = $crate::abi_binder::encode_window_phase(phase);
                let (ptr, len) = self.write_name_to_scratch_or_empty(event_name);
                let $e_self = &*self;
                let $r_params = ($e_bits, event_id, phase_u32, ptr, len, float_val, int_val);
                let $r_export = $crate::abi_contract::EXPORT_ON_ANIMATION_EVENT_WINDOW;
                let $r_self = self;
                $run_fn
            }

            pub(super) fn dispatch_animator_state_change(
                &mut self,
                layer_id: u32,
                state_name: &str,
                state_id: u32,
                entering: bool,
                $r_ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                let (func_opt, $r_export) = if entering {
                    let $gn_self = &*self;
                    ($get_enter, $crate::abi_contract::EXPORT_ON_STATE_ENTER)
                } else {
                    let $gx_self = &*self;
                    ($get_exit, $crate::abi_contract::EXPORT_ON_STATE_EXIT)
                };
                let Some($r_func) = func_opt else {
                    return Ok(());
                };
                let (ptr, len) = self.write_name_to_scratch_or_empty(state_name);
                let $e_self = &*self;
                let $r_params = ($e_bits, layer_id, state_id, ptr, len);
                let $r_self = self;
                $run_fn
            }

            pub(super) fn dispatch_joint_broken_2d(
                &mut self,
                ev: &ae_scripting::JointBrokenScriptEvent2D,
                $r_ctx: &mut ae_scripting::ScriptHostContext<'_>,
            ) -> Result<(), String> {
                let $gj_self = &*self;
                let Some($r_func) = $get_jb2d else {
                    return Ok(());
                };
                let $e_self = &*self;
                let $r_params = (
                    $e_bits,
                    ev.connected_entity_bits,
                    ev.dynamic_joint_id,
                    ev.peak_force,
                    ev.peak_torque,
                );
                let $r_export = $crate::abi_contract::EXPORT_ON_JOINT_BROKEN_2D;
                let $r_self = self;
                $run_fn
            }
        }
    };
}
