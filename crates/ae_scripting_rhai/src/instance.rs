// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated per-entity Rhai AST/Scope runtime instance (`ScriptInstance: Send`), callback
//! arity resolution, persistent per-entity state, and fault-safe execution wrapper.

use crate::bridge::{RhaiCommandSink, run_with_host_bridge};
use crate::properties::{
    apply_scope_overrides, export_scope_fields, import_scope_fields, read_scope_property,
};
use crate::timers::{RhaiTimerRegistry, RhaiTimerTarget, trampoline_for_fn_ptr};
use crate::types::{EntityHandle, RhaiVec3};
use crate::watch_repl::{WatchEvalTarget, eval_watch_expression};
use ae_plugin_api::ScriptPropertyValue;
use ae_scripting::{
    AnimationWindowPhase, AnimatorScriptEvent, AnimatorStatePhase, HostSignal, ScriptHostContext,
    ScriptInstance, ScriptLifecyclePhase, ScriptStateSnapshot, SymbolId, SymbolInterner,
};
use rhai::{AST, CallFnOptions, Dynamic, Engine, EvalAltResult, FuncArgs, Scope};
use std::any::Any;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, Default)]
struct CallbackArity {
    has_zero: bool,
    has_one: bool,
    has_two: bool,
    has_three: bool,
    has_four: bool,
    has_five: bool,
}

impl CallbackArity {
    fn record(&mut self, arity: usize) {
        match arity {
            0 => self.has_zero = true,
            1 => self.has_one = true,
            2 => self.has_two = true,
            3 => self.has_three = true,
            4 => self.has_four = true,
            5 => self.has_five = true,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Default)]
struct NamedHook {
    ae_prefixed: CallbackArity,
    plain: CallbackArity,
}

impl NamedHook {
    fn has_up_to(&self, max_arity: usize) -> bool {
        let check = |a: &CallbackArity| {
            a.has_zero || (max_arity >= 1 && a.has_one) || (max_arity >= 2 && a.has_two)
        };
        check(&self.ae_prefixed) || check(&self.plain)
    }

