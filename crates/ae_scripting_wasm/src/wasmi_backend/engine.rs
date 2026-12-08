// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`WasmiBackend`] implementing [`ae_scripting::ScriptBackend`] with shared module caching,
//! hot-reload atomic preservation on compile errors, and sandboxed per-instance VMs.

use super::instance::WasmiInstance;
use super::linker::build_wasmi_linker;
use crate::types::WasmSandboxLimits;
use crate::wasm_sections::WasmDebugNames;
use ae_animator::EventPhase;
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue};
use ae_scripting::{
    HostSignal, ScriptBackend, ScriptHostContext, ScriptInstance, ScriptLifecyclePhase,
    ScriptPropertyDescriptor, ScriptStateSnapshot, SymbolId, SymbolInterner,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use wasmi::{Config, Engine, Linker, Module};

struct CachedWasmModule {
    module: Module,
    debug_names: Arc<WasmDebugNames>,
}

/// Bytecode-interpreted WebAssembly runtime backend implementing [`ScriptBackend`].
///
/// Compiles and caches validated [`wasmi::Module`] artifacts keyed by normalized script path
/// and instantiates owned, `Send`-safe [`WasmiInstance`] stores per entity attachment.
pub struct WasmiBackend {
    engine: Engine,
    linker: Linker<super::instance::WasmiStoreState>,
    limits: WasmSandboxLimits,
    modules: HashMap<String, CachedWasmModule>,
}

impl Default for WasmiBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmiBackend {
    /// Creates a [`WasmiBackend`] with default sandbox resource limits.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(WasmSandboxLimits::default())
    }

    /// Creates a [`WasmiBackend`] with explicit fuel, memory, batch, and string quotas.
    #[must_use]
    pub fn with_limits(limits: WasmSandboxLimits) -> Self {
        let mut config = Config::default();
        config.consume_fuel(true);
        config.set_max_recursion_depth(limits.max_stack_recursion);

        let engine = Engine::new(&config);
        let linker = build_wasmi_linker(&engine).unwrap_or_else(|_| Linker::new(&engine));

        Self {
            engine,
            linker,
            limits,
            modules: HashMap::new(),
        }
    }

    /// Returns the active sandbox limits enforced across all instantiated stores.
    #[must_use]
    pub const fn limits(&self) -> &WasmSandboxLimits {
        &self.limits
    }

    /// Returns extracted `"name"` custom section debug info for cached `script_path`, if any.
    #[must_use]
    pub fn debug_names_for(&self, script_path: &str) -> Option<&WasmDebugNames> {
        self.modules
            .get(script_path)
            .map(|m| m.debug_names.as_ref())
    }
}

impl ScriptInstance for WasmiInstance {
    fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
        Self::export_fields(self, symbols)
    }

    fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
        Self::import_fields(self, snapshot, symbols);
    }

    fn apply_overrides(
        &mut self,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        Self::apply_overrides(self, overrides)
    }

    fn read_property(&mut self, prop_name: &str) -> Option<ScriptPropertyValue> {
        Self::read_property(self, prop_name)
    }

    fn wants_lifecycle_phase(&self, phase: ScriptLifecyclePhase) -> bool {
        Self::wants_lifecycle_phase(self, phase)
    }

    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_lifecycle(self, phase, ctx)
    }

    fn invoke_collision(
        &mut self,
        other_bits: u64,
        normal: [f32; 3],
        impulse: f32,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_collision(self, other_bits, normal, impulse, is_enter, ctx)
    }

    fn invoke_trigger(
        &mut self,
        other_bits: u64,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_trigger(self, other_bits, is_enter, ctx)
    }

    fn invoke_signal(
        &mut self,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_signal(self, signal, ctx)
    }

    fn invoke_timer(
        &mut self,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_timer(self, timer_sym.0, ctx)
    }

    fn invoke_custom_fn(
        &mut self,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        Self::invoke_custom_fn(self, fn_name, payload, ctx)
    }

    fn invoke_animation_event(
        &mut self,
        event_name: &str,
        event_id: u32,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::dispatch_animation_event(self, event_name, event_id, float_val, int_val, ctx)
    }

    fn invoke_animation_event_window(
        &mut self,
        event_name: &str,
        event_id: u32,
        phase: EventPhase,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::dispatch_animation_event_window(
            self, event_name, event_id, phase, float_val, int_val, ctx,
        )
    }

    fn invoke_animator_state_change(
        &mut self,
        layer_id: u32,
        state_name: &str,
        state_id: u32,
        entering: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::dispatch_animator_state_change(self, layer_id, state_name, state_id, entering, ctx)
    }
}

impl ScriptBackend for WasmiBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Wasm
    }

    fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
        let module = Module::new(&self.engine, bytes)
            .map_err(|e| format!("Failed to compile WASM module '{script_path}': {e}"))?;
        let debug_names = Arc::new(WasmDebugNames::parse(bytes));
        self.modules.insert(
            script_path.to_owned(),
            CachedWasmModule {
                module,
                debug_names,
            },
        );
        Ok(())
    }

    fn instantiate(
        &mut self,
        script_path: &str,
        entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String> {
        let cached = self
            .modules
            .get(script_path)
            .ok_or_else(|| format!("WASM module '{script_path}' is not loaded"))?;

        let instance = WasmiInstance::instantiate(
            &self.engine,
            &self.linker,
            &cached.module,
            Arc::clone(&cached.debug_names),
            script_path.to_owned(),
            entity_bits,
            self.limits,
        )?;
        Ok(Box::new(instance))
    }

    fn describe_properties(&mut self, script_path: &str) -> Vec<ScriptPropertyDescriptor> {
        let Some(cached) = self.modules.get(script_path) else {
            return Vec::new();
        };
        let Ok(mut probe) = WasmiInstance::instantiate(
            &self.engine,
            &self.linker,
            &cached.module,
            Arc::clone(&cached.debug_names),
            script_path.to_owned(),
            0,
            self.limits,
        ) else {
            return Vec::new();
        };
        probe.describe_properties()
    }
}