// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic trait interface implemented by sandboxed WASM and embedded Rhai runtimes.

use crate::host_bridge::ScriptHostContext;
use crate::scheduler::HostSignal;
use crate::symbols::{SymbolId, SymbolInterner};
use crate::types::{ScriptLifecyclePhase, ScriptPropertyDescriptor, ScriptStateSnapshot};
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue};
use std::collections::BTreeMap;

/// Opaque backend-owned instance token stored alongside an entity attachment in [`crate::ScriptManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BackendInstanceHandle(pub u64);

/// Common contract implemented by modular scripting runtimes (`ae_scripting_wasm`, `ae_scripting_rhai`).
///
/// Implementations manage their own module/AST caches and isolated per-instance VM memory,
/// while receiving host-owned state (timers, signals, symbols, world queries) strictly through
/// [`ScriptHostContext`].
pub trait ScriptBackend: Send {
    /// Returns the runtime kind served by this backend.
    fn language(&self) -> ScriptLanguageKind;

    /// Compiles or parses raw script bytes for `script_path` into the backend module cache.
    ///
    /// Used both on initial load and atomic hot-reload swaps without disturbing active instances
    /// if compilation fails.
    fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String>;

    /// Creates an isolated script instance bound to `(entity_bits, attachment_id)` for `script_path`.
    fn instantiate(
        &mut self,
        script_path: &str,
        entity_bits: u64,
        attachment_id: u64,
    ) -> Result<BackendInstanceHandle, String>;

    /// Returns reflected property descriptors exported by `script_path`, if any.
    fn describe_properties(&mut self, script_path: &str) -> Vec<ScriptPropertyDescriptor> {
        let _ = script_path;
        Vec::new()
    }

    /// Captures a schema-resilient key-value snapshot of mutable runtime fields from `instance`.
    fn export_fields(
        &mut self,
        instance: BackendInstanceHandle,
        symbols: &mut SymbolInterner,
    ) -> ScriptStateSnapshot {
        let _ = (instance, symbols);
        ScriptStateSnapshot::new()
    }

    /// Restores matching name+type fields from `snapshot` into a newly swapped `instance`.
    fn import_fields(
        &mut self,
        instance: BackendInstanceHandle,
        snapshot: &ScriptStateSnapshot,
        symbols: &SymbolInterner,
    ) {
        let _ = (instance, snapshot, symbols);
    }

    /// Applies Inspector property overrides onto `instance` (invoked after spawn, reload, or edit).
    fn apply_overrides(
        &mut self,
        instance: BackendInstanceHandle,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        let _ = (instance, overrides);
        Ok(())
    }

    /// Reads the live value of a single named property directly from `instance`, if exposed.
    fn read_property(
        &mut self,
        instance: BackendInstanceHandle,
        prop_name: &str,
    ) -> Option<ScriptPropertyValue> {
        let _ = (instance, prop_name);
        None
    }

    /// Executes a standard lifecycle callback (`Validate`, `Start`, `FixedUpdate`, `Update`,
    /// `LateUpdate`, `Destroy`) on `instance`.
    fn invoke_lifecycle(
        &mut self,
        instance: BackendInstanceHandle,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String>;

    /// Dispatches a physical collision contact event onto `instance`.
    fn invoke_collision(
        &mut self,
        instance: BackendInstanceHandle,
        other_bits: u64,
        normal: [f32; 3],
        impulse: f32,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (instance, other_bits, normal, impulse, is_enter, ctx);
        Ok(())
    }

    /// Dispatches a sensor trigger overlap event onto `instance`.
    fn invoke_trigger(
        &mut self,
        instance: BackendInstanceHandle,
        other_bits: u64,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (instance, other_bits, is_enter, ctx);
        Ok(())
    }

    /// Dispatches a cross-language host signal onto `instance`.
    fn invoke_signal(
        &mut self,
        instance: BackendInstanceHandle,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (instance, signal, ctx);
        Ok(())
    }

    /// Dispatches a due host timer callback onto `instance`.
    fn invoke_timer(
        &mut self,
        instance: BackendInstanceHandle,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let _ = (instance, timer_sym, ctx);
        Ok(())
    }

    /// Invokes a custom exported or declared script function by `fn_name` with opaque `payload`.
    fn invoke_custom_fn(
        &mut self,
        instance: BackendInstanceHandle,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        let _ = (instance, fn_name, payload, ctx);
        Ok(Vec::new())
    }

    /// Disposes VM state owned by `instance` after destruction or prior to hot-reload swap.
    fn destroy_instance(&mut self, instance: BackendInstanceHandle);
}