    fn pick(
        &self,
        ae_name: &'static str,
        plain_name: &'static str,
        arity: usize,
    ) -> Option<&'static str> {
        let has = |a: &CallbackArity| match arity {
            0 => a.has_zero,
            1 => a.has_one,
            2 => a.has_two,
            3 => a.has_three,
            4 => a.has_four,
            5 => a.has_five,
            _ => false,
        };
        if has(&self.ae_prefixed) {
            Some(ae_name)
        } else if has(&self.plain) {
            Some(plain_name)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Default)]
struct RhaiHookTable {
    validate: NamedHook,
    start: NamedHook,
    fixed_update: NamedHook,
    update: NamedHook,
    late_update: NamedHook,
    destroy: NamedHook,
    collision_enter: NamedHook,
    collision_exit: NamedHook,
    trigger_enter: NamedHook,
    trigger_exit: NamedHook,
    signal: NamedHook,
    timer: NamedHook,
    custom_call: NamedHook,
    animation_event: NamedHook,
    animation_event_window: NamedHook,
    state_enter: NamedHook,
    state_exit: NamedHook,
}

impl RhaiHookTable {
    fn scan(ast: &AST) -> Self {
        let mut table = Self::default();
        for meta in ast.iter_functions() {
            let arity = meta.params.len();
            match meta.name {
                "ae_on_validate" => table.validate.ae_prefixed.record(arity),
                "on_validate" => table.validate.plain.record(arity),
                "ae_on_start" => table.start.ae_prefixed.record(arity),
                "on_start" => table.start.plain.record(arity),
                "ae_on_fixed_update" => table.fixed_update.ae_prefixed.record(arity),
                "on_fixed_update" => table.fixed_update.plain.record(arity),
                "ae_on_update" => table.update.ae_prefixed.record(arity),
                "on_update" => table.update.plain.record(arity),
                "ae_on_late_update" => table.late_update.ae_prefixed.record(arity),
                "on_late_update" => table.late_update.plain.record(arity),
                "ae_on_destroy" => table.destroy.ae_prefixed.record(arity),
                "on_destroy" => table.destroy.plain.record(arity),
                "ae_on_collision_enter" => table.collision_enter.ae_prefixed.record(arity),
                "on_collision_enter" => table.collision_enter.plain.record(arity),
                "ae_on_collision_exit" => table.collision_exit.ae_prefixed.record(arity),
                "on_collision_exit" => table.collision_exit.plain.record(arity),
                "ae_on_trigger_enter" => table.trigger_enter.ae_prefixed.record(arity),
                "on_trigger_enter" => table.trigger_enter.plain.record(arity),
                "ae_on_trigger_exit" => table.trigger_exit.ae_prefixed.record(arity),
                "on_trigger_exit" => table.trigger_exit.plain.record(arity),
                "ae_on_signal" => table.signal.ae_prefixed.record(arity),
                "on_signal" => table.signal.plain.record(arity),
                "ae_on_timer" => table.timer.ae_prefixed.record(arity),
                "on_timer" => table.timer.plain.record(arity),
                "ae_on_custom_call" => table.custom_call.ae_prefixed.record(arity),
                "on_custom_call" => table.custom_call.plain.record(arity),
                "ae_on_animation_event" => table.animation_event.ae_prefixed.record(arity),
                "on_animation_event" => table.animation_event.plain.record(arity),
                "ae_on_animation_event_window" => {
                    table.animation_event_window.ae_prefixed.record(arity);
                }
                "on_animation_event_window" => table.animation_event_window.plain.record(arity),
                "ae_on_state_enter" => table.state_enter.ae_prefixed.record(arity),
                "on_state_enter" => table.state_enter.plain.record(arity),
                "ae_on_state_exit" => table.state_exit.ae_prefixed.record(arity),
                "on_state_exit" => table.state_exit.plain.record(arity),
                _ => {}
            }
        }
        table
    }
}

/// Isolated per-entity Rhai script VM state implementing [`ae_scripting::ScriptInstance`] (`Send`).
///
/// Each instance owns a private [`rhai::Scope<'static>`] preserving runtime entity variables and
/// Inspector overrides cleanly across frames and hot-reloads while sharing the immutable compiled
/// [`rhai::AST`] and [`rhai::Engine`].
pub struct RhaiInstance {
    script_path: String,
    entity: EntityHandle,
    engine: Arc<Engine>,
    ast: AST,
    scope: Scope<'static>,
    hooks: RhaiHookTable,
    uses_live_queries: bool,
    sink: Arc<Mutex<RhaiCommandSink>>,
    timers: RhaiTimerRegistry,
    next_timer_id: Arc<AtomicU64>,
}

impl RhaiInstance {
    /// Instantiates a fresh per-entity [`RhaiInstance`] and runs top-level initialization once to
    /// populate isolated default script properties inside `scope`.
    pub(crate) fn instantiate(
        engine: Arc<Engine>,
        ast: AST,
        script_path: String,
        entity_bits: u64,
        uses_live_queries: bool,
    ) -> Result<Self, String> {
        let mut scope = Scope::new();
        scope.push_constant("SELF_ENTITY", EntityHandle::new(entity_bits));

        let _ = engine
            .eval_ast_with_scope::<Dynamic>(&mut scope, &ast)
            .map_err(|err| format_rhai_error(&script_path, "top-level init", &err))?;

        let hooks = RhaiHookTable::scan(&ast);
        Ok(Self {
            script_path,
            entity: EntityHandle::new(entity_bits),
            engine,
            ast,
            scope,
            hooks,
            uses_live_queries,
            sink: Arc::new(Mutex::new(RhaiCommandSink::default())),
            timers: RhaiTimerRegistry::default(),
            next_timer_id: Arc::new(AtomicU64::new(0)),
        })
    }

