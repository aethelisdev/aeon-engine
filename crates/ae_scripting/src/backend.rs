// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic trait interfaces implemented by sandboxed WASM and embedded Rhai runtimes.
//!
//! [`ScriptBackend`] owns compiled/parsed module caches and constructs owned, `Send`-safe
//! [`ScriptInstance`] handles that execute cleanly on either main or worker threads without locks.

use crate::host_bridge::ScriptHostContext;
use crate::scheduler::HostSignal;
use crate::shard::WorkerOutputShard;
use crate::symbols::{SymbolId, SymbolInterner};
use crate::types::{
    ContactPhase, ScriptLifecyclePhase, ScriptPropertyDescriptor, ScriptStateSnapshot,
};
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue};
use std::any::Any;
use std::collections::BTreeMap;

/// Owned, isolated script VM/AST instance safe to move across `std::thread::scope` workers.
///
/// Dropping a [`ScriptInstance`] disposes all per-entity VM memory via RAII without calling back
/// into the parent [`ScriptBackend`].
pub trait ScriptInstance: Send {
    /// Captures a schema-resilient key-value snapshot of mutable runtime fields from `self`.
    fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
        let _ = symbols;
        ScriptStateSnapshot::new()
    }

    /// Captures updated exported runtime fields directly into a worker-local [`WorkerOutputShard`]
    /// using read-only `global_symbols` (zero locks).
    fn export_fields_into_shard(
        &mut self,
        global_symbols: &SymbolInterner,
        shard: &mut WorkerOutputShard,
    ) {
        let mut scratch_symbols = SymbolInterner::new();
        let snapshot = self.export_fields(&mut scratch_symbols);
        for (sym, value) in snapshot.fields {
            if let Some(name) = scratch_symbols
                .resolve(sym)
                .or_else(|| global_symbols.resolve(sym))
            {
                let mapped = shard.intern_symbol(global_symbols, name);
                shard.push_live_export(mapped, value);
            }
        }
    }

    /// Restores matching name+type fields from `snapshot` into `self` after hot-reload.
    fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
        let _ = (snapshot, symbols);
    }

    /// Applies Inspector property overrides onto `self` (invoked after spawn, reload, or edit).
    fn apply_overrides(
        &mut self,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        let _ = overrides;
        Ok(())
    }

    /// Reads the live value of a single named property directly from `self`, if exposed.
    fn read_property(&mut self, prop_name: &str) -> Option<ScriptPropertyValue> {
        let _ = prop_name;
        None
    }

    /// Executes a standard lifecycle callback (`Validate`, `Start`, `FixedUpdate`, `Update`,
    /// `LateUpdate`, `Destroy`) on `self`.
    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String>;

    /// Returns whether this instance currently wants execution during `phase`.
    ///
    /// Backends override this to skip phases that lack exported/declared callbacks or were
    /// dynamically silenced at runtime (e.g. via `set_tick_hooks`), avoiding worker dispatch,
    /// `FrameContextSlab` writes, and VM entry altogether.
    fn wants_lifecycle_phase(&self, phase: ScriptLifecyclePhase) -> bool {
        let _ = phase;
        true
    }

    /// Clears per-frame write-through shadow caches (`Physics2DWriteShadow`,
    /// `SpriteWriteShadow`, sequence cursors) once host command flushing and read-cache refreshes
    /// complete at tick end.
    fn clear_frame_shadows(&mut self) {}

    /// Returns `true` when this script exports or declares a handler for collision `phase`.
    fn wants_collision_phase(&self, phase: ContactPhase) -> bool {
        phase != ContactPhase::Stay
    }

    /// Returns `true` when this script exports or declares a handler for trigger `phase`.
    fn wants_trigger_phase(&self, phase: ContactPhase) -> bool {
        phase != ContactPhase::Stay
    }

    /// Returns `true` when this script handles 2D joint break notifications (`on_joint_broken_2d`).
    fn wants_joint_broken_2d(&self) -> bool {
        false
    }

    /// Returns `true` when this script handles [`crate::EntityAwakeEvent`] (`on_awake`) hooks.
    ///
    /// Returning `false` skips per-instance timing and boxed instance swaps during scene spawns.
    fn wants_awake_hook(&self) -> bool {
        false
    }

    /// Returns `true` when this script subscribes to [`crate::EntityDestroyEvent`] extension hooks
    /// in addition to standard [`ScriptLifecyclePhase::Destroy`] callbacks.
    fn wants_destroy_event(&self) -> bool {
        false
    }

    /// Dispatches a physical collision contact event onto `self`.
    fn invoke_collision(
        &mut self,
        other_bits: u64,
        normal: [f32; 3],
        impulse: f32,
        phase: ContactPhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (other_bits, normal, impulse, phase, ctx);
        Ok(())
    }

    /// Dispatches a sensor trigger overlap event onto `self`.
    fn invoke_trigger(
        &mut self,
        other_bits: u64,
        phase: ContactPhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (other_bits, phase, ctx);
        Ok(())
    }

    /// Dispatches a cross-language host signal onto `self`.
    fn invoke_signal(
        &mut self,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (signal, ctx);
        Ok(())
    }

    /// Dispatches a due host timer callback onto `self`.
    fn invoke_timer(
        &mut self,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (timer_sym, ctx);
        Ok(())
    }

    /// Invokes a custom exported or declared script function by `fn_name` with opaque `payload`.
    fn invoke_custom_fn(
        &mut self,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        let _ = (fn_name, payload, ctx);
        Ok(Vec::new())
    }

    /// Dispatches a type-erased extension hook payload (such as [`crate::AnimatorScriptEvent`])
    /// onto this instance so new engine subsystems can trigger script callbacks without altering
    /// [`ScriptInstance`] or [`crate::ScriptManager`].
    fn invoke_extension_hook(
        &mut self,
        hook: &dyn Any,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (hook, ctx);
        Ok(())
    }

    /// Evaluates a live debug/watch REPL expression against this instance's isolated state without
    /// altering fault status on syntax or runtime errors.
    fn eval_watch(
        &mut self,
        expr: &str,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<String, String> {
        let _ = (expr, ctx);
        Err("Watch/REPL evaluation is not supported by this script runtime".to_owned())
    }
}

/// Common runtime factory implemented by scripting backends (`ae_scripting_wasm`, `ae_scripting_rhai`).
///
/// Manages compiled/parsed module caches and constructs isolated `Send` [`ScriptInstance`] objects
/// per attached script entry.
pub trait ScriptBackend: Send {
    /// Returns the runtime kind served by this backend.
    fn language(&self) -> ScriptLanguageKind;

    /// Compiles or parses raw script bytes for `script_path` into the backend module cache.
    fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String>;

    /// Creates an isolated, owned [`ScriptInstance`] bound to `(entity_bits, attachment_id)`.
    fn instantiate(
        &mut self,
        script_path: &str,
        entity_bits: u64,
        attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String>;

    /// Returns reflected property descriptors exported by `script_path`, if any.
    fn describe_properties(&mut self, script_path: &str) -> Vec<ScriptPropertyDescriptor> {
        let _ = script_path;
        Vec::new()
    }
}