    fn sync_timer_actions(&mut self) {
        if let Ok(mut guard) = self.sink.lock() {
            guard.apply_timer_actions_into(&mut self.timers);
        }
    }

    fn call_hook<A: FuncArgs + Send>(
        &mut self,
        fn_name: &str,
        phase_label: &str,
        args: A,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Dynamic, String> {
        let engine = &self.engine;
        let ast = &self.ast;
        let scope = &mut self.scope;
        let script_path = &self.script_path;

        let res = run_with_host_bridge(
            ctx,
            &self.sink,
            &self.next_timer_id,
            self.uses_live_queries,
            move |tag| {
                let options = CallFnOptions::new()
                    .eval_ast(false)
                    .rewind_scope(true)
                    .with_tag(tag);
                engine
                    .call_fn_with_options::<Dynamic>(options, scope, ast, fn_name, args)
                    .map_err(|err| format_rhai_error(script_path, phase_label, &err))
            },
        );
        self.sync_timer_actions();
        res
    }

    fn invoke_entity_only_hook(
        &mut self,
        hook: &NamedHook,
        ae_name: &'static str,
        plain_name: &'static str,
        phase_label: &str,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if let Some(name) = hook.pick(ae_name, plain_name, 1) {
            let _ = self.call_hook(name, phase_label, (self.entity,), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 0) {
            let _ = self.call_hook(name, phase_label, (), ctx)?;
        }
        Ok(())
    }

    fn invoke_step_hook(
        &mut self,
        hook: &NamedHook,
        ae_name: &'static str,
        plain_name: &'static str,
        phase_label: &str,
        dt: f64,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if let Some(name) = hook.pick(ae_name, plain_name, 2) {
            let _ = self.call_hook(name, phase_label, (self.entity, dt), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 1) {
            let _ = self.call_hook(name, phase_label, (dt,), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 0) {
            let _ = self.call_hook(name, phase_label, (), ctx)?;
        }
        Ok(())
    }

    fn has_direct_fn(&self, fn_name: &str, arity: usize) -> bool {
        self.ast
            .iter_functions()
            .any(|meta| meta.name == fn_name && meta.params.len() == arity)
    }
}

impl ScriptInstance for RhaiInstance {
    fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
        export_scope_fields(&self.scope, symbols)
    }

    fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
        import_scope_fields(&mut self.scope, snapshot, symbols);
    }

    fn apply_overrides(
        &mut self,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        apply_scope_overrides(&mut self.scope, overrides)
    }

    fn read_property(&mut self, prop_name: &str) -> Option<ScriptPropertyValue> {
        read_scope_property(&self.scope, prop_name)
    }

    fn wants_lifecycle_phase(&self, phase: ScriptLifecyclePhase) -> bool {
        match phase {
            ScriptLifecyclePhase::Validate => self.hooks.validate.has_up_to(1),
            ScriptLifecyclePhase::Start => self.hooks.start.has_up_to(1),
            ScriptLifecyclePhase::FixedUpdate => self.hooks.fixed_update.has_up_to(2),
            ScriptLifecyclePhase::Update => self.hooks.update.has_up_to(2),
            ScriptLifecyclePhase::LateUpdate => self.hooks.late_update.has_up_to(2),
            ScriptLifecyclePhase::Destroy => self.hooks.destroy.has_up_to(1),
        }
    }

    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hooks = self.hooks.clone();
        match phase {
            ScriptLifecyclePhase::Validate => self.invoke_entity_only_hook(
                &hooks.validate,
                "ae_on_validate",
                "on_validate",
                "Validate",
                ctx,
            ),
            ScriptLifecyclePhase::Start => {
                self.invoke_entity_only_hook(&hooks.start, "ae_on_start", "on_start", "Start", ctx)
            }
            ScriptLifecyclePhase::FixedUpdate => self.invoke_step_hook(
                &hooks.fixed_update,
                "ae_on_fixed_update",
                "on_fixed_update",
                "FixedUpdate",
                f64::from(ctx.read.fixed_delta_time),
                ctx,
            ),
            ScriptLifecyclePhase::Update => self.invoke_step_hook(
                &hooks.update,
                "ae_on_update",
                "on_update",
                "Update",
                f64::from(ctx.read.delta_time),
                ctx,
            ),
            ScriptLifecyclePhase::LateUpdate => self.invoke_step_hook(
                &hooks.late_update,
                "ae_on_late_update",
                "on_late_update",
                "LateUpdate",
                f64::from(ctx.read.delta_time),
                ctx,
            ),
            ScriptLifecyclePhase::Destroy => self.invoke_entity_only_hook(
                &hooks.destroy,
                "ae_on_destroy",
                "on_destroy",
                "Destroy",
                ctx,
            ),
        }
    }

    fn invoke_collision(
        &mut self,
        other_bits: u64,
        normal: [f32; 3],
        impulse: f32,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let (hook, ae_name, plain_name, label) = if is_enter {
            (
                self.hooks.collision_enter.clone(),
                "ae_on_collision_enter",
                "on_collision_enter",
                "CollisionEnter",
            )
        } else {
            (
                self.hooks.collision_exit.clone(),
                "ae_on_collision_exit",
                "on_collision_exit",
                "CollisionExit",
            )
        };
        let other = EntityHandle::new(other_bits);
        let normal_v3 = RhaiVec3::from_array(normal);
        let impulse_f64 = f64::from(impulse);

        if let Some(name) = hook.pick(ae_name, plain_name, 4) {
            let _ = self.call_hook(
                name,
                label,
                (self.entity, other, normal_v3, impulse_f64),
                ctx,
            )?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 3) {
            let _ = self.call_hook(name, label, (other, normal_v3, impulse_f64), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 2) {
            let _ = self.call_hook(name, label, (self.entity, other), ctx)?;
        }
        Ok(())
    }

    fn invoke_trigger(
        &mut self,
        other_bits: u64,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let (hook, ae_name, plain_name, label) = if is_enter {
            (
                self.hooks.trigger_enter.clone(),
                "ae_on_trigger_enter",
                "on_trigger_enter",
                "TriggerEnter",
            )
        } else {
            (
                self.hooks.trigger_exit.clone(),
                "ae_on_trigger_exit",
                "on_trigger_exit",
                "TriggerExit",
            )
        };
        let other = EntityHandle::new(other_bits);
        if let Some(name) = hook.pick(ae_name, plain_name, 2) {
            let _ = self.call_hook(name, label, (self.entity, other), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 1) {
            let _ = self.call_hook(name, label, (other,), ctx)?;
        }
        Ok(())
    }

    fn invoke_signal(
        &mut self,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let signal_name = ctx
            .resolve_symbol(signal.signal_sym)
            .unwrap_or("")
            .to_owned();
        let sender = EntityHandle::new(signal.sender_bits);
        let payload = vec![
            Dynamic::from(f64::from(signal.payload[0])),
            Dynamic::from(f64::from(signal.payload[1])),
            Dynamic::from(f64::from(signal.payload[2])),
            Dynamic::from(f64::from(signal.payload[3])),
        ];

        let hook = self.hooks.signal.clone();
        if let Some(name) = hook.pick("ae_on_signal", "on_signal", 4) {
            let _ = self.call_hook(
                name,
                "Signal",
                (self.entity, sender, signal_name, payload),
                ctx,
            )?;
        } else if let Some(name) = hook.pick("ae_on_signal", "on_signal", 3) {
            let _ = self.call_hook(name, "Signal", (sender, signal_name, payload), ctx)?;
        } else if let Some(name) = hook.pick("ae_on_signal", "on_signal", 2) {
            let _ = self.call_hook(name, "Signal", (signal_name, payload), ctx)?;
        }
        Ok(())
    }

    fn invoke_timer(
        &mut self,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let timer_name = ctx.resolve_symbol(timer_sym).unwrap_or("").to_owned();
        match self.timers.resolve_due(&timer_name) {
            Some(RhaiTimerTarget::Closure(fp)) => {
                let trampoline = trampoline_for_fn_ptr(&self.ast, &fp);
                if trampoline == "__ae_timer_cb1" {
                    let _ = self.call_hook(trampoline, "Timer", (fp, self.entity), ctx)?;
                } else {
                    let _ = self.call_hook(trampoline, "Timer", (fp,), ctx)?;
                }
                return Ok(());
            }
            Some(RhaiTimerTarget::ScriptFn(fn_name)) => {
                if self.has_direct_fn(&fn_name, 1) {
                    let _ = self.call_hook(&fn_name, "Timer", (self.entity,), ctx)?;
                    return Ok(());
                }
                if self.has_direct_fn(&fn_name, 0) {
                    let _ = self.call_hook(&fn_name, "Timer", (), ctx)?;
                    return Ok(());
                }
            }
            None => {
                if self.has_direct_fn(&timer_name, 1) {
                    let _ = self.call_hook(&timer_name, "Timer", (self.entity,), ctx)?;
                    return Ok(());
                }
                if self.has_direct_fn(&timer_name, 0) {
                    let _ = self.call_hook(&timer_name, "Timer", (), ctx)?;
                    return Ok(());
                }
            }
        }

        let hook = self.hooks.timer.clone();
        if let Some(name) = hook.pick("ae_on_timer", "on_timer", 2) {
            let _ = self.call_hook(name, "Timer", (self.entity, timer_name), ctx)?;
        } else if let Some(name) = hook.pick("ae_on_timer", "on_timer", 1) {
            let _ = self.call_hook(name, "Timer", (timer_name,), ctx)?;
        }
        Ok(())
    }

    fn eval_watch(
        &mut self,
        expr: &str,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<String, String> {
        let res = eval_watch_expression(
            WatchEvalTarget {
                engine: &self.engine,
                ast: &self.ast,
                scope: &mut self.scope,
                sink: &self.sink,
                next_timer_id: &self.next_timer_id,
                base_uses_queries: self.uses_live_queries,
            },
            expr,
            ctx,
        );
        self.sync_timer_actions();
        res
    }

    fn invoke_custom_fn(
        &mut self,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        let payload_str = String::from_utf8_lossy(payload).into_owned();
        let out = if self.has_direct_fn(fn_name, 2) {
            self.call_hook(fn_name, "CustomCall", (self.entity, payload_str), ctx)?
        } else if self.has_direct_fn(fn_name, 1) {
            self.call_hook(fn_name, "CustomCall", (payload_str,), ctx)?
        } else if self.has_direct_fn(fn_name, 0) {
            self.call_hook(fn_name, "CustomCall", (), ctx)?
        } else {
            let hook = self.hooks.custom_call.clone();
            if let Some(name) = hook.pick("ae_on_custom_call", "on_custom_call", 3) {
                self.call_hook(
                    name,
                    "CustomCall",
                    (self.entity, fn_name.to_owned(), payload_str),
                    ctx,
                )?
            } else if let Some(name) = hook.pick("ae_on_custom_call", "on_custom_call", 2) {
                self.call_hook(name, "CustomCall", (fn_name.to_owned(), payload_str), ctx)?
            } else {
                Dynamic::UNIT
            }
        };

        Ok(out
            .into_string()
            .map(String::into_bytes)
            .unwrap_or_default())
    }

    fn invoke_extension_hook(
        &mut self,
        hook: &dyn Any,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let Some(event) = hook.downcast_ref::<AnimatorScriptEvent>() else {
            return Ok(());
        };
        match event {
            AnimatorScriptEvent::PointEvent {
                event_name,
                float_val,
                int_val,
                ..
            } => self.dispatch_animation_event(event_name, *float_val, *int_val, ctx),
            AnimatorScriptEvent::EventWindow {
                event_name,
                phase,
                float_val,
                int_val,
                ..
            } => {
                self.dispatch_animation_event_window(event_name, *phase, *float_val, *int_val, ctx)
            }
            AnimatorScriptEvent::StateTransition {
                layer_id,
                state_name,
                phase,
                ..
            } => self.dispatch_animator_state_change(
                *layer_id,
                state_name,
                *phase == AnimatorStatePhase::Enter,
                ctx,
            ),
        }
    }
}

impl RhaiInstance {
    fn dispatch_animation_event(
        &mut self,
        event_name: &str,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks.animation_event.clone();
        let ev_str = event_name.to_owned();
        if let Some(name) = hook.pick("ae_on_animation_event", "on_animation_event", 4) {
            let _ = self.call_hook(
                name,
                "AnimationEvent",
                (
                    self.entity,
                    ev_str,
                    f64::from(float_val),
                    i64::from(int_val),
                ),
                ctx,
            )?;
        } else if let Some(name) = hook.pick("ae_on_animation_event", "on_animation_event", 3) {
            let _ = self.call_hook(
                name,
                "AnimationEvent",
                (ev_str, f64::from(float_val), i64::from(int_val)),
                ctx,
            )?;
        } else if let Some(name) = hook.pick("ae_on_animation_event", "on_animation_event", 1) {
            let _ = self.call_hook(name, "AnimationEvent", (ev_str,), ctx)?;
        }
        Ok(())
    }

    fn dispatch_animation_event_window(
        &mut self,
        event_name: &str,
        phase: AnimationWindowPhase,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks.animation_event_window.clone();
        let ev_str = event_name.to_owned();
        let phase_str = match phase {
            AnimationWindowPhase::Point => "point",
            AnimationWindowPhase::Start => "start",
            AnimationWindowPhase::Tick => "tick",
            AnimationWindowPhase::End => "end",
        }
        .to_owned();
        if let Some(name) = hook.pick(
            "ae_on_animation_event_window",
            "on_animation_event_window",
            5,
        ) {
            let _ = self.call_hook(
                name,
                "AnimationEventWindow",
                (
                    self.entity,
                    ev_str,
                    phase_str,
                    f64::from(float_val),
                    i64::from(int_val),
                ),
                ctx,
            )?;
        } else if let Some(name) = hook.pick(
            "ae_on_animation_event_window",
            "on_animation_event_window",
            4,
        ) {
            let _ = self.call_hook(
                name,
                "AnimationEventWindow",
                (ev_str, phase_str, f64::from(float_val), i64::from(int_val)),
                ctx,
            )?;
        } else if let Some(name) = hook.pick(
            "ae_on_animation_event_window",
            "on_animation_event_window",
            2,
        ) {
            let _ = self.call_hook(name, "AnimationEventWindow", (ev_str, phase_str), ctx)?;
        }
        Ok(())
    }

    fn dispatch_animator_state_change(
        &mut self,
        layer_id: u32,
        state_name: &str,
        entering: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let (hook, ae_name, plain_name, label) = if entering {
            (
                self.hooks.state_enter.clone(),
                "ae_on_state_enter",
                "on_state_enter",
                "StateEnter",
            )
        } else {
            (
                self.hooks.state_exit.clone(),
                "ae_on_state_exit",
                "on_state_exit",
                "StateExit",
            )
        };
        let state_str = state_name.to_owned();
        let layer_i64 = i64::from(layer_id);
        if let Some(name) = hook.pick(ae_name, plain_name, 3) {
            let _ = self.call_hook(name, label, (self.entity, layer_i64, state_str), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 2) {
            let _ = self.call_hook(name, label, (layer_i64, state_str), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 1) {
            let _ = self.call_hook(name, label, (state_str,), ctx)?;
        }
        Ok(())
    }
}

fn format_rhai_error(script_path: &str, phase: &str, err: &EvalAltResult) -> String {
    format!("Rhai error in '{script_path}' during {phase}: {err}")
}
